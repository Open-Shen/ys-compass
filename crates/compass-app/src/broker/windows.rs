use std::collections::HashMap;
use std::ffi::{OsStr, OsString, c_void};
use std::fs::{self, File, OpenOptions};
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;
use std::{env, io, mem, process, ptr, slice};

use compass_core::game::{self, LaunchSpec, without_verbatim_prefix};
use compass_core::openshen;
use compass_core::openshen::local::ServerPaths;
use compass_core::openshen::offline::{self, Layout, Target};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use tokio::time;
use tracing::{debug, info, warn};
use windows_sys::Win32::Foundation::{ERROR_CANCELLED, HANDLE, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::Cryptography::{
    CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW,
};
use windows_sys::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOCATION_CHECK_NONE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE,
    WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvSignerFromChain,
    WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FILE_NAME_NORMALIZED,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo, FileIdInfo,
    GetDriveTypeW, GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
    GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, SECURITY_IDENTIFICATION,
    VOLUME_NAME_DOS,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    FSCTL_GET_EXTERNAL_BACKING, FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_FILE_USN_DATA,
    FSCTL_WRITE_USN_CLOSE_RECORD, USN_JOURNAL_DATA_V0, USN_RECORD_V2, WOF_EXTERNAL_INFO,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessId, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows_sys::Win32::UI::Shell::{
    SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, SW_HIDE};
use windows_sys::core::BOOL;

use super::{
    BrokerError, GameRequest, Holds, LaunchRequest, PIPE_PREFIX, RegisterRequest, ReleaseRequest,
    Reply, Request, Stamp, WOF_REPARSE_TAG, arguments, check_game, check_launch, check_register,
    encode_frame, is_device_path, is_plain_absolute, is_publisher, parse_arguments, read_frame,
    send, unsettled, untouched, write_frame,
};

/// `PHCM_EXPOSE_PLACEHOLDERS`, from ntifs.h.
const EXPOSE_PLACEHOLDERS: i8 = 2;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Long enough for Defender to scan a freshly updated game before it starts.
const REPLY_TIMEOUT: Duration = Duration::from_secs(120);

/// The broker's game exes that passed a full check, by canonical path, held deny-write as a lock.
type Locks = HashMap<PathBuf, Held>;

/// A game exe's deny-write handle, and its journal stamp from before the checks ran.
struct Held {
    file: File,
    stamp: Stamp,
}

static BROKER: Mutex<Broker> = Mutex::const_new(Broker { pipe: None, holds: Holds::new() });

struct Broker {
    /// Compass's one connection to the broker, `None` until it starts or after it's lost.
    pipe: Option<NamedPipeServer>,
    holds: Holds,
}

/// May a request start a broker, and with it a UAC prompt?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prompt {
    Allowed,
    Never,
}

/// A game the broker let go of for a job, checked and locked again once this drops.
pub(crate) struct Unlocked(PathBuf);

impl Drop for Unlocked {
    fn drop(&mut self) {
        let folder = mem::take(&mut self.0);
        match Handle::try_current() {
            // Detached, since `relock` logs its own failure.
            Ok(runtime) => drop(runtime.spawn(relock(folder))),
            Err(error) => warn!(
                "the game in {} stays unlocked, no runtime to lock it on: {error}",
                folder.display()
            ),
        }
    }
}

/// Starts the broker for the session behind one UAC prompt, then has it lock each listed game.
///
/// A decline or a refusal only logs.
pub(crate) async fn start_for_session(folders: Vec<PathBuf>) {
    let mut broker = BROKER.lock().await;
    match start().await {
        Ok(pipe) => broker.pipe = Some(pipe),
        Err(error) => {
            warn!("no elevated helper for now, the next launch asks again: {error}");
            return;
        }
    }

    // Let go, so a launch waits for one check at most.
    drop(broker);

    for folder in folders {
        if let Err(error) = lock_game(folder).await {
            warn!("stopped checking the games at startup: {error}");
            return;
        }
    }
}

/// Has the broker let go of the game in `folder` until the job holding the guard ends.
pub(crate) async fn unlock(folder: PathBuf) -> Unlocked {
    let mut broker = BROKER.lock().await;
    broker.holds.begin(&folder);
    release(&mut broker.pipe, folder.clone()).await;

    Unlocked(folder)
}

/// Has the broker let go of the game in `folder` for good, now no install lists it.
pub(crate) async fn leave(folder: PathBuf) {
    let mut broker = BROKER.lock().await;
    release(&mut broker.pipe, folder.clone()).await;
    broker.holds.leave(folder);
}

/// Moves the broker's lock from the game in `old` to the one in `new`, after a Locate.
pub(crate) async fn relocate(old: PathBuf, new: PathBuf) {
    leave(old).await;
    list(new).await;
}

/// Has the broker lock the game in `folder`, now an install lists it.
pub(crate) async fn list(folder: PathBuf) {
    BROKER.lock().await.holds.enter(&folder);

    if let Err(error) = lock_game(folder).await {
        warn!("couldn't lock a newly listed game: {error}");
    }
}

