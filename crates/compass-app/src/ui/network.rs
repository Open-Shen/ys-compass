//! The Network page: how players reach the Local server, and the address to share.

use std::collections::HashMap;
use std::fmt::Display;
use std::fs;
use std::io::{self, Write as _};
use std::net::{IpAddr, Ipv4Addr};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use compass_core::network::agents::{self, AgentError, Platform, Tool};
use compass_core::network::frp::{self, FrpProxy};
use compass_core::network::playit::{self, PlayitOutput};
use compass_core::network::private::{self, ZeroTier};
use compass_core::network::upnp::{PortMapping, UpnpError};
use compass_core::network::{
    self as net, Active, Advertised, Method, NetworkSettings, Ports, Reach, lan,
};
use compass_core::openshen::{
    DEFAULT_GAME_PORT, DEFAULT_HTTP_PORT, ServerSettings, generate_admin_token,
};
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IconName, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, AsyncApp, ElementId, Entity, FontWeight, Global, Role, SharedString,
    Subscription, Task, Text, WeakEntity, Window, div, rems, text,
};
use tokio::sync::oneshot;
use tokio::sync::oneshot::error::TryRecvError;
use tracing::{debug, info, warn};

use super::server::ServerPage;
use super::theme;
use crate::i18n::{t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;
use crate::terminal::{Command, Spawned, Terminal, TerminalEvent};

/// In the order the page offers them.
const METHODS: [Method; 7] = [
    Method::LocalOnly,
    Method::Lan,
    Method::Upnp,
    Method::Frp,
    Method::Playit,
    Method::Tailscale,
    Method::ZeroTier,
];
const NETWORK_DIR: &str = "network";
const FRPC_CONFIG: &str = "frpc.toml";
const PLAYIT_SECRET: &str = "playit.toml";
const POLL_EVERY: Duration = Duration::from_secs(2);
/// playit reprints its claim link every 200 ms while it waits, so this window always holds it.
const PLAYIT_LINES: usize = 100;
const PLAYIT_TUNNELS_URL: &str = "https://playit.gg/account/tunnels";
const LOG_HEIGHT_REM: f32 = 16.;
/// How long quitting waits for the router to drop the last mapping.
const UNMAP_WAIT: Duration = Duration::from_secs(5);
const UNMAP_POLL: Duration = Duration::from_millis(100);
/// Matches how long Kit's Clipboard shows its check mark.
const COPIED_FOR: Duration = Duration::from_secs(2);
#[cfg(any(windows, test))]
const FIREWALL_RULE_HTTP: &str = "YS Compass Open Shen HTTP";
#[cfg(any(windows, test))]
const FIREWALL_RULE_GAME: &str = "YS Compass Open Shen game";

#[derive(Clone, Debug, PartialEq, Eq)]
enum RunState {
    Waiting(Waiting),
    Active(Reach),
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    Starting,
    Downloading(Tool),
    Connecting,
    Claim,
    Tunnels,
}

impl Waiting {
    fn describe(self) -> String {
        match self {
            Self::Starting => t("network.state_starting"),
            Self::Downloading(tool) => tf("network.state_downloading", &[("tool", &name(tool))]),
            Self::Connecting => t("network.state_connecting"),
            Self::Claim => t("network.state_claim"),
            Self::Tunnels => t("network.state_tunnels"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Failure {
    NoLan,
    UpnpSearch,
    UpnpNotPublic(IpAddr),
    UpnpRefused,
    Upnp,
    Tailscale,
    ZeroTierMissing,
    ZeroTierUnavailable,
    ZeroTierNone,
    FrpsAddress,
    FrpProxy(String),
    Unsupported(Tool),
    Download(Tool),
    Files,
    Spawn(Tool),
    Exited(Tool),
}

impl Failure {
    fn describe(&self) -> String {
        match self {
            Self::NoLan => t("network.error_no_lan"),
            Self::UpnpSearch => t("network.error_upnp_search"),
            Self::UpnpNotPublic(ip) => tf("network.error_upnp_not_public", &[("address", ip)]),
            Self::UpnpRefused => t("network.error_upnp_refused"),
            Self::Upnp => t("network.error_upnp"),
            Self::Tailscale => t("network.error_tailscale"),
            Self::ZeroTierMissing => t("network.error_zerotier_missing"),
            Self::ZeroTierUnavailable => t("network.error_zerotier_unavailable"),
            Self::ZeroTierNone => t("network.error_zerotier_none"),
            Self::FrpsAddress => t("network.error_frps_address"),
            Self::FrpProxy(proxy) => tf("network.error_frp_proxy", &[("proxy", proxy)]),
            Self::Unsupported(tool) => tf("network.error_unsupported", &[("tool", &name(*tool))]),
            Self::Download(tool) => tf("network.error_download", &[("tool", &name(*tool))]),
            Self::Files => t("network.error_files"),
            Self::Spawn(tool) => tf("network.error_spawn", &[("tool", &name(*tool))]),
            Self::Exited(tool) => tf("network.error_exited", &[("tool", &name(*tool))]),
        }
    }
}

fn name(tool: Tool) -> &'static str {
    match tool {
        Tool::Frpc => "frpc",
        Tool::Playit => "playit",
    }
}

fn upnp_failure(error: &UpnpError) -> Failure {
    match error {
        UpnpError::Search(_) => Failure::UpnpSearch,
        UpnpError::NotPublic(ip) => Failure::UpnpNotPublic(*ip),
        UpnpError::AddPort(_) => Failure::UpnpRefused,
        UpnpError::ExternalIp(_) | UpnpError::Io(_) => Failure::Upnp,
    }
}

/// Reachable once both proxies run, failed once frps refuses either.
fn frp_state(proxies: &[FrpProxy], ports: Ports) -> RunState {
    if let Some(reach) = net::choose(&Active::Frp(proxies.to_vec()), ports) {
        return RunState::Active(reach);
    }

    let refused = proxies.iter().find(|proxy| {
        [frp::HTTP_PROXY, frp::GAME_PROXY].contains(&proxy.name.as_str())
            && proxy.status == "start error"
    });
    match refused {
        Some(proxy) => RunState::Failed(Failure::FrpProxy(proxy.name.clone())),
        None => RunState::Waiting(Waiting::Connecting),
    }
}

/// Once reachable it stays so until playit exits, since its tunnel lines scroll away.
fn playit_state(previous: &RunState, output: &PlayitOutput, ports: Ports) -> RunState {
    if matches!(previous, RunState::Active(_)) {
        return previous.clone();
    }
    if let Some(reach) = net::choose(&Active::Playit(output.tunnels.clone()), ports) {
        return RunState::Active(reach);
    }

    if output.claim_url.is_some() && output.tunnels.is_empty() {
        RunState::Waiting(Waiting::Claim)
    } else {
        RunState::Waiting(Waiting::Tunnels)
    }
}

fn needs_restart(server: &ServerSettings, advertised: &Advertised) -> bool {
    server.advertise_host.as_deref() != Some(advertised.advertise_host.as_str())
        || server.advertise_port != advertised.advertise_port
}

/// `cmd.exe` arguments that replace both inbound rules for `program`, each removed by name first.
#[cfg(any(windows, test))]
fn windows_firewall_arguments(ports: Ports, program: &Path) -> String {
    let program = program.display();
    let rule = |name: &str, protocol: &str, port: u16| {
        format!(
            "netsh advfirewall firewall delete rule name=\"{name}\" >nul & \
             netsh advfirewall firewall add rule name=\"{name}\" dir=in action=allow \
             program=\"{program}\" protocol={protocol} localport={port}"
        )
    };

    format!(
        "/c {} & {}",
        rule(FIREWALL_RULE_HTTP, "TCP", ports.http),
        rule(FIREWALL_RULE_GAME, "UDP", ports.game)
    )
}

#[cfg(any(not(windows), test))]
fn linux_firewall_commands(ports: Ports) -> [String; 2] {
    let Ports { http, game } = ports;
    [
        format!(
            "sudo firewall-cmd --permanent --add-port={http}/tcp --add-port={game}/udp \
             && sudo firewall-cmd --reload"
        ),
        format!("sudo ufw allow {http}/tcp && sudo ufw allow {game}/udp"),
    ]
}

/// Runs System32's `cmd.exe` with `arguments` through the UAC prompt, if Windows started it.
///
/// Spelled out in full, so a `cmd.exe` planted on the search path never runs elevated.
#[cfg(windows)]
fn run_elevated_cmd(arguments: &str) -> bool {
    use std::ffi::{OsStr, OsString};
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    use std::ptr;

    use windows_sys::Win32::Foundation::MAX_PATH;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    /// Win16's convention: any value above it means success.
    const SHELL_EXECUTE_FAILED_MAX: usize = 32;

    let mut buffer = [0_u16; MAX_PATH as usize];
    // SAFETY: the buffer holds `MAX_PATH` units, the length passed with it.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), MAX_PATH) };
    // Zero is a failure, and a length past the buffer is the size it would have needed.
    let Some(length) = usize::try_from(length)
        .ok()
        .filter(|length| (1..buffer.len()).contains(length))
    else {
        warn!("Windows didn't give its system folder");
        return false;
    };
    let system_dir = PathBuf::from(OsString::from_wide(&buffer[..length]));

    let wide = |text: &OsStr| text.encode_wide().chain([0]).collect::<Vec<u16>>();
    let verb = wide(OsStr::new("runas"));
    let program = wide(system_dir.join("cmd.exe").as_os_str());
    let arguments = wide(OsStr::new(arguments));
    let directory = wide(system_dir.as_os_str());
    // SAFETY: every string is NUL-terminated and outlives the call.
    let instance = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            verb.as_ptr(),
            program.as_ptr(),
            arguments.as_ptr(),
            directory.as_ptr(),
            SW_HIDE,
        )
    };

    instance.addr() > SHELL_EXECUTE_FAILED_MAX
}

/// Limits a folder to `0o700` and a file to `0o600`, so other users can't read the secrets.
#[cfg(unix)]
fn make_private(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;

    let mode = if path.is_dir() { 0o700 } else { 0o600 };
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
}

#[cfg(not(unix))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "matches the Unix version its callers share"
)]
fn make_private(_: &Path) -> io::Result<()> {
    Ok(())
}

