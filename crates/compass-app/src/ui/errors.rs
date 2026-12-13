//! Errors as sentences that say what to do next, with the details left to the log.

use compass_core::compat::CompatError;
use compass_core::game::{GameError, LaunchFilesError, LaunchRefusal};
use compass_core::hyp::HypError;
use compass_core::jobs::JobError;
use compass_core::mods::ModsError;
use compass_core::openshen::config::{ConfigError, SettingsError};
use compass_core::openshen::local::KeysError;
use compass_core::openshen::offline::OfflineError;
use compass_core::openshen::{AddressError, ServerAddress, hosted};

use super::play::gigabytes;
use super::server::{describe_download_failure, listener_name};
#[cfg(windows)]
use crate::broker::BrokerError;
use crate::games::{JobFailure, LaunchError, Leftover, RemoveError};
use crate::i18n::{t, tf};

pub(crate) fn job_failure_text(failure: &JobFailure) -> String {
    match failure {
        JobFailure::Error(error) => job_error_text(error),
        JobFailure::Stopped => t("job.error_stopped"),
    }
}

pub(crate) fn launch_error_text(error: &LaunchError) -> String {
    match error {
        LaunchError::Cancelled => t("job.cancelled"),
        LaunchError::ServerNotReady => t("launch.server_not_ready"),
        LaunchError::ServerInUse(other) => tf("launch.server_in_use", &[("name", other)]),
        LaunchError::ServerInUseAlone => t("launch.server_in_use_alone"),
        LaunchError::HostedUnreachable(address) => hosted_unreachable_text(address),
        LaunchError::NeverStarted => t("launch.never_started"),
        LaunchError::NoRunner => t("launch.no_runner"),
        LaunchError::RunnerGone => t("launch.runner_gone"),
        LaunchError::Runtime(_) => t("launch.runtime_failed"),
        LaunchError::FirstRun(_) | LaunchError::Io(_) => t("launch.prefix_failed"),
        LaunchError::Spawn(_) => t("launch.spawn_failed"),
        LaunchError::CompanionMissing(exe) => {
            tf("launch.companion_missing", &[("path", &exe.display())])
        }
        LaunchError::Companion { name, .. } => tf("launch.companion_failed", &[("name", name)]),
        LaunchError::Compat(CompatError::ColonInPath(path)) => {
            tf("launch.colon_in_path", &[("path", &path.display())])
        }
        LaunchError::Game(error) => game_error_text(error),
        LaunchError::Job(error) => job_error_text(error),
        LaunchError::Compat(_) | LaunchError::Task(_) => t("job.error_other"),
        LaunchError::Refused(refusal) => refusal_text(refusal),
        LaunchError::Offline(error) => offline_error_text(error),
        LaunchError::Mods(_) => t("launch.files_failed"),
        LaunchError::Client(error) => match error.server_reason() {
            Some(reason) => tf("launch.client_refused", &[("reason", &reason)]),
            None => t("launch.client_failed"),
        },
        LaunchError::Files(error) => files_error_text(error),
        LaunchError::Restore(LaunchFilesError::Game(GameError::GameRunning)) => {
            t("job.error_game_running")
        }
        LaunchError::Restore(
            LaunchFilesError::MovedAside(_) | LaunchFilesError::NeedsOfficial { .. },
        ) => t("launch.moved_aside"),
        LaunchError::Restore(LaunchFilesError::OfficialMismatch(_))
        | LaunchError::OfficialDownload(_) => t("launch.restore_download_failed"),
        LaunchError::Restore(_) => t("launch.restore_failed"),
        #[cfg(windows)]
        LaunchError::Broker(error) => broker_error_text(error),
    }
}

#[cfg(windows)]
fn broker_error_text(error: &BrokerError) -> String {
    match error {
        BrokerError::Declined => t("launch.admin_declined"),
        BrokerError::Offline(error) => offline_error_text(error),
        _ => t("launch.admin_failed"),
    }
}

/// Why what a launch left in a folder couldn't be put back before a removal or a move.
pub(crate) fn restore_error_text(error: &LaunchError) -> String {
    match error {
        LaunchError::Files(LaunchFilesError::Game(GameError::GameRunning)) => {
            t("job.error_game_running")
        }
        LaunchError::Files(LaunchFilesError::StaleBackup) => t("launch.stale_backup"),
        LaunchError::Job(JobError::Game(GameError::Io(_) | GameError::NotAGameFolder(_))) => {
            t("launch.folder_unreachable")
        }
        _ => t("launch.restore_failed"),
    }
}