/// Has the broker on `pipe` let go of every game in `folder`, even one `Install::open` misreads.
///
/// With no broker running there's no lock to let go of.
/// A failure only logs, and the job then meets the lock as a sharing violation.
async fn release(pipe: &mut Option<NamedPipeServer>, folder: PathBuf) {
    if pipe.is_none() {
        return;
    }

    // The broker opens the folder without following links, so it's sent the real one.
    let folder = std::fs::canonicalize(&folder)
        .map_or(folder, |real| PathBuf::from(without_verbatim_prefix(&real)));
    let shown = folder.display().to_string();
    let request = Request::Release(ReleaseRequest { folder });
    match exchange_on(pipe, &request, Prompt::Never).await {
        Ok(Reply::Released) => debug!("the elevated helper let go of the game in {shown}"),
        Ok(reply) => warn!("the elevated helper may still hold the game in {shown}: {reply:?}"),
        Err(error) => warn!("the elevated helper may still hold the game in {shown}: {error}"),
    }
}

/// Ends one job's hold on `folder`, then locks its game again once no job writes it.
async fn relock(folder: PathBuf) {
    BROKER.lock().await.holds.end(&folder);

    if let Err(error) = lock_game(folder).await {
        warn!("couldn't lock the game again after its job: {error}");
    }
}

/// Has a running broker check and lock the game in `folder`, unless `Holds` keeps it off.
///
/// Never starts a broker.
/// Only a lost one is an error, a refusal just logs.
async fn lock_game(folder: PathBuf) -> Result<(), BrokerError> {
    let mut broker = BROKER.lock().await;
    if broker.pipe.is_none() || !broker.holds.may_lock(&folder) {
        return Ok(());
    }

    let Some(program) = game_exe(folder).await else {
        return Ok(());
    };

    let shown = program.display().to_string();
    let request = Request::Verify(GameRequest { program });
    match exchange_on(&mut broker.pipe, &request, Prompt::Never).await {
        Ok(Reply::Verified) => info!("the elevated helper checked and locked {shown}"),
        Ok(reply) => return Err(unexpected(&reply)),
        Err(BrokerError::Refused(reason)) => warn!("the elevated helper refused {shown}: {reason}"),
        Err(error) => return Err(error),
    }

    Ok(())
}

/// The game exe of the install in `folder`, if it has one.
async fn game_exe(folder: PathBuf) -> Option<PathBuf> {
    let found = tokio::task::spawn_blocking(move || {
        game::Install::open(&folder)
            .ok()
            .map(|install| install.executable())
            .filter(|exe| exe.is_file())
    });

    found.await.ok().flatten()
}

/// Starts the broker unless it runs, so a declined prompt shows before anything starts.
pub(crate) async fn ready() -> Result<(), BrokerError> {
    let mut broker = BROKER.lock().await;
    if broker.pipe.is_none() {
        broker.pipe = Some(start().await?);
    }

    Ok(())
}

/// Is a broker up already, so asking it costs no prompt?
pub(crate) async fn running() -> bool {
    BROKER.lock().await.pipe.is_some()
}

/// Starts the game `spec` names elevated through the broker, giving its pid.
pub(crate) async fn launch(spec: &LaunchSpec) -> Result<u32, BrokerError> {
    let request = Request::Launch(LaunchRequest {
        program: spec.program.clone(),
        args: spec.args.clone(),
        env: spec.env.clone(),
    });

    match exchange(&request, Prompt::Allowed).await? {
        Reply::Launched { pid } => Ok(pid),
        reply => Err(unexpected(&reply)),
    }
}

/// Has the broker write HKLM for `paths`' binary, unless `target` needs nothing.
///
/// The check runs unelevated, so values that already match never cost a prompt.
pub(crate) async fn register(
    paths: &ServerPaths,
    layout: Layout,
    target: &Target,
) -> Result<(), BrokerError> {
    let needed = {
        let (paths, target) = (paths.clone(), target.clone());
        tokio::task::spawn_blocking(move || offline::needs_reregister(&paths, layout, &target))
            .await
            .map_err(|error| BrokerError::Lost(io::Error::other(error)))??
    };

    if !needed {
        return Ok(());
    }

    let request = Request::Register(RegisterRequest {
        install_dir: paths.install_dir().to_owned(),
        user_dir: paths.user_dir().to_owned(),
        layout,
    });

    match exchange(&request, Prompt::Allowed).await? {
        Reply::Registered => Ok(()),
        reply => Err(unexpected(&reply)),
    }
}

async fn exchange(request: &Request, prompt: Prompt) -> Result<Reply, BrokerError> {
    exchange_on(&mut BROKER.lock().await.pipe, request, prompt).await
}

