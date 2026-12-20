use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;

use anyhow::{Context as _, Result, anyhow, bail};
use gpui_kit::{
    App, PlatformInput, ScrollDelta, ScrollEvent, ScrollSource, Task, TouchEvent, TouchId,
    TouchPhase, Window, point, px,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::mpsc::{self, UnboundedSender};
use tracing::{debug, warn};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::Pointer::{
    GetPointerInfo, GetPointerType, POINTER_FLAG_CANCELED, POINTER_INFO,
};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageExtraInfo, PA_ACTIVATE, PT_TOUCH, WM_ACTIVATEAPP, WM_CANCELMODE, WM_DPICHANGED,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCDESTROY,
    WM_POINTERACTIVATE, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERENTER,
    WM_POINTERHWHEEL, WM_POINTERLEAVE, WM_POINTERUP, WM_POINTERUPDATE, WM_POINTERWHEEL,
    WM_RBUTTONDBLCLK, WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use super::contacts::{Action, Contacts, NativeId, Phase, Position};

const SUBCLASS_ID: usize = 1;
const TOUCH_MOUSE_SIGNATURE: usize = 0xff51_5780;
const TOUCH_MOUSE_MASK: usize = 0xffff_ff80;

thread_local! {
    static WINDOWS: RefCell<BTreeMap<usize, Input>> = const { RefCell::new(BTreeMap::new()) };
}

struct Input {
    contacts: Contacts,
    pointers: BTreeSet<NativeId>,
    failures: u32,
    sender: Option<UnboundedSender<Vec<Action>>>,
}

impl Input {
    fn pointer_message(&mut self, hwnd: HWND, native: NativeId, message: u32) -> Option<LRESULT> {
        let result = if message == WM_POINTERACTIVATE {
            LRESULT::try_from(PA_ACTIVATE).expect("pointer activation codes fit LRESULT")
        } else {
            0
        };
        let mut kind = 0;
        // SAFETY: kind is a valid out parameter and native comes from the current message.
        if unsafe { GetPointerType(native.0, &raw mut kind) } == 0 {
            self.failed("identify pointer input", &io::Error::last_os_error());
            if !self.pointers.contains(&native) {
                return None;
            }

            self.cancel();
            self.finish_pointer(native, message);

            return Some(result);
        }

        if kind != PT_TOUCH {
            self.pointers.remove(&native);

            return None;
        }

        self.pointers.insert(native);

        let actions = match message {
            WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
                match pointer(hwnd, native, message) {
                    Ok((phase, position)) => self.contacts.update(native, phase, position),
                    Err(error) => {
                        self.failed("read touch input", &error);
                        self.contacts.cancel()
                    }
                }
            }
            WM_POINTERCAPTURECHANGED => self.contacts.cancel(),
            _ => Vec::new(),
        };

        self.send(actions);
        self.finish_pointer(native, message);

        Some(result)
    }

    fn finish_pointer(&mut self, native: NativeId, message: u32) {
        if matches!(
            message,
            WM_POINTERUP | WM_POINTERLEAVE | WM_POINTERCAPTURECHANGED
        ) {
            self.pointers.remove(&native);
        }
    }

    fn cancel(&mut self) {
        let actions = self.contacts.cancel();
        self.send(actions);
    }

    fn send(&mut self, actions: Vec<Action>) {
        if actions.is_empty() {
            return;
        }

        let Some(sender) = self.sender.as_ref() else {
            return;
        };
        if let Err(error) = sender.send(actions) {
            self.sender = None;
            self.contacts.cancel();
            debug!("touch input delivery closed with its window; discarding input: {error}");
        }
    }

    fn failed(&mut self, operation: &str, error: &io::Error) {
        self.failures = self.failures.saturating_add(1);
        let failures = self.failures;
        if failures == 1 || failures.is_power_of_two() {
            warn!("couldn't {operation} ({failures} failures so far): {error}");
        }
    }
}

pub(crate) struct Registration {
    hwnd: HWND,
    _task: Task<()>,
}

pub(crate) fn install(window: &mut Window, cx: &mut App) -> Option<Registration> {
    match Registration::new(window, cx) {
        Ok(registration) => Some(registration),
        Err(error) => {
            warn!("couldn't enable touchscreen input; using Windows mouse input: {error:#}");
            None
        }
    }
}

impl Registration {
    fn new(window: &mut Window, cx: &mut App) -> Result<Self> {
        let handle = HasWindowHandle::window_handle(&*window)
            .map_err(|error| anyhow!("couldn't read the native window handle: {error}"))?
            .as_raw();
        let RawWindowHandle::Win32(handle) = handle else {
            bail!("the window does not have a Win32 handle");
        };
        let hwnd = handle.hwnd.get() as HWND;
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let input = Input {
            contacts: Contacts::default(),
            pointers: BTreeSet::new(),
            failures: 0,
            sender: Some(sender),
        };

        // SAFETY: the handle belongs to this thread and the callback has the required ABI.
        if unsafe { SetWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID, 0) } == 0 {
            return Err(io::Error::last_os_error()).context("register touchscreen input");
        }

