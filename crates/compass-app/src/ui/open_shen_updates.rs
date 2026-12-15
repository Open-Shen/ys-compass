//! Keeps the Open Shen files Compass holds current, checked on opening and on refocus.

use std::path::PathBuf;
use std::time::Instant;

use compass_core::game::Version;
use compass_core::openshen::gm::{self, Panel};
use compass_core::openshen::local::ServerFile;
use compass_core::openshen::update::{self, Check, Match, Part, Throttle, Verdict, Why};
use compass_core::openshen::{Edition, ServerMode, swap};
use compass_core::settings::{Install, Lenient};
use gpui_kit::{App, Context, Entity, EventEmitter, Task};
use tracing::{debug, info, warn};

use super::server::{Fetch, ServerPage};
use crate::games::{self, Games};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;

/// What a host with no game keeps: there's no client to patch.
const SERVER_PARTS: [Part; 2] = [Part::Server, Part::Resources];

/// No release of `part` names the game's version, so its latest stands in.
pub(crate) struct NoFit {
    pub(crate) part: Part,
    pub(crate) game: Version,
}

pub(crate) struct OpenShenUpdates {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    server: Entity<ServerPage>,
    throttle: Throttle,
    check: Option<Task<()>>,
    clients: Vec<RuntimeTask<()>>,
    /// Each part and game told about once a session, both client editions as one.
    reported: Vec<(Part, Version)>,
    /// Kept files that match no release, logged once a session.
    foreign: Vec<Part>,
    /// Was a server outside Compass holding back an update logged this session?
    told_port_taken: bool,
}

impl EventEmitter<NoFit> for OpenShenUpdates {}

impl OpenShenUpdates {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        server: Entity<ServerPage>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let mut updates = Self {
            store,
            games,
            server,
            throttle: Throttle::default(),
            check: None,
            clients: Vec::new(),
            reported: Vec::new(),
            foreign: Vec::new(),
            told_port_taken: false,
        };
        updates.check(Why::Opened, cx);

        updates
    }

    /// Checks every kept file, unless checks are off, only Official is in use or it's too soon.
    pub(crate) fn check(&mut self, why: Why, cx: &mut Context<'_, Self>) {
        let settings = self.store.read(cx).settings();
        if !settings.launcher.check_for_updates {
            return;
        }
        let Some((parts, folders)) = to_check(&settings.installs) else {
            return;
        };
        if self.check.is_some() || !self.throttle.take(Instant::now(), why) {
            return;
        }
        debug!("checking the kept Open Shen files, {why:?}");

        let data_dir = self.store.read(cx).data_dir().to_owned();
        let run = runtime::spawn(cx, check_all(data_dir, folders, parts));

        self.check = Some(cx.spawn(async move |this, cx| {
            let checked = run.await;
            this.update(cx, |this, cx| {
                this.check = None;
                if let Ok((game, checks)) = checked {
                    this.apply(game, checks, cx);
                }
            })
            .ok();
        }));
    }

    fn apply(
        &mut self,
        game: Option<Version>,
        checks: Vec<(Part, Check)>,
        cx: &mut Context<'_, Self>,
    ) {
        let mut server_files = Vec::new();
        let mut editions = Vec::new();
        for (part, check) in checks {
            if check.matched == Match::Latest && check.verdict != Verdict::Foreign {
                self.report(part, game, cx);
            }

            match (check.verdict, part) {
                (Verdict::Current, _) => {}
                (Verdict::Foreign, _) => self.leave_foreign(part),
                (Verdict::Due(version), Part::Server) => {
                    info!("{part:?} {version} is out");
                    server_files.push(ServerFile::Binary);
                }
                (Verdict::Due(version), Part::Resources) => {
                    info!("{part:?} {version} is out");
                    server_files.push(ServerFile::Resources);
                }
                (Verdict::Due(version), Part::Client(edition)) => {
                    info!("{part:?} {version} is out");
                    editions.push(edition);
                }
            }
        }

        if !server_files.is_empty() {
            self.update_server(server_files, game, cx);
        }
        if !editions.is_empty() {
            self.update_clients(editions, game, cx);
        }

        self.update_gm(cx);
    }

    /// Is a game starting, running or settling, or a job or removal under way?
    fn games_busy(&self, cx: &App) -> bool {
        let games = self.games.read(cx);
        games.has_games() || games.has_jobs() || games.has_removals()
    }

    /// Runs the Server page's own download, its progress and registry rehash included.
    ///
    /// Its claim also refuses a lingering Offline server, and Start or a launch cancels it.
    fn update_server(&mut self, files: Vec<ServerFile>, game: Option<Version>, cx: &mut App) {
        let server = self.server.read(cx);
        if server.busy() || server.has_downloads() || self.games_busy(cx) {
            info!("the server or a game is in use, so the server update waits for the next check");
            return;
        }

        // The installer may run its own server from these files, outside Compass.
        if let Some((listener, address)) = server.port_taken(cx) {
            if !self.told_port_taken {
                info!(
                    "{listener:?} port {} is in use, so the server update waits until it's free",
                    address.port()
                );
                self.told_port_taken = true;
            }
            return;
        }

        self.server.update(cx, |page, cx| {
            page.download_files(files, Fetch::Update(game), cx);
        });
    }

    /// One after another: both editions share the lock a launch takes.
    fn update_clients(&mut self, editions: Vec<Edition>, game: Option<Version>, cx: &mut App) {
        if self.games_busy(cx) {
            info!("a game or job is running, so the client patch update waits for the next check");
            return;
        }

        self.clients.retain(|task| !task.is_finished());

        let data_dir = self.store.read(cx).data_dir().to_owned();
        self.clients.push(runtime::spawn(cx, async move {
            for edition in editions {
                if let Err(error) = swap::update_client(&data_dir, edition, game).await {
                    warn!(
                        "couldn't update the {} client patch: {error}",
                        edition.as_str()
                    );
                }
            }
        }));
    }

    /// Refreshes a kept GM panel some install has on, or a legacy one, whose switch 7.3 hides.
    fn update_gm(&self, cx: &mut App) {
        let store = self.store.read(cx);
        let wanted = store
            .settings()
            .installs
            .iter()
            .any(|install| install.gm_overlay)
            || self.games.read(cx).gm_panel() == Panel::Legacy;
        let kept = gm::gm_file(store.data_dir()).is_file();
        if !wanted || !kept || self.games_busy(cx) || self.games.read(cx).has_downloads() {
            return;
        }

        self.games.update(cx, Games::fetch_gm);
    }

    fn report(&mut self, part: Part, game: Option<Version>, cx: &mut Context<'_, Self>) {
        let Some(game) = game else {
            if !self.store.read(cx).settings().installs.is_empty() {
                warn!("the game version is unreadable, so {part:?} takes its latest");
            }
            return;
        };

        warn!("no {part:?} release names game {game}, so its latest stands in");
        let key = match part {
            Part::Client(_) => Part::Client(Edition::Patch),
            other => other,
        };
        if self.reported.contains(&(key, game)) {
            return;
        }

        self.reported.push((key, game));
        cx.emit(NoFit { part, game });
    }

    fn leave_foreign(&mut self, part: Part) {
        if !self.foreign.contains(&part) {
            info!("the kept {part:?} is no release we know, so updates leave it alone");
            self.foreign.push(part);
        }
    }
}