/// Sends `request` on `broker` and waits for the reply, starting a broker first if there's none.
///
/// With `Prompt::Never`, a missing or lost broker is an error instead.
async fn exchange_on(
    broker: &mut Option<NamedPipeServer>,
    request: &Request,
    prompt: Prompt,
) -> Result<Reply, BrokerError> {
    let frame = encode_frame(request).map_err(BrokerError::Unsendable)?;
    let mut pipe = match (broker.take(), prompt) {
        (Some(pipe), _) => pipe,
        (None, Prompt::Allowed) => start().await?,
        (None, Prompt::Never) => return Err(BrokerError::NotRunning),
    };

    // The size is checked, so a failed write means the broker exited without reading it.
    if let Err(error) = deliver(&mut pipe, &frame).await {
        if prompt == Prompt::Never {
            return Err(BrokerError::Lost(error));
        }

        info!("the elevated helper is gone ({error}), starting another");
        pipe = start().await?;
        deliver(&mut pipe, &frame)
            .await
            .map_err(BrokerError::Lost)?;
    }

    let reply = time::timeout(REPLY_TIMEOUT, read_frame(&mut pipe))
        .await
        .map_err(|_| BrokerError::TimedOut)?
        .map_err(BrokerError::Lost)?;

    *broker = Some(pipe);

    match reply {
        Reply::Refused(reason) => Err(BrokerError::Refused(reason)),
        reply => Ok(reply),
    }
}

/// Sends `frame`, first letting the broker pass the foreground on to a game it starts.
async fn deliver(pipe: &mut NamedPipeServer, frame: &[u8]) -> io::Result<()> {
    match pipe_pid(pipe.as_raw_handle(), GetNamedPipeClientProcessId) {
        // SAFETY: no preconditions; it only fails when Compass can't give the foreground away.
        Ok(broker) if unsafe { AllowSetForegroundWindow(broker) } != 0 => {}
        Ok(_) => debug!(
            "couldn't hand the foreground on: {}",
            io::Error::last_os_error()
        ),
        Err(error) => debug!("couldn't find the elevated helper's pid: {error}"),
    }

    send(pipe, frame).await
}

fn unexpected(reply: &Reply) -> BrokerError {
    BrokerError::Lost(io::Error::other(format!("unexpected reply {reply:?}")))
}

/// Creates the pipe, starts the broker on it behind the UAC prompt and waits for it to connect.
async fn start() -> Result<NamedPipeServer, BrokerError> {
    // Any 32 random bytes do, and the admin token's generator makes just that.
    let name = format!("{PIPE_PREFIX}{}", openshen::generate_admin_token());
    let pipe = create_pipe(&name).map_err(BrokerError::Start)?;

    let parameters = arguments(&name, process::id());
    let broker = tokio::task::spawn_blocking(move || run_elevated(&parameters))
        .await
        .map_err(|error| BrokerError::Start(io::Error::other(error)))??;

    time::timeout(CONNECT_TIMEOUT, pipe.connect())
        .await
        .map_err(|_| BrokerError::NotConnected)?
        .map_err(BrokerError::Start)?;

    let client =
        pipe_pid(pipe.as_raw_handle(), GetNamedPipeClientProcessId).map_err(BrokerError::Start)?;
    // SAFETY: `broker` is a process handle we own, open for the whole call.
    let started = unsafe { GetProcessId(broker.as_raw_handle()) };
    if client != started {
        return Err(BrokerError::Foreign(client));
    }

    info!("the elevated helper is up as pid {client}");

    Ok(pipe)
}

/// Creates the pipe's only instance, open to this user and Administrators, local clients only.
fn create_pipe(name: &str) -> io::Result<NamedPipeServer> {
    let descriptor = pipe_descriptor()?;
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).expect("a few bytes"),
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };

    let mut options = ServerOptions::new();
    options
        .first_pipe_instance(true)
        .max_instances(1)
        .reject_remote_clients(true);

    // SAFETY: `attributes` and the descriptor it points at outlive the call.
    unsafe { options.create_with_security_attributes_raw(name, (&raw mut attributes).cast()) }
}

/// Memory Windows handed us from `LocalAlloc`, freed on drop.
struct Local<T>(*mut T);

impl<T> Drop for Local<T> {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a Windows call that allocates with `LocalAlloc`.
        unsafe { LocalFree(self.0.cast()) };
    }
}

/// Builds the pipe's DACL: this user, plus Administrators for an over-the-shoulder prompt.
fn pipe_descriptor() -> io::Result<Local<c_void>> {
    let sddl = wide(format!("D:P(A;;GA;;;{})(A;;GA;;;BA)", user_sid()?));
    let mut descriptor = ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated and `descriptor` is a valid out pointer.
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor,
            ptr::null_mut(),
        )
    };
    if converted == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(Local(descriptor))
}