/// Writes `contents` readable by this user only, since it holds the frps token.
fn write_private(path: &Path, contents: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
        make_private(dir)?;
    }

    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    // The mode above applies only to a new file, so an older one is tightened too.
    let mut file = options.open(path)?;
    make_private(path)?;
    file.write_all(contents.as_bytes())
}

/// Creates playit's folder for this user only, and tightens a secret an earlier run left.
fn prepare_playit_files(dir: &Path, secret: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    make_private(dir)?;
    if secret.exists() {
        make_private(secret)?;
    }

    Ok(())
}

enum Started {
    Direct(IpAddr),
    Agent {
        tool: Tool,
        spawned: Spawned,
        /// frpc's binary and config, for `frpc status`.
        frpc: Option<(PathBuf, PathBuf)>,
    },
}

struct Agent {
    tool: Tool,
    terminal: Entity<Terminal>,
    _events: Subscription,
}

/// The method running beside one Ready server.
struct Run {
    install: InstallId,
    ports: Ports,
    method: Method,
    state: RunState,
    claim_url: Option<String>,
    /// Saved for the next start, while the running server still hands out the old address.
    restart_for: Option<String>,
    agent: Option<Agent>,
    /// Dropped with the run, which tells its port mapping task to unmap.
    _unmap_on_drop: Option<oneshot::Sender<()>>,
    cancel: Arc<AtomicBool>,
    _start: Option<Task<()>>,
    polling: Option<Task<()>>,
}

/// What the selected method's row found on this machine, before any run.
enum Detection {
    Checking,
    Lan(Vec<Ipv4Addr>),
    Tailscale(Option<Ipv4Addr>),
    ZeroTier(ZeroTier),
}

/// The latest port mapping task, owned here so a stop or a new run can't abort its unmap.
#[derive(Default)]
struct UpnpTask(Option<RuntimeTask<()>>);

impl Global for UpnpTask {}

