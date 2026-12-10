//! Errors as sentences that say what to do next, with the details left to the log.

use compass_core::compat::CompatError;
use compass_core::game::GameError;
use compass_core::hyp::HypError;
use compass_core::jobs::JobError;

use super::play::gigabytes;
use crate::games::{JobFailure, LaunchError, RemoveError};
use crate::i18n::{t, tf};

pub(crate) fn job_failure_text(failure: &JobFailure) -> String {
    match failure {
        JobFailure::Error(error) => job_error_text(error),
        JobFailure::Stopped => t("job.error_stopped"),
    }
}

pub(crate) fn launch_error_text(error: &LaunchError) -> String {
    match error {
        LaunchError::NeverStarted => t("launch.never_started"),
        LaunchError::NoRunner => t("launch.no_runner"),
        LaunchError::RunnerGone => t("launch.runner_gone"),
        LaunchError::Runtime(_) => t("launch.runtime_failed"),
        LaunchError::FirstRun(_) | LaunchError::Io(_) => t("launch.prefix_failed"),
        LaunchError::Spawn(_) => t("launch.spawn_failed"),
        LaunchError::Compat(CompatError::ColonInPath(path)) => {
            tf("launch.colon_in_path", &[("path", &path.display())])
        }
        LaunchError::Game(error) => game_error_text(error),
        LaunchError::Job(error) => job_error_text(error),
        LaunchError::Compat(_) | LaunchError::Task(_) => t("job.error_other"),
    }
}

pub(crate) fn remove_error_text(error: &RemoveError) -> String {
    match error {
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
        GameError::Link(path) => tf("job.error_link", &[("path", &path.display())]),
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
        #[cfg(not(windows))]
        GameError::LaunchNotBuiltHere => t("launch.not_built"),
        #[cfg(windows)]
        GameError::LaunchEnvUnsupported => t("launch.env_unsupported"),
        #[cfg(windows)]
        GameError::LaunchFailed(code) => tf("launch.windows_refused", &[("code", code)]),
    }
}