/// Gives the user this process runs as, as an SDDL SID like `S-1-5-21-...`.
fn user_sid() -> io::Result<String> {
    // SAFETY: no preconditions; the pseudo-handle needs no closing.
    let process = unsafe { GetCurrentProcess() };
    let mut token = ptr::null_mut();
    // SAFETY: `process` is valid and `token` is a valid out pointer.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `OpenProcessToken` succeeded, so the handle is ours to close.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };

    let mut size = 0;
    // SAFETY: a null buffer of length zero only asks for the size.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            ptr::null_mut(),
            0,
            &raw mut size,
        )
    };

    // `u64`s keep the buffer aligned for `TOKEN_USER`.
    let mut buffer = vec![0_u64; usize::try_from(size).expect("a token is small").div_ceil(8)];
    // SAFETY: `buffer` holds at least `size` bytes.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &raw mut size,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: the call above filled `buffer`, aligned for it, with a `TOKEN_USER`.
    let sid = unsafe { buffer.as_ptr().cast::<TOKEN_USER>().read() }
        .User
        .Sid;
    let mut text = ptr::null_mut();
    // SAFETY: `sid` points into `buffer`, still alive, and `text` is a valid out pointer.
    if unsafe { ConvertSidToStringSidW(sid, &raw mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }

    let text = Local(text);
    let mut length = 0;
    // SAFETY: the string is NUL-terminated, so each unit up to the NUL is readable.
    while unsafe { *text.0.wrapping_add(length) } != 0 {
        length += 1;
    }

    // SAFETY: those `length` units are initialized and live as long as `text`.
    let units = unsafe { slice::from_raw_parts(text.0, length) };

    Ok(String::from_utf16_lossy(units))
}

/// Starts this exe elevated and hidden with `parameters`, blocking on the UAC prompt.
fn run_elevated(parameters: &str) -> Result<OwnedHandle, BrokerError> {
    let exe = env::current_exe().map_err(BrokerError::Start)?;
    let (verb, file, parameters) = (wide("runas"), wide(&exe), wide(parameters));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).expect("a few hundred bytes"),
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: parameters.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };

    // SAFETY: `info` carries its size, and its strings are NUL-terminated and outlive the call.
    if unsafe { ShellExecuteExW(&raw mut info) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() == i32::try_from(ERROR_CANCELLED).ok() {
            return Err(BrokerError::Declined);
        }

        return Err(BrokerError::Start(error));
    }

    if info.hProcess.is_null() {
        return Err(BrokerError::Start(io::Error::other(
            "Windows gave no process handle",
        )));
    }

    // SAFETY: `SEE_MASK_NOCLOSEPROCESS` hands the process handle to us to close.
    Ok(unsafe { OwnedHandle::from_raw_handle(info.hProcess) })
}

fn pipe_pid(
    pipe: RawHandle,
    query: unsafe extern "system" fn(HANDLE, *mut u32) -> BOOL,
) -> io::Result<u32> {
    let mut pid = 0;
    // SAFETY: `pipe` is a live pipe handle and `pid` a valid out pointer.
    if unsafe { query(pipe, &raw mut pid) } == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(pid)
}

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Runs the broker on the pipe named after `--broker` until Compass hangs up.
///
/// It writes no file, not even a log, and a release build has no stderr: a failure leaves nothing.
pub(crate) fn serve(args: impl Iterator<Item = OsString>) -> ExitCode {
    expose_placeholders();
    let Some((pipe, parent)) = parse_arguments(args) else {
        eprintln!("usage: ys-compass --broker <pipe> <pid>");
        return ExitCode::FAILURE;
    };

    let served = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .and_then(|runtime| runtime.block_on(serve_pipe(&pipe, parent)));

    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("the elevated helper stopped: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Asks Windows to show the broker cloud placeholders as they are, never disguised as plain files.
fn expose_placeholders() {
    // SAFETY: the name ends in a NUL, and ntdll is loaded in every process.
    let ntdll = unsafe { GetModuleHandleW(wide("ntdll.dll").as_ptr()) };
    // SAFETY: as above, and the export's name ends in a NUL.
    let found = unsafe {
        GetProcAddress(
            ntdll,
            c"RtlSetProcessPlaceholderCompatibilityMode".as_ptr().cast(),
        )
    };
    // Bound by hand: a missing import (before Windows 10 1803) would stop Compass from loading.
    let Some(found) = found else {
        eprintln!("this Windows can't show the helper cloud placeholders undisguised");
        return;
    };

    // SAFETY: ntifs.h declares it `CHAR (CHAR Mode)`.
    let set = unsafe {
        mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(i8) -> i8>(
            found,
        )
    };
    // SAFETY: as above; it only sets a flag on our own process.
    let previous = unsafe { set(EXPOSE_PLACEHOLDERS) };
    // A negative return is a `PHCM_ERROR_*`, anything else the mode it replaced.
    if previous < 0 {
        eprintln!("couldn't show the helper cloud placeholders undisguised: error {previous}");
    }
}

async fn serve_pipe(name: &str, parent: u32) -> io::Result<()> {
    check_parent(parent)?;

    let mut pipe = ClientOptions::new().open(name)?;
    let server = pipe_pid(pipe.as_raw_handle(), GetNamedPipeServerProcessId)?;
    if server != parent {
        return Err(io::Error::other(format!(
            "pid {server}, not Compass's {parent}, serves the pipe"
        )));
    }

    let mut locks = Locks::new();
    loop {
        let request = match read_frame(&mut pipe).await {
            Ok(request) => request,
            Err(error) if is_hang_up(&error) => return Ok(()),
            Err(error) => return Err(error),
        };

        write_frame(&mut pipe, &handle(request, &mut locks)).await?;
    }
}

/// Refuses to serve unless Compass, by `parent` and its image, really started this broker.
///
/// UAC makes whoever asked for the prompt the elevated process's parent.
fn check_parent(parent: u32) -> io::Result<()> {
    let real = parent_pid()?;
    if real != parent {
        return Err(io::Error::other(format!(
            "pid {real}, not Compass's {parent}, started the broker"
        )));
    }

    // SAFETY: no preconditions; a failure gives null.
    let opened = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, parent) };
    if opened.is_null() {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: `OpenProcess` succeeded, so the handle is ours to close.
    let opened = unsafe { OwnedHandle::from_raw_handle(opened) };
    // SAFETY: no preconditions; the pseudo-handle needs no closing.
    let ours = image_path(unsafe { GetCurrentProcess() })?;
    let theirs = image_path(opened.as_raw_handle())?;
    if theirs != ours {
        return Err(io::Error::other(format!(
            "{} started the broker, not {}",
            theirs.display(),
            ours.display()
        )));
    }

    Ok(())
}

fn parent_pid() -> io::Result<u32> {
    // SAFETY: no preconditions; a failure gives `INVALID_HANDLE_VALUE`.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: the snapshot succeeded, so the handle is ours to close.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).expect("a few hundred bytes"),
        ..Default::default()
    };
    // SAFETY: `snapshot` is open and `entry` carries its size.
    let mut found = unsafe { Process32FirstW(snapshot.as_raw_handle(), &raw mut entry) };
    while found != 0 {
        if entry.th32ProcessID == process::id() {
            return Ok(entry.th32ParentProcessID);
        }

        // SAFETY: as above.
        found = unsafe { Process32NextW(snapshot.as_raw_handle(), &raw mut entry) };
    }

    Err(io::Error::other(
        "the broker isn't in its own process snapshot",
    ))
}