/// Quits once the last port mapping is removed, or after `UNMAP_WAIT`.
pub(crate) fn quit_after_unmap(cx: &mut App) {
    cx.spawn(async move |cx| {
        let deadline = Instant::now() + UNMAP_WAIT;
        while Instant::now() < deadline && cx.update(unmapping) {
            cx.background_executor().timer(UNMAP_POLL).await;
        }

        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn unmapping(cx: &mut App) -> bool {
    cx.try_global::<UpnpTask>()
        .and_then(|task| task.0.as_ref())
        .is_some_and(|task| !task.is_finished())
}

/// Maps the ports once `previous` has unmapped, then holds them until `stop` is dropped.
///
/// A stop during the map lets it finish, so its unmap still runs.
async fn upnp_run(
    previous: Option<RuntimeTask<()>>,
    ports: Ports,
    mapped: oneshot::Sender<Result<IpAddr, UpnpError>>,
    mut stop: oneshot::Receiver<()>,
) {
    if let Some(previous) = previous {
        let _ = previous.await;
    }
    if stop.try_recv() == Err(TryRecvError::Closed) {
        return;
    }

    let mapping = match PortMapping::map(ports).await {
        Ok(mapping) => mapping,
        Err(error) => {
            let _ = mapped.send(Err(error));
            return;
        }
    };

    let _ = mapped.send(Ok(mapping.external_ip()));
    let _ = stop.await;
    mapping.unmap().await;
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FirewallAsk {
    Asking,
    Asked,
    Refused,
}

pub(crate) struct NetworkPage {
    store: Entity<SettingsStore>,
    server: Entity<ServerPage>,
    frps_address: Entity<InputState>,
    frps_token: Entity<InputState>,
    frps_invalid: bool,
    /// The server starts, runs or stops, so the method and its fields can't change.
    locked: bool,
    detection: Option<Detection>,
    run: Option<Run>,
    /// A Copy button was just pressed, which the live region announces.
    copied: bool,
    copied_reset: Option<Task<()>>,
    #[cfg(windows)]
    firewall: Option<FirewallAsk>,
    detecting: Option<Task<()>>,
    #[cfg(windows)]
    asking_firewall: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl NetworkPage {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        server: Entity<ServerPage>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let network = store.read(cx).settings().network.get_or_default();
        let frps_address = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("network.frps_address_placeholder"))
                .default_value(network.frps_address.clone())
        });
        let frps_token = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .default_value(network.frps_token.clone())
        });

        let committed =
            |event: &InputEvent| matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. });
        let subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe(&server, |page, server, cx| page.follow_server(&server, cx)),
            cx.subscribe(&frps_address, move |page, _, event, cx| {
                if committed(event) {
                    page.commit_frps_address(cx);
                }
            }),
            cx.subscribe(&frps_token, move |page, _, event, cx| {
                if committed(event) {
                    page.commit_frps_token(cx);
                }
            }),
        ];

        Self {
            store,
            server,
            frps_address,
            frps_token,
            frps_invalid: false,
            locked: false,
            detection: None,
            run: None,
            copied: false,
            copied_reset: None,
            #[cfg(windows)]
            firewall: None,
            detecting: None,
            #[cfg(windows)]
            asking_firewall: None,
            _subscriptions: subscriptions,
        }
    }

    /// Looks for the selected method's addresses, which only the shown page needs.
    pub(crate) fn shown(&mut self, cx: &mut Context<'_, Self>) {
        self.detect(self.network(cx).method, cx);
    }

    fn network(&self, cx: &App) -> NetworkSettings {
        self.store.read(cx).settings().network.get_or_default()
    }

    /// A newer version wrote `[network]`, so the page shows it and never writes over it.
    fn read_only(&self, cx: &App) -> bool {
        matches!(self.store.read(cx).settings().network, Lenient::Unknown(_))
    }

    fn update_network(&self, change: impl FnOnce(&mut NetworkSettings), cx: &mut App) {
        self.store.update(cx, |store, cx| {
            store.update_settings(
                |settings| {
                    if let Lenient::Known(network) = &mut settings.network {
                        change(network);
                    }
                },
                cx,
            );
        });
    }

    /// The running install, or the one selected while it's stopped.
    fn install<'a>(&'a self, cx: &'a App) -> Option<&'a Install> {
        let id = match &self.run {
            Some(run) => Some(&run.install),
            None => self.server.read(cx).install(),
        }?;

        self.store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|install| &install.id == id)
    }

    /// The running server's ports, or the selected install's while it's stopped.
    fn ports(&self, cx: &App) -> Ports {
        if let Some(run) = &self.run {
            return run.ports;
        }

        self.install(cx).map_or(
            Ports { http: DEFAULT_HTTP_PORT, game: DEFAULT_GAME_PORT },
            |install| Ports {
                http: install.server.http_port,
                game: install.server.game_port,
            },
        )
    }

    fn update_server(
        &mut self,
        change: impl FnOnce(&mut ServerSettings),
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.install(cx).map(|install| install.id.clone()) else {
            return;
        };
        if self.server.read(cx).busy() {
            return;
        }

        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(found) = installs.iter_mut().find(|install| install.id == id) {
                        change(&mut found.server);
                    }
                },
                cx,
            );
        });
    }

    fn copied(&mut self, cx: &mut Context<'_, Self>) {
        self.copied = true;
        self.copied_reset = Some(cx.spawn(async move |page, cx| {
            cx.background_executor().timer(COPIED_FOR).await;
            page.update(cx, |page, cx| {
                page.copied = false;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn select_method(&mut self, method: Method, cx: &mut Context<'_, Self>) {
        // Read live: the Server page may have started since this page last drew.
        let locked = self.server.read(cx).busy() || self.read_only(cx);
        if locked || self.network(cx).method == method {
            return;
        }

        self.update_network(|network| network.method = method, cx);
        self.detect(method, cx);
    }

    fn commit_frps_address(&mut self, cx: &mut Context<'_, Self>) {
        let text = self.frps_address.read(cx).value().trim().to_owned();
        self.frps_invalid = !text.is_empty() && frp::frps_address(&text).is_err();
        cx.notify();

        if !self.frps_invalid && text != self.network(cx).frps_address {
            self.update_network(|network| network.frps_address = text, cx);
        }
    }

    fn commit_frps_token(&mut self, cx: &mut Context<'_, Self>) {
        let token = self.frps_token.read(cx).value().to_string();
        if token != self.network(cx).frps_token {
            self.update_network(|network| network.frps_token = token, cx);
        }
    }

    /// Looks for what `method`'s row shows: this machine's LAN or private network addresses.
    fn detect(&mut self, method: Method, cx: &mut Context<'_, Self>) {
        let lookup = match method {
            Method::Lan => runtime::spawn(cx, async {
                let addresses = lan::lan_addresses().unwrap_or_else(|error| {
                    warn!("listing this machine's addresses failed: {error}");
                    Vec::new()
                });
                Detection::Lan(addresses)
            }),
            Method::Tailscale => runtime::spawn(cx, async {
                Detection::Tailscale(private::tailscale_ip().await)
            }),
            Method::ZeroTier => {
                runtime::spawn(cx, async { Detection::ZeroTier(private::zerotier().await) })
            }
            Method::LocalOnly | Method::Upnp | Method::Frp | Method::Playit => {
                self.detection = None;
                self.detecting = None;
                return;
            }
        };

        self.detection = Some(Detection::Checking);
        self.detecting = Some(cx.spawn(async move |page, cx| {
            let Ok(found) = lookup.await else {
                return;
            };
            page.update(cx, |page, cx| {
                page.detection = Some(found);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Starts the method once the server is Ready, and stops it as soon as it isn't.
    fn follow_server(&mut self, server: &Entity<ServerPage>, cx: &mut Context<'_, Self>) {
        let server = server.read(cx);
        let ready = server
            .ready()
            .map(|(install, ports)| (install.clone(), ports));
        let locked = server.busy();
        if locked != self.locked {
            self.locked = locked;
            cx.notify();
        }

        let running = self
            .run
            .as_ref()
            .map(|run| (run.install.clone(), run.ports));
        if running == ready {
            return;
        }

        self.stop_run(cx);
        if let Some((install, ports)) = ready {
            self.start_run(install, ports, cx);
        }
    }

    fn start_run(&mut self, install: InstallId, ports: Ports, cx: &mut Context<'_, Self>) {
        let network = self.network(cx);
        let method = network.method;
        let cancel = Arc::new(AtomicBool::new(false));
        info!(
            "starting the {method:?} network method on HTTP port {}",
            ports.http
        );

        let state = match net::choose(&Active::LocalOnly, ports) {
            Some(reach) if method == Method::LocalOnly => RunState::Active(reach),
            _ => RunState::Waiting(Waiting::Starting),
        };
        let (mapped, unmap_on_drop) = if method == Method::Upnp {
            let (mapped_sender, mapped) = oneshot::channel();
            let (stop, stopped) = oneshot::channel();
            let previous = cx.default_global::<UpnpTask>().0.take();
            let task = runtime::spawn(cx, upnp_run(previous, ports, mapped_sender, stopped));
            cx.global_mut::<UpnpTask>().0 = Some(task);
            (Some(mapped), Some(stop))
        } else {
            (None, None)
        };
        let start = (method != Method::LocalOnly).then(|| {
            let data_dir = self.store.read(cx).data_dir().to_owned();
            let cancel = Arc::clone(&cancel);
            cx.spawn(async move |page, cx| {
                let started =
                    start(&page, method, ports, network, data_dir, mapped, cancel, cx).await;
                page.update(cx, |page, cx| page.started(started, cx)).ok();
            })
        });

        self.run = Some(Run {
            install,
            ports,
            method,
            state,
            claim_url: None,
            restart_for: None,
            agent: None,
            _unmap_on_drop: unmap_on_drop,
            cancel,
            _start: start,
            polling: None,
        });
        cx.notify();
    }

    fn started(&mut self, started: Result<Started, Failure>, cx: &mut Context<'_, Self>) {
        let Some(run) = &mut self.run else {
            return;
        };

        match started {
            Ok(Started::Direct(ip)) => self.reached(&Active::Direct(ip), cx),
            Ok(Started::Agent { tool, spawned, frpc }) => {
                let terminal = Terminal::open(spawned, theme::font_fallbacks(), cx);
                let events = cx.subscribe(&terminal, move |page, _, event, cx| {
                    if let TerminalEvent::Exited(code) = event {
                        warn!("{} exited with {code:?}", name(tool));
                        page.set_state(RunState::Failed(Failure::Exited(tool)), cx);
                    }
                });
                run.agent = Some(Agent { tool, terminal, _events: events });
                run.polling = Some(cx.spawn(async move |page, cx| poll(page, frpc, cx).await));
                self.set_state(RunState::Waiting(Waiting::Connecting), cx);
            }
            Err(failure) => {
                warn!("the network method didn't start: {failure:?}");
                self.set_state(RunState::Failed(failure), cx);
            }
        }
    }

    fn reached(&mut self, active: &Active, cx: &mut Context<'_, Self>) {
        let Some(run) = &self.run else {
            return;
        };

        let state = net::choose(active, run.ports)
            .map_or(RunState::Waiting(Waiting::Connecting), RunState::Active);
        self.set_state(state, cx);
    }

    /// Takes the latest `frpc status`, or reads playit's recent output.
    fn polled(&mut self, proxies: Option<Vec<FrpProxy>>, cx: &mut Context<'_, Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let Some(agent) = &run.agent else {
            return;
        };
        if matches!(run.state, RunState::Failed(Failure::Exited(_))) {
            return;
        }

        let state = match agent.tool {
            Tool::Frpc => match proxies {
                Some(proxies) => frp_state(&proxies, run.ports),
                None => return,
            },
            Tool::Playit => {
                let text = agent.terminal.read(cx).recent_text(PLAYIT_LINES);
                let output = playit::parse_playit_output(&text);
                run.claim_url.clone_from(&output.claim_url);
                playit_state(&run.state, &output, run.ports)
            }
        };
        self.set_state(state, cx);
    }

    fn set_state(&mut self, state: RunState, cx: &mut Context<'_, Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        if run.state == state {
            return;
        }

        run.state = state;
        self.save_advertised(cx);
        cx.notify();
    }

    /// Saves the reached address for the running install when its server hands out another.
    fn save_advertised(&mut self, cx: &mut Context<'_, Self>) {
        let Some(run) = &mut self.run else {
            return;
        };
        let RunState::Active(reach) = &run.state else {
            return;
        };
        if run.method == Method::LocalOnly {
            return;
        }

        let advertised = net::advertise(&reach.game, run.ports.game);
        let install = run.install.clone();
        let stale = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|candidate| candidate.id == install)
            .is_some_and(|found| needs_restart(&found.server, &advertised));
        if !stale {
            return;
        }

        info!("advertising {} from the next start", reach.game);
        run.restart_for = Some(reach.http.to_string());
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    let found = installs
                        .iter_mut()
                        .find(|candidate| candidate.id == install);
                    if let Some(found) = found {
                        found.server.advertise_host = Some(advertised.advertise_host);
                        found.server.advertise_port = advertised.advertise_port;
                    }
                },
                cx,
            );
        });
    }

    fn stop_run(&mut self, cx: &mut Context<'_, Self>) {
        let Some(run) = self.run.take() else {
            return;
        };

        info!("stopping the {:?} network method", run.method);
        run.cancel.store(true, Ordering::Relaxed);
        if let Some(agent) = &run.agent {
            agent.terminal.read(cx).kill();
        }

        cx.notify();
    }

    fn restart_server(&mut self, cx: &mut Context<'_, Self>) {
        self.server.update(cx, ServerPage::restart);
    }

    #[cfg(windows)]
    fn allow_through_firewall(&mut self, ports: Ports, cx: &mut Context<'_, Self>) {
        let arguments = windows_firewall_arguments(ports, self.server.read(cx).binary());
        self.firewall = Some(FirewallAsk::Asking);
        self.asking_firewall = Some(cx.spawn(async move |page, cx| {
            let ran = cx
                .background_spawn(async move { run_elevated_cmd(&arguments) })
                .await;
            page.update(cx, |page, cx| {
                page.firewall = Some(if ran {
                    FirewallAsk::Asked
                } else {
                    FirewallAsk::Refused
                });
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "one call site, each value from the run it starts"
)]
async fn start(
    page: &WeakEntity<NetworkPage>,
    method: Method,
    ports: Ports,
    network: NetworkSettings,
    data_dir: PathBuf,
    mapped: Option<oneshot::Receiver<Result<IpAddr, UpnpError>>>,
    cancel: Arc<AtomicBool>,
    cx: &mut AsyncApp,
) -> Result<Started, Failure> {
    match method {
        Method::LocalOnly => Ok(Started::Direct(IpAddr::V4(Ipv4Addr::LOCALHOST))),
        Method::Lan => {
            let found = cx.update(|cx| runtime::spawn(cx, async { lan::lan_address() }));
            match found.await {
                Ok(Ok(Some(ip))) => Ok(Started::Direct(IpAddr::V4(ip))),
                Ok(Ok(None)) | Err(_) => Err(Failure::NoLan),
                Ok(Err(error)) => {
                    warn!("finding this machine's LAN address failed: {error}");
                    Err(Failure::NoLan)
                }
            }
        }
        Method::Tailscale => {
            let found = cx.update(|cx| runtime::spawn(cx, private::tailscale_ip()));
            let ip = found.await.ok().flatten().ok_or(Failure::Tailscale)?;
            Ok(Started::Direct(IpAddr::V4(ip)))
        }
        Method::ZeroTier => {
            let found = cx.update(|cx| runtime::spawn(cx, private::zerotier()));
            match found.await {
                Ok(ZeroTier::Joined(ips)) => {
                    let ip = ips.first().ok_or(Failure::ZeroTierNone)?;
                    Ok(Started::Direct(IpAddr::V4(*ip)))
                }
                Ok(ZeroTier::NotInstalled) => Err(Failure::ZeroTierMissing),
                Ok(ZeroTier::Unavailable) | Err(_) => Err(Failure::ZeroTierUnavailable),
            }
        }
        Method::Upnp => {
            let Some(mapped) = mapped else {
                return Err(Failure::Upnp);
            };
            match mapped.await {
                Ok(Ok(external_ip)) => Ok(Started::Direct(external_ip)),
                Ok(Err(error)) => {
                    warn!("port mapping failed: {error}");
                    Err(upnp_failure(&error))
                }
                Err(_) => Err(Failure::Upnp),
            }
        }
        Method::Frp => start_agent(page, Tool::Frpc, ports, network, data_dir, cancel, cx).await,
        Method::Playit => {
            start_agent(page, Tool::Playit, ports, network, data_dir, cancel, cx).await
        }
    }
}

async fn start_agent(
    page: &WeakEntity<NetworkPage>,
    tool: Tool,
    ports: Ports,
    network: NetworkSettings,
    data_dir: PathBuf,
    cancel: Arc<AtomicBool>,
    cx: &mut AsyncApp,
) -> Result<Started, Failure> {
    let platform = Platform::CURRENT.ok_or(Failure::Unsupported(tool))?;
    let network_dir = data_dir.join(NETWORK_DIR);

    // The config goes first, so a bad frps address fails before any download.
    let (args, frpc_config) = match tool {
        Tool::Frpc => {
            let frps =
                frp::frps_address(&network.frps_address).map_err(|_| Failure::FrpsAddress)?;
            let config = network_dir.join(FRPC_CONFIG);
            let admin_port = frp::free_admin_port().map_err(|error| {
                warn!("finding a free port for frpc's admin API failed: {error}");
                Failure::Spawn(tool)
            })?;
            let password = generate_admin_token();
            let text = frp::frpc_toml(&frps, &network.frps_token, ports, admin_port, &password);
            let path = config.clone();
            cx.background_spawn(async move { write_private(&path, &text) })
                .await
                .map_err(|error| {
                    warn!("writing {} failed: {error}", config.display());
                    Failure::Files
                })?;

            let args = vec!["-c".to_owned(), config.to_string_lossy().into_owned()];
            (args, Some(config))
        }
        Tool::Playit => {
            let secret = network
                .playit_secret_path
                .unwrap_or_else(|| network_dir.join(PLAYIT_SECRET));
            let (dir, secret_path) = (network_dir.clone(), secret.clone());
            cx.background_spawn(async move { prepare_playit_files(&dir, &secret_path) })
                .await
                .map_err(|error| {
                    warn!("creating {} failed: {error}", network_dir.display());
                    Failure::Files
                })?;

            let args = vec![
                "--secret_path".to_owned(),
                secret.to_string_lossy().into_owned(),
                "--stdout".to_owned(),
                "start".to_owned(),
            ];
            (args, None)
        }
    };

    let binary = match installed(&data_dir, tool, platform, cx).await {
        Some(binary) => binary,
        None => download(page, &data_dir, tool, platform, cancel, cx).await?,
    };

    let command = Command {
        program: binary.clone(),
        args,
        working_dir: network_dir,
        env: HashMap::new(),
        watch: |_| false,
    };
    let spawned = cx
        .background_spawn(async move { Terminal::spawn(command) })
        .await
        .map_err(|error| {
            warn!("starting {} failed: {error}", name(tool));
            Failure::Spawn(tool)
        })?;

    Ok(Started::Agent {
        tool,
        spawned,
        frpc: frpc_config.map(|config| (binary, config)),
    })
}

/// The tool's binary already in the data folder, found without asking GitHub.
async fn installed(
    data_dir: &Path,
    tool: Tool,
    platform: Platform,
    cx: &mut AsyncApp,
) -> Option<PathBuf> {
    let data_dir = data_dir.to_owned();
    let found = cx.update(|cx| {
        runtime::spawn(cx, async move {
            agents::installed(&data_dir, tool, platform).await
        })
    });

    found.await.ok().flatten()
}

async fn download(
    page: &WeakEntity<NetworkPage>,
    data_dir: &Path,
    tool: Tool,
    platform: Platform,
    cancel: Arc<AtomicBool>,
    cx: &mut AsyncApp,
) -> Result<PathBuf, Failure> {
    page.update(cx, |page, cx| {
        page.set_state(RunState::Waiting(Waiting::Downloading(tool)), cx);
    })
    .map_err(|_| Failure::Spawn(tool))?;

    let data_dir = data_dir.to_owned();
    let installing = cx.update(|cx| runtime::spawn(cx, install(data_dir, tool, platform, cancel)));
    match installing.await {
        Ok(Ok(binary)) => Ok(binary),
        Ok(Err(error)) => {
            warn!("installing {} failed: {error}", name(tool));
            Err(Failure::Download(tool))
        }
        Err(_) => Err(Failure::Download(tool)),
    }
}

/// Fetches the tool's release, then puts it in the data folder.
async fn install(
    data_dir: PathBuf,
    tool: Tool,
    platform: Platform,
    cancel: Arc<AtomicBool>,
) -> Result<PathBuf, AgentError> {
    let release = agents::release(tool).await?;
    agents::install(&data_dir, tool, &release, platform, move |_, _| {
        if cancel.load(Ordering::Relaxed) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .await
}

async fn poll(page: WeakEntity<NetworkPage>, frpc: Option<(PathBuf, PathBuf)>, cx: &mut AsyncApp) {
    loop {
        cx.background_executor().timer(POLL_EVERY).await;

        let proxies = match &frpc {
            Some((binary, config)) => {
                let (binary, config) = (binary.clone(), config.clone());
                let status = cx.update(|cx| {
                    runtime::spawn(cx, async move { frp::status(&binary, &config).await })
                });
                match status.await {
                    Ok(Ok(proxies)) => Some(proxies),
                    Ok(Err(error)) => {
                        debug!("frpc status: {error}");
                        None
                    }
                    Err(_) => None,
                }
            }
            None => None,
        };

        if page
            .update(cx, |page, cx| page.polled(proxies, cx))
            .is_err()
        {
            break;
        }
    }
}

impl Render for NetworkPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let network = self.network(cx);
        let ports = self.ports(cx);
        let direct = matches!(
            network.method,
            Method::Lan | Method::Upnp | Method::Tailscale | Method::ZeroTier
        );

        let copied = if self.copied {
            t("network.copied")
        } else {
            String::new()
        };

        div()
            .id("network-page")
            .size_full()
            .overflow_y_scroll()
            .child(
                LiveRegion::new("network-copied", copied)
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
            .child(
                v_flex()
                    .gap_4()
                    .child(self.render_status(cx))
                    .child(self.render_methods(&network, ports, cx))
                    .when(direct, |el| el.child(self.render_firewall(ports, cx)))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(text!(t("network.not_offered"))),
                    )
                    .children(self.render_log(cx)),
            )
    }
}

impl NetworkPage {
    fn render_status(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let card = h_flex()
            .id("network-state")
            .items_center()
            .gap_4()
            .p_4()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius);

        let Some(run) = &self.run else {
            let idle = v_flex()
                .gap_1()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::MEDIUM)
                        .child(text!(t("network.idle_title"))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(text!(t("network.idle_description"))),
                );
            return card.child(idle).into_any_element();
        };

        let (state, color) = match &run.state {
            RunState::Waiting(waiting) => (waiting.describe(), theme.foreground),
            RunState::Active(_) if run.method == Method::LocalOnly => {
                (t("network.state_local"), theme.foreground)
            }
            RunState::Active(_) => (t("network.state_active"), theme.success),
            RunState::Failed(_) => (t("network.state_failed"), theme.danger),
        };
        let mut summary = v_flex().gap_1().min_w_0().flex_1().child(
            LiveRegion::new("network-state-label", state)
                .text_base()
                .font_weight(FontWeight::MEDIUM)
                .text_color(color),
        );

        if let RunState::Active(reach) = &run.state {
            summary = summary.child(share(reach, cx.weak_entity(), cx));
        }
        if let RunState::Failed(failure) = &run.state {
            summary = summary.child(
                div()
                    .id("network-error")
                    .text_sm()
                    .text_color(theme.danger)
                    .child(text!(failure.describe())),
            );
        }
        if let Some(address) = &run.restart_for {
            summary = summary.child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .child(text!(tf("network.restart_needed", &[("address", address)]))),
                    )
                    .child(
                        Button::new("network-restart")
                            .icon(IconName::RefreshCw)
                            .label(t("network.restart"))
                            .on_click(cx.listener(|page, _, _, cx| page.restart_server(cx))),
                    ),
            );
        }

        let figure = match &run.state {
            RunState::Active(reach) => Some(key_figure(reach, cx)),
            RunState::Waiting(_) | RunState::Failed(_) => None,
        };

        card.child(summary).children(figure).into_any_element()
    }

    fn render_methods(
        &self,
        network: &NetworkSettings,
        ports: Ports,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let read_only = self.read_only(cx);
        let radios = METHODS.iter().map(|method| {
            let (label, description) = method_text(*method, ports);
            Radio::new(SharedString::from(format!("method-{method:?}")))
                .label(label)
                .aria_description(description.clone())
                .child(
                    div()
                        .text_xs()
                        .text_color(muted)
                        .child(Text::new_inaccessible(description.into())),
                )
        });
        let methods = RadioGroup::vertical("network-method")
            .children(radios)
            .selected_index(METHODS.iter().position(|method| *method == network.method))
            .disabled(self.locked || read_only)
            .on_change(cx.listener(|page, index: &usize, _, cx| {
                if let Some(method) = METHODS.get(*index) {
                    page.select_method(*method, cx);
                }
            }));

        let details = self.render_details(network.method, ports, cx);
        let accounts = (network.method != Method::LocalOnly)
            .then(|| self.render_accounts(cx))
            .flatten();
        let lock_note = if read_only {
            Some(t("network.read_only"))
        } else {
            self.locked.then(|| t("network.locked"))
        };
        let theme = cx.theme();
        let panel = v_flex()
            .gap_3()
            .p_3()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .child(methods)
            .children(lock_note.map(|note| {
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(text!(note))
            }))
            .children(accounts)
            .children(details.map(|details| {
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(details)
            }));

        section(
            "network-methods",
            t("network.methods"),
            panel.into_any_element(),
        )
    }

    /// The switch for the running or selected install, off for anyone not yet known.
    fn render_accounts(&self, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let allowed = self.install(cx)?.server.allow_new_accounts;
        let switch = Switch::new("network-allow-new-accounts")
            .checked(allowed)
            .label(t("network.allow_new_accounts"))
            .disabled(self.locked)
            .on_change(cx.listener(|page, on: &bool, _, cx| {
                page.update_server(|server| server.allow_new_accounts = *on, cx);
            }));

        Some(switch.into_any_element())
    }

    fn render_details(
        &self,
        method: Method,
        ports: Ports,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let theme = cx.theme();
        let note = |text: String| {
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(text!(text))
                .into_any_element()
        };

        match method {
            Method::LocalOnly | Method::Upnp => None,
            Method::Frp => Some(self.render_frp_fields(cx)),
            Method::Playit => Some(self.render_playit(ports, cx)),
            Method::Lan | Method::Tailscale | Method::ZeroTier => {
                let text = match self.detection.as_ref()? {
                    Detection::Checking => t("network.detecting"),
                    Detection::Lan(addresses) if addresses.is_empty() => t("network.error_no_lan"),
                    Detection::Lan(addresses) => return Some(lan_addresses(addresses, cx)),
                    Detection::Tailscale(Some(ip)) => tf("network.detected", &[("address", ip)]),
                    Detection::Tailscale(None) => t("network.error_tailscale"),
                    Detection::ZeroTier(ZeroTier::Joined(ips)) => match ips.first() {
                        Some(ip) => tf("network.detected", &[("address", ip)]),
                        None => t("network.error_zerotier_none"),
                    },
                    Detection::ZeroTier(ZeroTier::NotInstalled) => {
                        t("network.error_zerotier_missing")
                    }
                    Detection::ZeroTier(ZeroTier::Unavailable) => {
                        t("network.error_zerotier_unavailable")
                    }
                };
                Some(note(text))
            }
        }
    }

    fn render_frp_fields(&self, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let locked = self.locked || self.read_only(cx);
        let address = Input::new(&self.frps_address)
            .aria_label(t("network.frps_address"))
            .disabled(locked);
        let token = Input::new(&self.frps_token)
            .aria_label(t("network.frps_token"))
            .mask_toggle()
            .disabled(locked);

        v_flex()
            .gap_3()
            .child(super::field(
                "network-frps-address",
                t("network.frps_address"),
                None,
                address.into_any_element(),
                cx,
            ))
            .when(self.frps_invalid, |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(theme.danger)
                        .child(text!(t("network.error_frps_address"))),
                )
            })
            .child(super::field(
                "network-frps-token",
                t("network.frps_token"),
                Some(t("network.frps_token_description")),
                token.into_any_element(),
                cx,
            ))
            .into_any_element()
    }

    fn render_playit(&self, ports: Ports, cx: &App) -> AnyElement {
        let theme = cx.theme();
        let claim = self.run.as_ref().and_then(|run| run.claim_url.clone());
        let tunnels = tf(
            "network.playit_tunnels",
            &[("game", &ports.game), ("http", &ports.http)],
        );

        v_flex()
            .gap_2()
            .children(claim.map(|url| {
                Button::new("network-playit-claim")
                    .icon(IconName::ExternalLink)
                    .label(t("network.playit_claim"))
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(text!(tunnels)),
            )
            .child(
                h_flex().child(
                    Button::new("network-playit-tunnels")
                        .ghost()
                        .icon(IconName::ExternalLink)
                        .label(t("network.playit_open"))
                        .on_click(|_, _, cx| cx.open_url(PLAYIT_TUNNELS_URL)),
                ),
            )
            .into_any_element()
    }

    #[cfg_attr(
        not(windows),
        expect(
            clippy::unused_self,
            reason = "only Windows shows the prompt's outcome"
        )
    )]
    fn render_firewall(&self, ports: Ports, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let panel = v_flex()
            .gap_2()
            .p_3()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius);

        #[cfg(windows)]
        let panel = {
            let outcome = match self.firewall {
                Some(FirewallAsk::Asked) => Some((t("network.firewall_asked"), theme.foreground)),
                Some(FirewallAsk::Refused) => Some((t("network.firewall_refused"), theme.danger)),
                Some(FirewallAsk::Asking) | None => None,
            };
            panel
                .child(div().text_sm().child(text!(t("network.firewall_windows"))))
                .child(
                    h_flex().child(
                        Button::new("network-firewall")
                            .label(t("network.firewall_allow"))
                            .loading(self.firewall == Some(FirewallAsk::Asking))
                            .on_click(cx.listener(move |page, _, _, cx| {
                                page.allow_through_firewall(ports, cx);
                            })),
                    ),
                )
                .children(outcome.map(|(outcome, color)| {
                    div()
                        .id("network-firewall-outcome")
                        .role(Role::Status)
                        .text_sm()
                        .text_color(color)
                        .child(text!(outcome))
                }))
        };

        #[cfg(not(windows))]
        let panel =
            {
                let mono = theme.mono_font_family.clone();
                let page = cx.weak_entity();
                let commands = linux_firewall_commands(ports);
                panel
                    .child(div().text_sm().child(text!(t("network.firewall_linux"))))
                    .children(commands.into_iter().enumerate().map(|(index, command)| {
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().min_w_0().text_xs().font_family(mono.clone()).child(
                                text!(id = ("network-firewall-command", index), command.clone()),
                            ))
                            .child(copy_button(
                                ("network-firewall-copy", index),
                                command,
                                t("network.copy_command"),
                                page.clone(),
                            ))
                    }))
            };

        section(
            "network-firewall-section",
            t("network.firewall"),
            panel.into_any_element(),
        )
    }

    fn render_log(&self, cx: &App) -> Option<AnyElement> {
        let agent = self.run.as_ref()?.agent.as_ref()?;
        let log = div()
            .h(rems(LOG_HEIGHT_REM))
            .border_1()
            .border_color(cx.theme().border)
            .child(agent.terminal.clone());

        Some(section(
            "network-log",
            tf("network.log", &[("tool", &name(agent.tool))]),
            log.into_any_element(),
        ))
    }
}

/// A Copy button whose copy the page's live region announces, since Kit's only swaps its icon.
fn copy_button(
    id: impl Into<ElementId>,
    value: String,
    label: String,
    page: WeakEntity<NetworkPage>,
) -> Clipboard {
    Clipboard::new(id)
        .value(value)
        .accessibility_label(label.clone())
        .tooltip(label)
        .on_copied(move |_, _, cx| {
            page.update(cx, NetworkPage::copied).ok();
        })
}

/// This machine's private addresses, each with its own Copy.
fn lan_addresses(addresses: &[Ipv4Addr], cx: &Context<'_, NetworkPage>) -> AnyElement {
    let theme = cx.theme();
    let rows = addresses.iter().enumerate().map(|(index, address)| {
        let address = address.to_string();
        h_flex()
            .gap_2()
            .items_center()
            .child(
                div()
                    .text_sm()
                    .font_family(theme.mono_font_family.clone())
                    .child(text!(id = ("network-lan-address", index), address.clone())),
            )
            .child(copy_button(
                ("network-lan-copy", index),
                address,
                t("network.copy"),
                cx.weak_entity(),
            ))
    });

    v_flex()
        .gap_1()
        .child(div().text_sm().child(text!(t("network.lan_addresses"))))
        .children(rows)
        .into_any_element()
}

/// The address a friend pastes into Hosted mode, with Copy, over the game's own address.
fn share(reach: &Reach, page: WeakEntity<NetworkPage>, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let mono = theme.mono_font_family.clone();
    let address = reach.http.to_string();

    v_flex()
        .gap_1()
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_sm()
                        .font_family(mono.clone())
                        .child(text!(id = "network-share", address.clone())),
                )
                .child(copy_button(
                    "network-share-copy",
                    address,
                    t("network.copy"),
                    page,
                )),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .font_family(mono)
                .child(text!(tf(
                    "network.game_address",
                    &[("address", &reach.game)]
                ))),
        )
}