        WINDOWS.with_borrow_mut(|windows| windows.insert(hwnd as usize, input));

        let task = window.spawn(cx, async move |cx| {
            while let Some(actions) = receiver.recv().await {
                if let Err(error) = cx.update(|window, cx| dispatch(actions, window, cx)) {
                    debug!("touch input window closed; stopping delivery: {error}");
                    break;
                }
            }
        });

        Ok(Self { hwnd, _task: task })
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        let removed = WINDOWS.with_borrow_mut(|windows| windows.remove(&(self.hwnd as usize)));
        if removed.is_some() {
            // SAFETY: registration and removal both run on the window's owning thread.
            unsafe { RemoveWindowSubclass(self.hwnd, Some(window_proc), SUBCLASS_ID) };
        }
    }
}

/// Routes touchscreen messages through the window's contact tracker.
///
/// # Safety
/// Windows must supply a live window and the parameters for its current message.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let result = WINDOWS.with_borrow_mut(|windows| {
        let input = windows.get_mut(&(hwnd as usize))?;
        match message {
            WM_POINTERDOWN
            | WM_POINTERUPDATE
            | WM_POINTERUP
            | WM_POINTERENTER
            | WM_POINTERLEAVE
            | WM_POINTERCAPTURECHANGED
            | WM_POINTERACTIVATE
            | WM_POINTERWHEEL
            | WM_POINTERHWHEEL => {
                let native =
                    NativeId(u32::try_from(wparam & 0xffff).expect("a pointer ID is 16 bits"));

                return input.pointer_message(hwnd, native, message);
            }
            WM_CANCELMODE | WM_DPICHANGED | WM_KILLFOCUS => input.cancel(),
            WM_ACTIVATEAPP if wparam == 0 => input.cancel(),
            _ => return promoted_mouse(message).then_some(0),
        }

        None
    });
    if let Some(result) = result {
        return result;
    }

    if message == WM_NCDESTROY {
        WINDOWS.with_borrow_mut(|windows| windows.remove(&(hwnd as usize)));
        // SAFETY: Windows is destroying this window on its owning thread.
        unsafe { RemoveWindowSubclass(hwnd, Some(window_proc), SUBCLASS_ID) };
    }

    // SAFETY: the original parameters are forwarded without borrowing the tracker.
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "desktop coordinates fit within f32 precision"
)]
fn pointer(hwnd: HWND, native: NativeId, message: u32) -> io::Result<(Phase, Position)> {
    let mut info = POINTER_INFO::default();
    // SAFETY: info is a valid out parameter and the ID comes from the current pointer message.
    if unsafe { GetPointerInfo(native.0, &raw mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let mut position = info.ptPixelLocation;
    // SAFETY: hwnd belongs to this callback and position is a valid in/out parameter.
    if unsafe { ScreenToClient(hwnd, &raw mut position) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let phase = if info.pointerFlags & POINTER_FLAG_CANCELED != 0 {
        Phase::Cancelled
    } else {
        match message {
            WM_POINTERDOWN => Phase::Started,
            WM_POINTERUP => Phase::Ended,
            _ => Phase::Moved,
        }
    };

    // SAFETY: hwnd is the live window receiving this pointer message.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = dpi.max(96) as f32 / 96.;

    Ok((
        phase,
        Position {
            x: position.x as f32 / scale,
            y: position.y as f32 / scale,
        },
    ))
}

fn promoted_mouse(message: u32) -> bool {
    if !matches!(
        message,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_RBUTTONDBLCLK
    ) {
        return false;
    }

    // SAFETY: this only reads metadata for the current thread's current message.
    let extra = unsafe { GetMessageExtraInfo() }.cast_unsigned();

    extra & TOUCH_MOUSE_MASK == TOUCH_MOUSE_SIGNATURE
}

fn dispatch(actions: Vec<Action>, window: &mut Window, cx: &mut App) {
    let position = |position: Position| point(px(position.x), px(position.y));
    for action in actions {
        let event = match action {
            Action::Touch { id, phase: touch_phase, position: at } => {
                PlatformInput::Touch(TouchEvent {
                    id: TouchId(id),
                    phase: phase(touch_phase),
                    position: position(at),
                    ..TouchEvent::default()
                })
            }
            Action::Scroll { phase: touch_phase, origin, delta } => {
                PlatformInput::Scroll(ScrollEvent {
                    position: position(origin),
                    delta: ScrollDelta::Pixels(position(delta)),
                    touch_phase: phase(touch_phase),
                    source: ScrollSource::Touch,
                    ..ScrollEvent::default()
                })
            }
        };
        window.dispatch_event(event, cx);
    }
}

fn phase(phase: Phase) -> TouchPhase {
    match phase {
        Phase::Started => TouchPhase::Started,
        Phase::Moved => TouchPhase::Moved,
        Phase::Ended => TouchPhase::Ended,
        Phase::Cancelled => TouchPhase::Cancelled,
    }
}