/// Names the three origins a bare host was tried at, or says a typed one is offline.
pub(crate) fn hosted_unreachable_text(address: &ServerAddress) -> String {
    let tried: Vec<String> = hosted::candidates(address)
        .iter()
        .map(ToString::to_string)
        .collect();
    let [first, second, third] = tried.as_slice() else {
        return t("game_settings.hosted_offline");
    };

    tf(
        "game_settings.hosted_unreachable",
        &[("first", first), ("second", second), ("third", third)],
    )
}

pub(crate) fn leftover_text(leftover: Leftover) -> String {
    match leftover {
        Leftover::Patch | Leftover::Foreign { .. } => t("launch.leftover_patch"),
        Leftover::StaleBackup => t("launch.stale_backup"),
    }
}

fn refusal_text(refusal: &LaunchRefusal) -> String {
    match refusal {
        LaunchRefusal::UnknownMode => t("launch.mode_unknown"),
        LaunchRefusal::Hosted(AddressError::Empty) => t("launch.hosted_missing"),
        LaunchRefusal::Hosted(AddressError::BareHttpsPort(url)) => {
            tf("launch.hosted_https_port", &[("url", url)])
        }
        LaunchRefusal::Hosted(_) => t("launch.hosted_invalid"),
        LaunchRefusal::BanRisk => t("launch.ban_risk"),
        LaunchRefusal::Mods(ModsError::ProxyConflict { name, holder, other }) => tf(
            "launch.mods_conflict",
            &[("name", name), ("holder", holder), ("other", other)],
        ),
        LaunchRefusal::Mods(ModsError::WrappingConflict { holder, other }) => tf(
            "launch.wrapping_conflict",
            &[("holder", holder), ("other", other)],
        ),
        LaunchRefusal::Mods(_) => t("launch.files_failed"),
    }
}

fn offline_error_text(error: &OfflineError) -> String {
    match error {
        OfflineError::UserDir(_) => t("launch.offline_user_dir"),
        OfflineError::LocalServerRunning => t("launch.offline_server_running"),
        OfflineError::OfflineRunning => t("launch.offline_game_running"),
        OfflineError::ServerDownloading => t("launch.offline_downloading"),
        OfflineError::Download(error) => describe_download_failure(error),
        OfflineError::PortBusy(listener, port) => tf(
            "server.port_busy",
            &[("port", port), ("listener", &listener_name(*listener))],
        ),
        OfflineError::OtherServer(path) => {
            tf("launch.offline_other_server", &[("path", &path.display())])
        }
        #[cfg(not(windows))]
        OfflineError::WineserverRunning(_) => t("game_settings.wineserver_running"),
        OfflineError::Config(ConfigError::Settings(SettingsError::Region(region))) => {
            tf("server.error_region", &[("region", region)])
        }
        OfflineError::Config(ConfigError::Settings(SettingsError::AdvertiseHost(host))) => {
            tf("server.error_advertise_host", &[("host", host)])
        }
        OfflineError::Config(ConfigError::Settings(SettingsError::AdvertisePort)) => {
            t("server.error_advertise_port")
        }
        OfflineError::Config(ConfigError::Io(_)) => t("server.error_files"),
        OfflineError::Registry(_) => t("launch.offline_failed"),
        OfflineError::Keys(error) => keys_error_text(error),
    }
}

pub(crate) fn keys_error_text(error: &KeysError) -> String {
    match error {
        KeysError::UserDir(_) => t("launch.offline_user_dir"),
        KeysError::Place { dir, .. } => tf("server.error_keys", &[("folder", &dir.display())]),
        KeysError::Rejected(files) => {
            let files: Vec<String> = files
                .iter()
                .map(|file| file.display().to_string())
                .collect();
            tf(
                "server.error_keys_rejected",
                &[("files", &files.join(", "))],
            )
        }
    }
}

