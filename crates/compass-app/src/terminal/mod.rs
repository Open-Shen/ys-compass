//! The Local server's console, ported from `gpui_xterm` (MIT, see `LICENSE-gpui_xterm`).

mod input;
mod pty;
mod render;
mod theme;

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty::{self, Options, Shell};
use compass_core::openshen::readiness::MIN_PTY_COLUMNS;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClipboardItem, Entity, EventEmitter, FocusHandle, Focusable, FontFallbacks, KeyBinding,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Role, ScrollEvent,
    Subscription, Task, Window, canvas, div, font, point, px,
};
use tokio::sync::mpsc;

use self::input::CursorKeys;
use self::pty::{ChildProcess, LineWatch, WatchedPty};
use self::render::{CursorStyle, Layout};
use self::theme::Palette;
use crate::i18n::t;
use crate::ui::components::{DialogTheme, PillButton, dialog_shell};
use crate::ui::tokens;

gpui_kit::actions!(terminal, [CopySelection, PasteClipboard, LeaveTerminal]);

const CONTEXT: &str = "Terminal";
const INITIAL_ROWS: u16 = 24;
const BRACKETED_PASTE_START: &str = "\x1b[200~";
const BRACKETED_PASTE_END: &str = "\x1b[201~";

pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-c", CopySelection, Some(CONTEXT)),
        KeyBinding::new("ctrl-shift-v", PasteClipboard, Some(CONTEXT)),
        KeyBinding::new("ctrl-tab", LeaveTerminal, Some(CONTEXT)),
    ]);
}

/// The program a terminal runs, and what it starts with.
pub(crate) struct Command {
    pub(crate) program: PathBuf,
    pub(crate) args: Vec<String>,
    pub(crate) working_dir: PathBuf,
    pub(crate) env: HashMap<String, String>,
    /// The output line that raises `TerminalEvent::LineSeen`, once.
    pub(crate) watch: fn(&str) -> bool,
}

/// Names the environment variables without their values, which can hold the admin token.
impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Command")
            .field("program", &self.program)
            .field("args", &self.args)
            .field("working_dir", &self.working_dir)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TerminalEvent {
    LineSeen,
    /// The exit code, or `None` when a signal ended the program.
    Exited(Option<i32>),
}