fn image_path(process: HANDLE) -> io::Result<PathBuf> {
    let mut buffer = vec![0_u16; 32 * 1024];
    let mut length = u32::try_from(buffer.len()).expect("32 Ki fits");
    // SAFETY: `process` allows limited queries and `buffer` holds `length` units.
    let read = unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            buffer.as_mut_ptr(),
            &raw mut length,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }

    let length = usize::try_from(length).expect("u32 fits in usize");

    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

fn is_hang_up(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof | io::ErrorKind::BrokenPipe
    )
}

fn handle(request: Request, locks: &mut Locks) -> Reply {
    let outcome = match request {
        Request::Launch(launch) => start_game(&launch, locks).map(|pid| Reply::Launched { pid }),
        Request::Verify(verify) => verify_game(&verify, locks).map(|()| Reply::Verified),
        Request::Release(release) => {
            release_folder(&release, locks);
            Ok(Reply::Released)
        }
        Request::Register(register) => write_hklm(&register).map(|()| Reply::Registered),
    };

    outcome.unwrap_or_else(Reply::Refused)
}

fn start_game(request: &LaunchRequest, locks: &mut Locks) -> Result<u32, String> {
    let checked = check_launch(request).map_err(|refusal| refusal.to_string())?;
    let program = PathBuf::from(without_verbatim_prefix(&checked.program));
    // Held past the spawn, so the file that runs is the one we checked.
    let held = checked_game(&program, &checked.program, locks)?;

    let child = Command::new(&program)
        .args(&request.args)
        .envs(request.env.iter().map(|(name, value)| (name, value)))
        .current_dir(without_verbatim_prefix(&checked.cwd))
        .spawn()
        .map_err(|error| format!("starting {}: {error}", checked.program.display()))?;

    // SAFETY: no preconditions; it only fails when the broker can't give the foreground away.
    unsafe { AllowSetForegroundWindow(child.id()) };

    // A game that can't stay locked is just checked again at its next launch.
    if lockable(&program).is_ok() && held.stamp.is_journaled() {
        locks.entry(checked.program).or_insert(held);
    }

    Ok(child.id())
}

/// Runs a launch's checks on the game without starting it, leaving it locked.
fn verify_game(request: &GameRequest, locks: &mut Locks) -> Result<(), String> {
    let checked = check_game(&request.program).map_err(|refusal| refusal.to_string())?;
    let program = PathBuf::from(without_verbatim_prefix(&checked.program));
    lockable(&program)?;

    let held = checked_game(&program, &checked.program, locks)?;
    if !held.stamp.is_journaled() {
        let why = if held.stamp.journal == 0 {
            "isn't in its drive's change journal"
        } else {
            "got no USN from its drive's change journal"
        };
        return Err(format!(
            "{} {why}, so it's checked at each launch",
            program.display()
        ));
    }

    locks.entry(checked.program).or_insert(held);

    Ok(())
}