fn files_error_text(error: &LaunchFilesError) -> String {
    match error {
        LaunchFilesError::Game(error) => game_error_text(error),
        LaunchFilesError::NotSaved => t("launch.not_saved"),
        LaunchFilesError::LeftoverPatch => leftover_text(Leftover::Patch),
        LaunchFilesError::StaleBackup => leftover_text(Leftover::StaleBackup),
        LaunchFilesError::ForeignPatch { original } => {
            leftover_text(Leftover::Foreign { original: *original })
        }
        LaunchFilesError::MovedAside(_) | LaunchFilesError::NeedsOfficial { .. } => {
            t("launch.moved_aside")
        }
        LaunchFilesError::OfficialMismatch(_) => t("launch.restore_download_failed"),
        LaunchFilesError::PatchThroughLink(path) => {
            tf("launch.patch_linked", &[("path", &path.display())])
        }
        LaunchFilesError::Patch(_) => t("launch.patch_failed"),
        LaunchFilesError::Mods(_) | LaunchFilesError::PatchConfig(_) | LaunchFilesError::Io(_) => {
            t("launch.files_failed")
        }
    }
}

pub(crate) fn remove_error_text(error: &RemoveError) -> String {
    match error {
        RemoveError::Restore(error) => restore_error_text(error),
        RemoveError::Folder(error) => job_error_text(error),
        RemoveError::Interrupted => t("remove.interrupted"),
        RemoveError::Prefix => t("remove.prefix_failed"),
    }
}

pub(crate) fn job_error_text(error: &JobError) -> String {
    match error {
        JobError::Busy => t("job.error_busy"),
        JobError::GameRunning => t("job.error_game_running"),
        JobError::NoPreload => t("job.error_no_preload"),
        JobError::UpdateFirst { live } => tf("job.error_update_first", &[("version", live)]),
        JobError::NotPreloaded { version } => {
            tf("job.error_not_preloaded", &[("version", version)])
        }
        JobError::NotPatchable { target, .. } => {
            tf("job.error_not_patchable", &[("version", target)])
        }
        JobError::Cancelled => t("job.cancelled"),
        JobError::ChunksFailed { .. } => t("job.error_chunks"),
        JobError::Game(error) => game_error_text(error),
        JobError::Hyp(error) => hyp_error_text(error),
        JobError::Fischl(_) => t("job.error_download"),
        JobError::Task(_) => t("job.error_other"),
    }
}

fn hyp_error_text(error: &HypError) -> String {
    match error {
        HypError::Http(_) => t("job.error_network"),
        HypError::Decode(_) | HypError::Api { .. } | HypError::GameMissing(_) => {
            t("job.error_server")
        }
    }
}

/// A refused or failed folder operation.
pub(crate) fn game_error_text(error: &GameError) -> String {
    match error {
        GameError::Io(_) => t("job.error_files"),
        GameError::NotWritable(folder) => {
            tf("job.error_not_writable", &[("folder", &folder.display())])
        }
        GameError::NoSpace { needed, available } => tf(
            "job.error_no_space",
            &[
                ("needed", &gigabytes(*needed)),
                ("available", &gigabytes(*available)),
            ],
        ),
        GameError::LinkUnreachable(path) => {
            tf("job.error_link_unreachable", &[("path", &path.display())])
        }
        GameError::LinkOverlaps(path) => {
            tf("job.error_link_overlaps", &[("path", &path.display())])
        }
        GameError::Link(path) => tf("job.error_link", &[("path", &path.display())]),
        GameError::LinkIntoGame(path) => {
            tf("job.error_link_into_game", &[("path", &path.display())])
        }
        GameError::Shared(path) => tf("job.error_shared", &[("path", &path.display())]),
        GameError::HardLinked(path) => tf("job.error_hard_link", &[("path", &path.display())]),
        GameError::LinksChanged => t("job.error_links_changed"),
        GameError::LinkedFolder(path) => {
            tf("job.error_linked_folder", &[("path", &path.display())])
        }
        GameError::NotEmpty(folder) => tf("job.error_not_empty", &[("folder", &folder.display())]),
        GameError::NotAGameFolder(folder) => {
            tf("job.error_not_a_game", &[("folder", &folder.display())])
        }
        GameError::RefusedFolder(folder) => {
            tf("job.error_refused_folder", &[("folder", &folder.display())])
        }
        GameError::ManifestMissing(_) => t("job.error_server"),
        GameError::GameRunning => t("job.error_game_running"),
        GameError::NoSettings => t("game_settings.no_settings"),
        GameError::SettingsUnreadable(_) => t("game_settings.unreadable"),
        #[cfg(not(windows))]
        GameError::WineserverRunning => t("game_settings.wineserver_running"),
    }
}