/// The parts to check and the folders to read the game version from, none to skip the check.
fn to_check(installs: &[Install]) -> Option<(&'static [Part], Vec<PathBuf>)> {
    if installs.is_empty() {
        return Some((&SERVER_PARTS, Vec::new()));
    }

    // Not the shown install: it may be Official.
    let folders: Vec<PathBuf> = installs
        .iter()
        .filter(|install| {
            matches!(install.server_mode, Lenient::Known(mode) if mode != ServerMode::Official)
        })
        .map(|install| install.folder.clone())
        .collect();

    (!folders.is_empty()).then_some((&Part::ALL, folders))
}

/// Reads the game version of each install in `folders`, then checks each of `parts` kept.
///
/// Installs on different game versions leave the shared client patch to each launch.
async fn check_all(
    data_dir: PathBuf,
    folders: Vec<PathBuf>,
    parts: &'static [Part],
) -> (Option<Version>, Vec<(Part, Check)>) {
    let read = tokio::task::spawn_blocking(move || {
        let mut versions: Vec<Version> = folders
            .iter()
            .filter_map(|folder| games::game_version(folder))
            .collect();
        versions.sort();
        versions.dedup();

        versions
    });
    let versions = read.await.unwrap_or_default();
    let game = versions.last().copied();
    let mixed = versions.len() > 1;

    let mut checks = Vec::new();
    for &part in parts {
        if mixed && matches!(part, Part::Client(_)) {
            let games: Vec<String> = versions.iter().map(ToString::to_string).collect();
            info!(
                "the installs run games {}, so {part:?} waits for a launch",
                games.join(", ")
            );
            continue;
        }

        match update::check(part, data_dir.clone(), game).await {
            Ok(Some(check)) => checks.push((part, check)),
            Ok(None) => {}
            Err(error) => warn!("couldn't check {part:?} for an update: {error}"),
        }
    }

    (game, checks)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(folder: &str, server_mode: ServerMode) -> Install {
        Install {
            folder: PathBuf::from(folder),
            server_mode: Lenient::Known(server_mode),
            ..Install::default()
        }
    }

    #[test]
    fn with_no_installs_only_the_server_files_are_checked_with_no_game() {
        let (parts, folders) = to_check(&[]).expect("a server-only host still updates");

        assert_eq!(parts, [Part::Server, Part::Resources]);
        assert!(folders.is_empty(), "no game to read");
    }

    #[test]
    fn installs_all_on_official_skip_the_check() {
        let official = [install("/games/global", ServerMode::Official)];

        assert!(to_check(&official).is_none());
    }

    #[test]
    fn open_shen_installs_check_every_part_against_their_own_folders() {
        let installs = [
            install("/games/global", ServerMode::Official),
            install("/games/global-2", ServerMode::Hosted),
            install("/games/cn", ServerMode::Offline),
        ];
        let (parts, folders) = to_check(&installs).expect("Open Shen in use");

        assert_eq!(parts, Part::ALL);
        assert_eq!(
            folders,
            [PathBuf::from("/games/global-2"), PathBuf::from("/games/cn")]
        );
    }
}