fn release_folder(request: &ReleaseRequest, locks: &mut Locks) {
    // Never resolved, since opening a device path could reach someone's pipe.
    if is_device_path(&request.folder) || !is_plain_absolute(&request.folder) {
        return;
    }

    // A held game keeps its folder in place, so one that doesn't resolve holds nothing.
    if let Ok(folder) = open_bare(&request.folder).and_then(|folder| final_path(&folder)) {
        locks.retain(|game, _| game.parent() != Some(folder.as_path()));
    }
}

/// Opens the game and checks it's `canonical` and the publisher's, purging its image first.
///
/// Skips the signature and the purge while the file held in `locks` is untouched since.
fn checked_game(program: &Path, canonical: &Path, locks: &mut Locks) -> Result<Held, String> {
    if let Some(held) = locks.get(canonical) {
        let file = open_game(program, canonical)?;
        let stamp = stamp(program, file_usn(&file));
        if same_file(&held.file, &file) && untouched(held.stamp, stamp) {
            // A cloud provider can rewrite a file it holds no write handle to.
            if let Err(error) = check_settled(&file, program) {
                locks.remove(canonical);
                return Err(error);
            }

            return Ok(Held { file, stamp });
        }
    }

    // Dropped first, since our own deny-write handle would refuse the purge.
    locks.remove(canonical);
    // A purge only fails while something maps the image, the very case it's for.
    purge_image(program)?;
    let file = open_game(program, canonical)?;
    // Before the checks, so a change made during them shows at the next launch.
    let stamp = stamp(program, close_usn(&file));
    check_settled(&file, program)?;
    check_publisher(&file, program)?;

    Ok(Held { file, stamp })
}

/// Opens the game for writing and closes it, so NTFS drops an image cached from other bytes.
///
/// Fails instead while that image is mapped, the running game's included.
fn purge_image(program: &Path) -> Result<(), String> {
    let refused = |error: io::Error| {
        format!(
            "{} won't open for writing (read-only, an ACL, or a program still maps it): {error}",
            program.display()
        )
    };

    OpenOptions::new()
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(program)
        .map(drop)
        .map_err(refused)
}

/// Refuses to lock a game anywhere but a local fixed disk, where a share's server could write it.
fn lockable(program: &Path) -> Result<(), String> {
    let shown = program.display();
    let unlocked = |place: &str| format!("{shown} is on {place}, so it's checked at each launch");
    if program.as_os_str().to_string_lossy().starts_with(r"\\") {
        return Err(unlocked("a network share"));
    }

    match drive_type(program) {
        Ok(DRIVE_FIXED) => Ok(()),
        Ok(_) => Err(unlocked("a network, removable or virtual drive")),
        Err(error) => Err(format!("finding {shown}'s drive: {error}")),
    }
}

/// Gives the `GetDriveTypeW` kind of the volume `path` lies on, mounted folders included.
fn drive_type(path: &Path) -> io::Result<u32> {
    let root = volume_root(path)?;

    // SAFETY: `root` came back NUL-terminated, with the trailing backslash the call needs.
    Ok(unsafe { GetDriveTypeW(root.as_ptr()) })
}

/// The root folder of the volume `path` lies on, with a trailing backslash and a NUL.
fn volume_root(path: &Path) -> io::Result<Vec<u16>> {
    let path = wide(path);
    let mut root = vec![0_u16; path.len() + 1];
    let capacity = u32::try_from(root.len()).expect("a path fits in u32 units");
    // SAFETY: `path` ends in a NUL and `root` holds `capacity` units.
    let found = unsafe { GetVolumePathNameW(path.as_ptr(), root.as_mut_ptr(), capacity) };
    if found == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(root)
}

/// The journal stamp of the game at `program` with its `usn`; a part that failed is 0.
fn stamp(program: &Path, usn: io::Result<i64>) -> Stamp {
    Stamp {
        journal: journal_id(program).unwrap_or(0),
        usn: usn.unwrap_or(0),
    }
}

/// The id of the change journal on the volume `path` lies on, which changes if it's recreated.
fn journal_id(path: &Path) -> io::Result<u64> {
    let root = volume_root(path)?;
    let mut name = [0_u16; 64];
    let capacity = u32::try_from(name.len()).expect("64 fits");
    // SAFETY: `root` ends in a backslash and a NUL, and `name` holds `capacity` units.
    let found =
        unsafe { GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), capacity) };
    if found == 0 {
        return Err(io::Error::last_os_error());
    }

    // With its trailing backslash, `\\?\Volume{GUID}\` opens the root folder, not the volume.
    let length = name
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(name.len());
    let name = &name[..length];
    let name = name.strip_suffix(&[u16::from(b'\\')]).unwrap_or(name);
    let volume = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(OsString::from_wide(name))?;

    let mut data = USN_JOURNAL_DATA_V0::default();
    let size = u32::try_from(size_of::<USN_JOURNAL_DATA_V0>()).expect("a few bytes");
    let mut returned = 0;
    // SAFETY: `volume` is open and `data` holds `size` bytes.
    let read = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            FSCTL_QUERY_USN_JOURNAL,
            ptr::null(),
            0,
            (&raw mut data).cast(),
            size,
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(data.UsnJournalID)
}

