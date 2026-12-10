//! The Game Repair page: a full check that verifies every file and repairs the broken ones.

use compass_core::jobs::{JobError, JobProgress};
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, Role, SharedString, Subscription, Window, div, text,
};

use super::components::{PillButton, ProgressBar, glass_card};
use super::errors::job_failure_text;
use super::play::{Figures, gigabytes, megabytes_per_second, phase_text, remaining_text};
use super::tokens;
use crate::games::{Games, GamesEvent, JobFailure, JobKind, Outcome};
use crate::i18n::{self, t, tf, tp};
use crate::store::SettingsStore;

pub(crate) struct RepairPage {
    id: InstallId,
    name: String,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    /// How the last repair this page saw ended.
    outcome: Option<Outcome>,
    _subscriptions: Vec<Subscription>,
}

impl RepairPage {
    pub(crate) fn new(
        install: &Install,
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&games, |_, _, cx| cx.notify()),
            cx.subscribe(&games, |this, _, event: &GamesEvent, cx| {
                if let GamesEvent::JobEnded { name, kind: JobKind::Repair, outcome } = event
                    && *name == this.name
                {
                    this.outcome = Some(outcome.clone());
                    cx.notify();
                }
            }),
        ];

        Self {
            id: install.id.clone(),
            name: install.name.clone(),
            store,
            games,
            outcome: None,
            _subscriptions: subscriptions,
        }
    }

    fn full_check(&mut self, cx: &mut Context<'_, Self>) {
        let install = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|install| install.id == self.id)
            .cloned();
        let Some(install) = install else {
            return;
        };

        self.outcome = None;
        self.games.update(cx, |games, cx| {
            games.start_job(&install, JobKind::Repair, cx);
        });
    }

    fn status(&self, progress: Option<&JobProgress>, busy: Option<String>) -> String {
        if let Some(progress) = progress {
            return phase_text(progress.phase);
        }
        if let Some(busy) = busy {
            return busy;
        }

        match &self.outcome {
            Some(Outcome::Done) => t("repair.done"),
            Some(Outcome::Failed(failure)) => match failed_files(failure).len() {
                0 => job_failure_text(failure),
                count => tp("repair.files_failed", count, &[]),
            },
            Some(Outcome::Cancelled) | None => t("repair.idle"),
        }
    }

    fn results(&self, cx: &App) -> Option<AnyElement> {
        let Some(Outcome::Failed(failure)) = &self.outcome else {
            return None;
        };
        let files = failed_files(failure);
        if files.is_empty() {
            return None;
        }

        let palette = tokens::palette(cx);
        let row = |id: SharedString, file: String, issue: String| {
            h_flex()
                .id(id)
                .h(tokens::REPAIR_ROW)
                .flex_shrink_0()
                .px(tokens::CARD_PAD)
                .gap(tokens::CARD_PAD)
                .child(div().w_1_3().min_w_0().truncate().child(file))
                .child(div().flex_1().min_w_0().truncate().child(issue))
        };
        let header = row(
            "repair-header".into(),
            t("repair.column_file"),
            t("repair.column_issue"),
        )
        .font_weight(FontWeight::SEMIBOLD)
        .bg(palette.card)
        .rounded_t(tokens::RADIUS_OVERLAY);
        let rows = files.into_iter().map(|(chunk, file, issue)| {
            let label = format!("{file}: {issue}");
            row(format!("repair-row-{chunk}").into(), file, issue)
                .role(Role::ListItem)
                .aria_label(label)
        });

        let table = glass_card(cx)
            .rounded(tokens::RADIUS_OVERLAY)
            .size_full()
            .flex()
            .flex_col()
            .text_size(tokens::TEXT_BODY)
            .child(header)
            .child(
                v_flex()
                    .id("repair-results")
                    .role(Role::List)
                    .aria_label(t("repair.results"))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            );

        Some(table.into_any_element())
    }
}