fn key_figure(reach: &Reach, cx: &App) -> impl IntoElement {
    let theme = cx.theme();

    v_flex()
        .items_end()
        .child(
            div()
                .id("network-port")
                .role(Role::Label)
                .aria_label(tf(
                    "network.port_label",
                    &[("port", &reach.http.port()), ("host", &reach.http.host())],
                ))
                // taste: allow display-type
                .text_3xl()
                .font_family(theme.mono_font_family.clone())
                .child(Text::new_inaccessible(reach.http.port().to_string().into())),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(Text::new_inaccessible(reach.http.host().to_owned().into())),
        )
}

fn method_text(method: Method, ports: Ports) -> (String, String) {
    let args: [(&str, &dyn Display); 2] = [("game", &ports.game), ("http", &ports.http)];
    match method {
        Method::LocalOnly => (
            t("network.method_local_only"),
            t("network.method_local_only_description"),
        ),
        Method::Lan => (t("network.method_lan"), t("network.method_lan_description")),
        Method::Upnp => (
            t("network.method_upnp"),
            tf("network.method_upnp_description", &args),
        ),
        Method::Frp => (t("network.method_frp"), t("network.method_frp_description")),
        Method::Playit => (
            t("network.method_playit"),
            t("network.method_playit_description"),
        ),
        Method::Tailscale => (
            t("network.method_tailscale"),
            t("network.method_tailscale_description"),
        ),
        Method::ZeroTier => (
            t("network.method_zerotier"),
            t("network.method_zerotier_description"),
        ),
    }
}