/// Writes a close record for `file`, so NTFS forgets its reasons and any later change gets a USN.
fn close_usn(file: &File) -> io::Result<i64> {
    let mut usn = 0_i64;
    let size = u32::try_from(size_of::<i64>()).expect("8 bytes");
    let mut returned = 0;
    // SAFETY: `file` is open and `usn` holds `size` bytes.
    let written = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_WRITE_USN_CLOSE_RECORD,
            ptr::null(),
            0,
            (&raw mut usn).cast(),
            size,
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    if written == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok(usn)
}

/// The USN of the last change to `file` its volume's journal recorded.
fn file_usn(file: &File) -> io::Result<i64> {
    // A `USN_RECORD_V2` with the longest name NTFS allows fits in 1 KiB.
    let mut buffer = [0_u64; 128];
    let size = u32::try_from(size_of_val(&buffer)).expect("1 KiB");
    let mut returned = 0;
    // SAFETY: `file` is open and `buffer` holds `size` bytes.
    let read = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_READ_FILE_USN_DATA,
            ptr::null(),
            0,
            buffer.as_mut_ptr().cast(),
            size,
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }

    // SAFETY: the call wrote a record at the start of the 8-aligned buffer, V2 with no input.
    let record = unsafe { buffer.as_ptr().cast::<USN_RECORD_V2>().read() };
    if record.MajorVersion != 2 {
        return Err(io::Error::other(
            "the journal sent a record that isn't version 2",
        ));
    }

    Ok(record.Usn)
}

/// Opens the game denying writes and deletes, then checks it's `canonical`.
///
/// While the handle is open, neither the file nor a folder above it can be swapped or renamed.
fn open_game(program: &Path, canonical: &Path) -> Result<File, String> {
    let shown = program.display();
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(program)
        .map_err(|error| format!("opening {shown}: {error}"))?;

    // A trailing dot or space in a folder means something else once `\\?\` is gone.
    let opened = final_path(&file).map_err(|error| format!("resolving {shown}: {error}"))?;
    if opened != canonical {
        return Err(format!(
            "{shown} opens {}, not the file checked",
            opened.display()
        ));
    }

    Ok(file)
}

fn check_settled(file: &File, program: &Path) -> Result<(), String> {
    let shown = program.display();
    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    let size = u32::try_from(size_of::<FILE_ATTRIBUTE_TAG_INFO>()).expect("a few bytes");
    // SAFETY: `file` is open and `info` holds `size` bytes.
    let read = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            size,
        )
    };
    if read == 0 {
        let error = io::Error::last_os_error();
        return Err(format!("reading {shown}'s attributes: {error}"));
    }

    let provider = match info.ReparseTag {
        WOF_REPARSE_TAG => wof_provider(file),
        _ => 0,
    };
    match unsettled(info.FileAttributes, info.ReparseTag, provider) {
        Some(why) => Err(format!(
            "{shown} is {why}, so it may not run what was checked"
        )),
        None => Ok(()),
    }
}

/// The WOF provider backing `file`, or 0 if `FSCTL_GET_EXTERNAL_BACKING` won't say.
fn wof_provider(file: &File) -> u32 {
    // Room for `WOF_EXTERNAL_INFO` and either provider's record after it.
    let mut buffer = [0_u64; 8];
    let size = u32::try_from(size_of_val(&buffer)).expect("64 bytes");
    let mut returned = 0;
    // SAFETY: `file` is open and `buffer` holds `size` bytes.
    let read = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_GET_EXTERNAL_BACKING,
            ptr::null(),
            0,
            buffer.as_mut_ptr().cast(),
            size,
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    if read == 0 {
        return 0;
    }

    // SAFETY: the call wrote a `WOF_EXTERNAL_INFO` at the start of the 8-aligned buffer.
    unsafe { buffer.as_ptr().cast::<WOF_EXTERNAL_INFO>().read() }.Provider
}

fn check_publisher(file: &File, program: &Path) -> Result<(), String> {
    let shown = program.display();
    let signer = signer(file, program).map_err(|error| format!("{shown}'s signature: {error}"))?;
    if !is_publisher(&signer) {
        return Err(format!(
            "{shown} is signed by {signer:?}, not the game's publisher"
        ));
    }

    Ok(())
}

/// Are both handles on one file, by volume serial and 128-bit file id?
///
/// A handle we can't read is never the same, so it costs a full check.
fn same_file(held: &File, opened: &File) -> bool {
    match (file_id(held), file_id(opened)) {
        (Ok(held), Ok(opened)) => held == opened,
        _ => false,
    }
}

