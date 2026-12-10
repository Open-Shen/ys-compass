//! Errors as sentences that say what to do next.

use compass_core::game::GameError;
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
        LaunchError::FirstRun(_) => t("launch.prefix_failed"),
        LaunchError::Spawn(_) => t("launch.spawn_failed"),
        LaunchError::Game(error) => game_error_text(error),
        LaunchError::Job(error) => job_error_text(error),
        other => tf("job.error_other", &[("error", other)]),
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
        JobError::Cancelled => t("job.cancelled"),
        JobError::Game(error) => game_error_text(error),
        other => tf("job.error_other", &[("error", other)]),
    }
}

/// A refused or failed folder operation.
pub(crate) fn game_error_text(error: &GameError) -> String {
    match error {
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
        other => tf("job.error_other", &[("error", other)]),
    }
}