#[derive(Clone)]
struct Listener(mpsc::UnboundedSender<Event>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

pub(crate) struct Terminal {
    term: Arc<FairMutex<Term<Listener>>>,
    pty: EventLoopSender,
    child: ChildProcess,
    exited: bool,
    line_seen: Arc<AtomicBool>,
    line_reported: bool,
    focus: FocusHandle,
    font_fallbacks: FontFallbacks,
    layout: Rc<Cell<Option<Layout>>>,
    first_column: usize,
    scroll: Point<Pixels>,
    selecting: bool,
    _events: Task<()>,
    _keys: Subscription,
    _quit: Subscription,
}

impl EventEmitter<TerminalEvent> for Terminal {}

/// A program running in its PTY, waiting for `Terminal::open` to show it.
pub(crate) struct Spawned {
    term: Arc<FairMutex<Term<Listener>>>,
    pty: EventLoopSender,
    child: ChildProcess,
    line_seen: Arc<AtomicBool>,
    events: mpsc::UnboundedReceiver<Event>,
}

impl Terminal {
    /// Starts `command` in a new PTY at least `MIN_PTY_COLUMNS` wide.
    ///
    /// Blocks on process creation, so call it off the UI thread.
    pub(crate) fn spawn(command: Command) -> io::Result<Spawned> {
        let (sender, events) = mpsc::unbounded_channel();
        let listener = Listener(sender);
        let size = GridSize {
            columns: usize::from(MIN_PTY_COLUMNS),
            rows: usize::from(INITIAL_ROWS),
        };
        let term = Term::new(Config::default(), &size, listener.clone());
        let term = Arc::new(FairMutex::new(term));

        let options = Options {
            shell: Some(Shell::new(
                command.program.to_string_lossy().into_owned(),
                command.args,
            )),
            working_directory: Some(command.working_dir),
            drain_on_exit: true,
            env: command.env,
            #[cfg(windows)]
            escape_args: true,
        };
        let window_size = WindowSize {
            num_lines: INITIAL_ROWS,
            num_cols: MIN_PTY_COLUMNS,
            cell_width: 1,
            cell_height: 1,
        };
        let line_seen = Arc::new(AtomicBool::new(false));
        let pty = tty::new(&options, window_size, 0)?;
        let child = ChildProcess::of(&pty)?;
        let pty = WatchedPty::new(pty, LineWatch::new(command.watch), Arc::clone(&line_seen));
        let event_loop = EventLoop::new(Arc::clone(&term), listener, pty, true, false)?;
        let pty = event_loop.channel();
        // Detached: the child's exit or our drop ends the thread, and dropping its loop hangs up.
        drop(event_loop.spawn());

        Ok(Spawned { term, pty, child, line_seen, events })
    }

    pub(crate) fn open(
        spawned: Spawned,
        font_fallbacks: FontFallbacks,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| Self::new(spawned, font_fallbacks, cx))
    }

    fn new(spawned: Spawned, font_fallbacks: FontFallbacks, cx: &mut Context<'_, Self>) -> Self {
        let Spawned { term, pty, child, line_seen, mut events } = spawned;
        let events = cx.spawn(async move |this, cx| {
            while let Some(first) = events.recv().await {
                let mut batch = vec![first];
                while let Ok(next) = events.try_recv() {
                    batch.push(next);
                }

                let handled = this.update(cx, |terminal, cx| {
                    for event in batch {
                        terminal.handle(event, cx);
                    }
                });
                if handled.is_err() {
                    break;
                }
            }
        });

        let focus = cx.focus_handle().tab_stop(true);
        let terminal = cx.entity().downgrade();
        // The PTY hangup covers a crash, so a clean quit kills a server that's still running.
        let quit = cx.on_app_quit(|terminal, _| {
            terminal.kill();
            async {}
        });

        let keys = cx.intercept_keystrokes({
            let focus = focus.clone();
            move |event, window, cx| {
                let keystroke = &event.keystroke;
                if !focus.is_focused(window)
                    || keystroke.is_modifier_key()
                    || input::is_app_chord(keystroke)
                {
                    return;
                }

                let typed = terminal.update(cx, |terminal, _| terminal.type_key(keystroke));
                if typed.unwrap_or(false) {
                    cx.stop_propagation();
                }
            }
        });

        Self {
            term,
            pty,
            child,
            exited: false,
            line_seen,
            line_reported: false,
            focus,
            font_fallbacks,
            layout: Rc::default(),
            first_column: 0,
            scroll: Point::default(),
            selecting: false,
            _events: events,
            _keys: keys,
            _quit: quit,
        }
    }

    pub(crate) fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.pty.send(Msg::Input(bytes.into()));
    }

    /// Kills the program outright, unless it already exited.
    ///
    /// SIGKILL to its process group on Unix, `TerminateProcess` on Windows.
    pub(crate) fn kill(&self) {
        if !self.exited {
            self.child.kill();
        }
    }

    /// The last `lines` lines of output, scrollback included, as plain text.
    pub(crate) fn recent_text(&self, lines: usize) -> String {
        let term = self.term.lock();
        let bottom = term.bottommost_line();
        let top = term.topmost_line().max(bottom - lines.saturating_sub(1));

        term.bounds_to_string(
            GridPoint::new(top, Column(0)),
            GridPoint::new(bottom, term.last_column()),
        )
    }

    fn handle(&mut self, event: Event, cx: &mut Context<'_, Self>) {
        match event {
            Event::Wakeup => {
                if !self.line_reported && self.line_seen.load(Ordering::Relaxed) {
                    self.line_reported = true;
                    cx.emit(TerminalEvent::LineSeen);
                }
                cx.notify();
            }
            Event::PtyWrite(reply) => self.write(reply.into_bytes()),
            Event::ChildExit(status) => {
                self.exited = true;
                cx.emit(TerminalEvent::Exited(status.code()));
            }
            _ => {}
        }
    }

    /// Sends the key's bytes, and says whether it had any.
    fn type_key(&mut self, keystroke: &gpui_kit::Keystroke) -> bool {
        let cursor_keys = if self.term.lock().mode().contains(TermMode::APP_CURSOR) {
            CursorKeys::Application
        } else {
            CursorKeys::Normal
        };

        let Some(bytes) = input::key_bytes(keystroke, cursor_keys) else {
            return false;
        };

        self.send_input(bytes);

        true
    }

    /// Writes what the user typed or pasted, and brings the prompt back into view.
    fn send_input(&mut self, bytes: Vec<u8>) {
        let mut term = self.term.lock();
        term.scroll_display(Scroll::Bottom);
        term.selection = None;
        drop(term);

        self.first_column = 0;
        self.write(bytes);
    }

    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<'_, Self>) {
        let text = self.term.lock().selection_to_string();
        if let Some(text) = text.filter(|text| !text.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn paste(&mut self, _: &PasteClipboard, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };

        let text = input::paste_text(&text);
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        if bracketed {
            self.send_input(
                format!("{BRACKETED_PASTE_START}{text}{BRACKETED_PASTE_END}").into_bytes(),
            );
        } else if text.contains('\r') {
            Self::confirm_paste(text, window, cx);
            return;
        } else {
            self.send_input(text.into_bytes());
        }

        cx.notify();
    }

    /// Asks first, since without bracketed paste every pasted line runs as soon as it lands.
    fn confirm_paste(text: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        if window.has_active_dialog(cx) {
            return;
        }

        let terminal = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let (terminal, text) = (terminal.clone(), text.clone());
            let paste = PillButton::accent("paste-confirm", t("terminal.paste_confirm"))
                .compact()
                .on_click(move |_, window, cx| {
                    let bytes = text.clone().into_bytes();
                    terminal
                        .update(cx, |terminal, cx| {
                            terminal.send_input(bytes);
                            cx.notify();
                        })
                        .ok();
                    window.close_dialog(cx);
                });
            let cancel = PillButton::standard("paste-cancel", t("server.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx));

            dialog_shell(
                dialog,
                DialogTheme::Informational,
                t("terminal.paste_title"),
                t("terminal.paste_description"),
                h_flex().gap(tokens::BUTTON_GAP).child(paste).child(cancel),
                cx,
            )
        });
    }

    fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.focus.focus(window, cx);
        let Some(layout) = self.layout.get() else {
            return;
        };

        let kind = match event.click_count {
            2 => SelectionType::Semantic,
            3.. => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        let mut term = self.term.lock();
        let cell = layout.cell_at(event.position, term.grid().display_offset());
        term.selection = Some(Selection::new(kind, cell, Side::Left));
        drop(term);

        self.selecting = true;
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(layout) = self
            .layout
            .get()
            .filter(|_| self.selecting && event.dragging())
        else {
            return;
        };

        let mut term = self.term.lock();
        let cell = layout.cell_at(event.position, term.grid().display_offset());
        if let Some(selection) = term.selection.as_mut() {
            selection.update(cell, Side::Right);
        }
        drop(term);

        cx.notify();
    }

    /// Ends a drag and copies what it selected.
    fn mouse_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.selecting) {
            return;
        }

        self.copy(&CopySelection, window, cx);
    }

    /// Scrolls the history up and down, and the wide grid sideways.
    fn scroll_wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(layout) = self.layout.get() else {
            return;
        };

        let mut delta = event.delta.pixel_delta(layout.cell.height);
        if event.modifiers.shift && delta.x == px(0.) {
            delta = point(delta.y, px(0.));
        }

        self.scroll += delta;

        let lines = render::steps(self.scroll.y, layout.cell.height);
        let columns = render::steps(self.scroll.x, layout.cell.width);
        self.scroll.y -= layout.cell.height * render::cells_signed(lines);
        self.scroll.x -= layout.cell.width * render::cells_signed(columns);

        if lines != 0 {
            self.term.lock().scroll_display(Scroll::Delta(lines));
        }

        if columns != 0 {
            let moved = isize::try_from(columns).unwrap_or(0);
            self.first_column = self.first_column.saturating_add_signed(-moved);
        }

        cx.notify();
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.kill();
        let _ = self.pty.send(Msg::Shutdown);
    }
}