fn section(id: &'static str, title: String, body: AnyElement) -> AnyElement {
    v_flex()
        .gap_2()
        .child(
            div()
                .id(id)
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(Text::new_inaccessible(title.into())),
        )
        .child(body)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use compass_core::network::playit::{PlayitTunnel, Protocol};
    use compass_core::openshen::ServerAddress;

    use super::*;

    const PORTS: Ports = Ports { http: 8080, game: 22102 };

    fn proxy(name: &str, status: &str, remote: &str) -> FrpProxy {
        FrpProxy {
            name: name.to_owned(),
            status: status.to_owned(),
            remote_addr: remote.to_owned(),
        }
    }

    fn address(text: &str) -> ServerAddress {
        ServerAddress::parse(text).expect("valid address")
    }

    #[test]
    fn frp_is_reachable_once_both_proxies_run_and_failed_once_frps_refuses_one() {
        let running = [
            proxy(frp::HTTP_PROXY, "running", "frps.example.org:8080"),
            proxy(frp::GAME_PROXY, "running", "frps.example.org:22102"),
        ];
        let RunState::Active(reach) = frp_state(&running, PORTS) else {
            panic!("both running should be reachable")
        };
        assert_eq!(reach.http, address("frps.example.org:8080"), "HTTP");

        let starting = [running[0].clone(), proxy(frp::GAME_PROXY, "wait start", "")];
        assert_eq!(
            frp_state(&starting, PORTS),
            RunState::Waiting(Waiting::Connecting),
            "still starting"
        );
        let refused = [
            running[0].clone(),
            proxy(frp::GAME_PROXY, "start error", ""),
        ];
        assert_eq!(
            frp_state(&refused, PORTS),
            RunState::Failed(Failure::FrpProxy(frp::GAME_PROXY.to_owned())),
            "refused"
        );
        assert_eq!(
            frp_state(&[proxy("someone-else", "start error", "")], PORTS),
            RunState::Waiting(Waiting::Connecting),
            "another proxy's error isn't ours"
        );
    }

    #[test]
    fn playit_waits_for_the_claim_then_for_both_tunnels() {
        let claim = PlayitOutput {
            claim_url: Some("https://playit.gg/claim/4e1a9c02f7".to_owned()),
            tunnels: Vec::new(),
        };
        let starting = RunState::Waiting(Waiting::Starting);
        assert_eq!(
            playit_state(&starting, &claim, PORTS),
            RunState::Waiting(Waiting::Claim),
            "unclaimed"
        );

        let tunnel = |public: &str, local_port, protocol| PlayitTunnel {
            public: address(public),
            local_port,
            protocol,
        };
        let mut output = PlayitOutput {
            claim_url: None,
            tunnels: vec![tunnel("web.gl.at.ply.gg:7012", 8080, Protocol::Tcp)],
        };
        assert_eq!(
            playit_state(&starting, &output, PORTS),
            RunState::Waiting(Waiting::Tunnels),
            "no game tunnel yet"
        );

        output
            .tunnels
            .push(tunnel("game.gl.at.ply.gg:41234", 22102, Protocol::Udp));
        let active = playit_state(&starting, &output, PORTS);
        let RunState::Active(reach) = &active else {
            panic!("both tunnels should be reachable")
        };
        assert_eq!(reach.game, address("game.gl.at.ply.gg:41234"), "game");
    }

    #[test]
    fn playit_stays_reachable_once_its_tunnel_lines_scroll_away() {
        let tunnel = |public: &str, local_port, protocol| PlayitTunnel {
            public: address(public),
            local_port,
            protocol,
        };
        let output = PlayitOutput {
            claim_url: None,
            tunnels: vec![
                tunnel("web.gl.at.ply.gg:7012", 8080, Protocol::Tcp),
                tunnel("game.gl.at.ply.gg:41234", 22102, Protocol::Udp),
            ],
        };
        let active = playit_state(&RunState::Waiting(Waiting::Tunnels), &output, PORTS);
        assert!(matches!(active, RunState::Active(_)), "{active:?}");

        let scrolled = PlayitOutput { claim_url: None, tunnels: Vec::new() };
        assert_eq!(playit_state(&active, &scrolled, PORTS), active);
    }

    #[test]
    fn a_restart_is_needed_only_when_the_saved_address_differs() {
        let advertised = Advertised {
            advertise_host: "203.0.113.7".to_owned(),
            advertise_port: None,
        };
        let saved = ServerSettings {
            advertise_host: Some("203.0.113.7".to_owned()),
            ..ServerSettings::default()
        };

        assert!(!needs_restart(&saved, &advertised), "same address");
        assert!(
            needs_restart(&ServerSettings::default(), &advertised),
            "nothing saved yet"
        );
        let moved = Advertised { advertise_port: Some(41234), ..advertised };
        assert!(needs_restart(&saved, &moved), "another port");
    }

    #[test]
    fn the_windows_rules_open_both_ports_and_replace_any_earlier_ones() {
        let program = Path::new(r"C:\Program Files\Open Shen\open-shen.exe");
        let arguments = windows_firewall_arguments(Ports { http: 18080, game: 22202 }, program);
        assert!(arguments.starts_with("/c "), "{arguments}");
        assert_eq!(
            arguments
                .matches(r#"program="C:\Program Files\Open Shen\open-shen.exe""#)
                .count(),
            2,
            "both rules only for the server: {arguments}"
        );
        assert!(
            arguments.contains("protocol=TCP localport=18080")
                && arguments.contains("protocol=UDP localport=22202"),
            "{arguments}"
        );
        assert_eq!(
            arguments.matches("delete rule").count(),
            2,
            "each rule removed first: {arguments}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_frpc_config_and_playit_secret_end_up_readable_by_this_user_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let mode = |path: &Path| fs::metadata(path).expect("exists").permissions().mode() & 0o777;
        let loosen = |path: &Path, mode| {
            fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
        };
        let data = tempfile::tempdir().expect("temp dir");
        let dir = data.path().join(NETWORK_DIR);
        let (config, secret) = (dir.join(FRPC_CONFIG), dir.join(PLAYIT_SECRET));

        fs::create_dir_all(&dir).expect("folder");
        fs::write(&config, "old").expect("earlier config");
        fs::write(&secret, "secret").expect("earlier secret");
        loosen(&dir, 0o755);
        loosen(&config, 0o644);
        loosen(&secret, 0o644);

        write_private(&config, "new").expect("written");
        assert_eq!((mode(&dir), mode(&config)), (0o700, 0o600), "frpc");
        assert_eq!(fs::read_to_string(&config).expect("readable"), "new");

        loosen(&dir, 0o755);
        prepare_playit_files(&dir, &secret).expect("prepared");
        assert_eq!((mode(&dir), mode(&secret)), (0o700, 0o600), "playit");
    }

    #[test]
    fn the_linux_commands_open_tcp_http_and_udp_game() {
        let [firewalld, ufw] = linux_firewall_commands(Ports { http: 18080, game: 22202 });
        assert!(
            firewalld.contains("--add-port=18080/tcp --add-port=22202/udp"),
            "{firewalld}"
        );
        assert_eq!(ufw, "sudo ufw allow 18080/tcp && sudo ufw allow 22202/udp");
    }
}