/// The chunk, file and error of every chunk a repair couldn't fetch.
fn failed_files(failure: &JobFailure) -> Vec<(String, String, String)> {
    let JobFailure::Error(error) = failure else {
        return Vec::new();
    };
    let JobError::ChunksFailed { failed, .. } = error.as_ref() else {
        return Vec::new();
    };

    failed
        .iter()
        .map(|chunk| {
            let (name, file, issue) = (&chunk.chunk_name, &chunk.file_name, &chunk.error);
            (name.clone(), file.clone(), issue.clone())
        })
        .collect()
}

/// The whole job's percent, each manifest counted as an equal share of it.
fn total_percent(progress: &JobProgress) -> f32 {
    if progress.manifests == 0 {
        return 0.;
    }

    let count = |value: usize| f32::from(u16::try_from(value).unwrap_or(u16::MAX));
    let finished = count(progress.manifest.saturating_sub(1));
    let share = Figures::of(progress).percent() / 100.;

    ((finished + share) / count(progress.manifests) * 100.).min(100.)
}

/// One of the two progress columns: its title, a status and percent line, then the bar.
fn progress_column(
    id: &'static str,
    title: String,
    status: String,
    percent: f32,
    cx: &App,
) -> impl IntoElement {
    let palette = tokens::palette(cx);
    let shown = i18n::percent(percent);

    v_flex()
        .id(id)
        .role(Role::Group)
        .aria_label(title.clone())
        .gap(tokens::BUTTON_GAP)
        .child(
            div()
                .text_size(tokens::TEXT_DIALOG_TITLE)
                .font_weight(FontWeight::MEDIUM)
                .child(title.clone()),
        )
        .child(
            h_flex()
                .justify_between()
                .gap(tokens::BUTTON_GAP)
                .text_size(tokens::TEXT_BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text)
                .child(div().min_w_0().truncate().child(text!(status)))
                .child(text!(shown)),
        )
        .child(ProgressBar::new(
            SharedString::from(format!("{id}-bar")),
            title,
            percent / 100.,
        ))
}