impl Focusable for Terminal {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Terminal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let kit = cx.theme();
        let focused = self.focus.is_focused(window);
        let font = gpui_kit::Font {
            fallbacks: Some(self.font_fallbacks.clone()),
            ..font(kit.mono_font_family.clone())
        };
        let font_size = kit.mono_font_size;
        let palette = Palette::new(tokens::palette(cx), kit.mode);
        let border = if focused {
            tokens::accent(cx)
        } else {
            tokens::palette(cx).stroke
        };
        let cursor_style = if focused {
            CursorStyle::Block
        } else {
            CursorStyle::Outline
        };

        let term = Arc::clone(&self.term);
        let pty = self.pty.clone();
        let layout = Rc::clone(&self.layout);
        let first_column = self.first_column;

        let grid = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let cell = render::measure(&font, font_size, window);
                let columns = render::whole(bounds.size.width / cell.width).max(1);
                let rows = render::whole(bounds.size.height / cell.height).max(1);
                let grid_columns = columns.max(usize::from(MIN_PTY_COLUMNS));

                let mut term = term.lock();
                if term.columns() != grid_columns || term.screen_lines() != rows {
                    term.resize(GridSize { columns: grid_columns, rows });
                    let _ = pty.send(Msg::Resize(window_size(grid_columns, rows, cell)));
                }