fn file_id(file: &File) -> io::Result<(u64, [u8; 16])> {
    let mut info = FILE_ID_INFO::default();
    let size = u32::try_from(size_of::<FILE_ID_INFO>()).expect("a few bytes");
    // SAFETY: `file` is open and `info` holds `size` bytes.
    let read = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size,
        )
    };
    if read == 0 {
        return Err(io::Error::last_os_error());
    }

    Ok((info.VolumeSerialNumber, info.FileId.Identifier))
}

/// The canonical path of the regular file `path` names, if it names one.
pub(super) fn resolve_file(path: &Path) -> Option<PathBuf> {
    let file = open_bare(path).ok()?;

    file.metadata()
        .ok()
        .filter(fs::Metadata::is_file)
        .and_then(|_| final_path(&file).ok())
}

/// Opens `path` for its name and attributes only, as `fs::canonicalize` does.
///
/// Identification level, so a pipe server it reaches learns who we are but can't act as us.
fn open_bare(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(path)
}

fn final_path(file: &File) -> io::Result<PathBuf> {
    let mut buffer = vec![0_u16; 512];
    loop {
        let capacity = u32::try_from(buffer.len()).expect("a path fits in u32 units");
        // SAFETY: `file` is open and `buffer` holds `capacity` units.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                capacity,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        };
        let length = usize::try_from(length).expect("u32 fits in usize");
        if length == 0 {
            return Err(io::Error::last_os_error());
        }

        // If the buffer is too small, we get the size it needs, counting the NUL.
        if length < buffer.len() {
            return Ok(PathBuf::from(OsString::from_wide(&buffer[..length])));
        }

        buffer.resize(length, 0);
    }
}

/// Verifies `file`'s Authenticode signature offline and gives its signer's name.
///
/// No revocation check, so no CRL or OCSP fetch can hang a launch.
fn signer(file: &File, path: &Path) -> io::Result<String> {
    let path = wide(path);
    let mut file_info = WINTRUST_FILE_INFO {
        cbStruct: u32::try_from(size_of::<WINTRUST_FILE_INFO>()).expect("a few bytes"),
        pcwszFilePath: path.as_ptr(),
        hFile: file.as_raw_handle(),
        pgKnownSubject: ptr::null_mut(),
    };
    let mut data = WINTRUST_DATA {
        cbStruct: u32::try_from(size_of::<WINTRUST_DATA>()).expect("a few bytes"),
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &raw mut file_info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_REVOCATION_CHECK_NONE,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;

    // SAFETY: `data` and what it points at outlive the call.
    let status =
        unsafe { WinVerifyTrust(ptr::null_mut(), &raw mut action, (&raw mut data).cast()) };
    let signer = match status {
        0 => signer_name(data.hWVTStateData),
        error => Err(io::Error::from_raw_os_error(error)),
    };

    // The verify keeps its state open until we close it, failed or not.
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: as above, and `data` still holds the verify's state.
    unsafe { WinVerifyTrust(ptr::null_mut(), &raw mut action, (&raw mut data).cast()) };

    signer
}

/// Reads the leaf certificate's subject out of a successful verify's state.
fn signer_name(state: HANDLE) -> io::Result<String> {
    let missing = || io::Error::other("the signature names no signer");
    // SAFETY: `state` is a successful verify's, open until the caller closes it.
    let provider = unsafe { WTHelperProvDataFromStateData(state) };
    if provider.is_null() {
        return Err(missing());
    }

    // SAFETY: `provider` came from the verify above and lives as long as its state.
    let signer = unsafe { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
    // SAFETY: a non-null signer points into the same state.
    let Some(signer) = (unsafe { signer.as_ref() }) else {
        return Err(missing());
    };
    if signer.csCertChain == 0 || signer.pasCertChain.is_null() {
        return Err(missing());
    }

    // SAFETY: the chain holds `csCertChain` entries, the leaf first.
    let leaf = unsafe { (*signer.pasCertChain).pCert };
    let mut name = [0_u16; 256];
    let capacity = u32::try_from(name.len()).expect("256 fits");
    // SAFETY: `leaf` is a live certificate and `name` holds `capacity` units.
    let length = unsafe {
        CertGetNameStringW(
            leaf,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            ptr::null(),
            name.as_mut_ptr(),
            capacity,
        )
    };
    let length = usize::try_from(length).expect("u32 fits in usize");

    // The length counts the NUL, so an empty name is 1.
    Ok(String::from_utf16_lossy(&name[..length.saturating_sub(1)]))
}

fn write_hklm(request: &RegisterRequest) -> Result<(), String> {
    let paths = check_register(request).map_err(|refusal| refusal.to_string())?;

    // On Windows every target is the one HKLM key, and Compass asked only after checking it.
    offline::reregister(&paths, request.layout, &Target::Offline(None))
        .map(|_| ())
        .map_err(|error| error.to_string())
}