/// The centred ring, title and line a page shows instead of its controls.
pub(super) fn page_overlay(
    id: &'static str,
    title: String,
    message: String,
    cx: &App,
) -> AnyElement {
    let palette = tokens::palette(cx);

    v_flex()
        .id(id)
        .role(Role::Status)
        .aria_label(format!("{title} {message}"))
        .size_full()
        .items_center()
        .justify_center()
        // A full ring, not a spinner: nothing here is loading.
        .child(
            div()
                .m(tokens::OVERLAY_RING_MARGIN)
                .size(tokens::OVERLAY_RING)
                .rounded(tokens::pill(tokens::OVERLAY_RING))
                .border(tokens::OVERLAY_RING_STROKE)
                .border_color(tokens::accent(cx)),
        )
        .child(
            div()
                .text_size(tokens::TEXT_SUBTITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .mt(tokens::BUTTON_GAP)
                .text_size(tokens::TEXT_BODY)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(palette.text)
                .child(message),
        )
        .into_any_element()
}

/// What Game Repair and Game Settings show when the region on show has no install.
pub(super) fn not_installed(cx: &App) -> AnyElement {
    page_overlay(
        "not-installed",
        t("overlay.not_installed_title"),
        t("overlay.not_installed_message"),
        cx,
    )
}

pub(super) fn game_running(cx: &App) -> AnyElement {
    page_overlay(
        "game-running",
        t("overlay.running_title"),
        t("overlay.running_message"),
        cx,
    )
}

impl Render for RepairPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let games = self.games.read(cx);
        if games.is_playing(&self.id) {
            return game_running(cx);
        }

        let progress = games
            .job(&self.id)
            .filter(|job| job.kind == JobKind::Repair)
            .map(|job| job.progress);
        let busy = games.busy_reason(&self.id);
        let status = self.status(progress.as_ref(), busy.clone());
        let none = t("repair.none");

        let step = progress_column(
            "repair-step",
            t("repair.step_progress"),
            progress.map_or_else(
                || none.clone(),
                |progress| {
                    let speed = megabytes_per_second(Figures::of(&progress).bytes_per_second);
                    tf("repair.speed", &[("speed", &speed)])
                },
            ),
            progress.map_or(0., |progress| Figures::of(&progress).percent()),
            cx,
        );
        let total = progress_column(
            "repair-total",
            t("repair.total_progress"),
            progress.map_or(none, |progress| total_text(&progress)),
            progress.as_ref().map_or(0., total_percent),
            cx,
        );

        let check = PillButton::accent("repair-full-check", t("repair.full_check")).compact();
        let check = if busy.is_some() {
            check.disabled()
        } else {
            check.on_click(cx.listener(|this, _, _, cx| this.full_check(cx)))
        };
        let cancel = PillButton::standard("repair-cancel", t("repair.cancel"));
        let cancel = if progress.is_some() {
            cancel.on_click(cx.listener(|this, _, _, cx| this.games.read(cx).cancel(&this.id)))
        } else {
            cancel.disabled()
        };

        let title = t("nav.game_repair");

        v_flex()
            .id("game-repair")
            .size_full()
            .pt(tokens::PAGE_MARGIN_TOP)
            .px(tokens::PAGE_MARGIN_X)
            .pb(tokens::PAGE_MARGIN_X)
            .child(
                div()
                    .id("game-repair-title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .h(tokens::REPAIR_TITLE_ROW)
                    .flex_shrink_0()
                    .text_size(tokens::TEXT_TITLE_LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .pb(tokens::CARD_PAD)
                    .children(self.results(cx)),
            )
            .child(
                v_flex()
                    .h(tokens::REPAIR_BAND)
                    .flex_shrink_0()
                    .justify_end()
                    .gap(tokens::CARD_PAD)
                    .child(
                        div()
                            .id("repair-status")
                            .role(Role::Status)
                            .text_size(tokens::TEXT_BODY_LARGE)
                            .truncate()
                            .child(text!(status)),
                    )
                    .child(
                        h_flex()
                            .items_end()
                            .gap(tokens::PAGE_MARGIN_X)
                            .child(div().w(tokens::REPAIR_STEP_COLUMN).child(step))
                            .child(div().flex_1().min_w_0().child(total))
                            .child(h_flex().gap(tokens::BUTTON_GAP).child(check).child(cancel)),
                    ),
            )
            .into_any_element()
    }
}

/// `Part 1 of 2 | 1.2/4.5 GB | 3 min left`, the ETA dropped while it's unknown.
fn total_text(progress: &JobProgress) -> String {
    let figures = Figures::of(progress);
    let line = tf(
        "repair.total_line",
        &[
            ("part", &progress.manifest.max(1)),
            ("parts", &progress.manifests.max(1)),
            ("done", &gigabytes(figures.current)),
            ("total", &gigabytes(figures.total)),
        ],
    );

    match figures.remaining() {
        Some(remaining) => format!("{line} | {}", remaining_text(remaining)),
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use compass_core::jobs::JobPhase;

    use super::*;

    fn downloading(manifest: usize, manifests: usize, current: u64) -> JobProgress {
        JobProgress {
            phase: JobPhase::Downloading,
            download_current: current,
            download_total: 100,
            manifest,
            manifests,
            ..JobProgress::default()
        }
    }

    #[test]
    fn each_manifest_is_an_equal_share_of_the_total() {
        assert!(
            (total_percent(&downloading(2, 2, 50)) - 75.).abs() < 0.01,
            "second half"
        );
        assert!(
            (total_percent(&downloading(1, 4, 100)) - 25.).abs() < 0.01,
            "first done"
        );
        assert!(
            (total_percent(&downloading(1, 1, 100)) - 100.).abs() < 0.01,
            "all done"
        );
    }

    #[test]
    fn a_job_with_no_manifests_yet_is_at_zero() {
        assert!(total_percent(&downloading(0, 0, 50)).abs() < 0.01);
    }
}