                let now = Layout {
                    origin: bounds.origin,
                    cell,
                    columns,
                    rows,
                    first_column: first_column.min(grid_columns - columns),
                };
                layout.set(Some(now));
                let frame = render::frame(&term, &now, cursor_style, &palette);
                drop(term);

                render::paint(frame, &now, &font, font_size, window, cx);
            },
        )
        .size_full();

        div()
            .id("terminal")
            .role(Role::Terminal)
            .aria_label(t("terminal.label"))
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(|_: &LeaveTerminal, window, cx| window.focus_next(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .size_full()
            .p(tokens::TERMINAL_PAD)
            .overflow_hidden()
            .bg(palette.ground)
            .border_1()
            .border_color(border)
            .rounded(tokens::RADIUS_PANEL)
            .child(grid)
    }
}

/// The grid's size, for `Term::new` and `Term::resize`.
#[derive(Clone, Copy)]
struct GridSize {
    columns: usize,
    rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }

    fn screen_lines(&self) -> usize {
        self.rows
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

fn window_size(columns: usize, rows: usize, cell: gpui_kit::Size<Pixels>) -> WindowSize {
    let narrow = |value: usize| u16::try_from(value).unwrap_or(u16::MAX);

    WindowSize {
        num_lines: narrow(rows),
        num_cols: narrow(columns),
        cell_width: narrow(render::whole(f32::from(cell.width))),
        cell_height: narrow(render::whole(f32::from(cell.height))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_never_shows_its_environment_values_in_debug() {
        let command = Command {
            program: PathBuf::from("open-shen"),
            args: vec!["--config".to_owned()],
            working_dir: PathBuf::from("server"),
            env: HashMap::from([(
                "OPEN_SHEN_ADMIN_TOKEN".to_owned(),
                "secret-token".to_owned(),
            )]),
            watch: |_| false,
        };

        let shown = format!("{command:?}");

        assert!(!shown.contains("secret-token"), "{shown}");
        assert!(shown.contains("OPEN_SHEN_ADMIN_TOKEN"), "{shown}");
        assert!(shown.contains("--config"), "{shown}");
    }
}
