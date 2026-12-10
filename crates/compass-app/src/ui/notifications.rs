//! This session's finished and failed jobs and failed launches, for the title bar's popover.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::i18n::{t, tf};

const SECS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;

#[derive(Debug)]
pub(crate) struct Entry {
    /// Unique within the session, so the popover's rows keep their ids.
    pub(crate) id: u64,
    pub(crate) at: Instant,
    pub(crate) name: String,
    pub(crate) text: String,
}

#[derive(Debug, Default)]
pub(crate) struct Inbox {
    entries: VecDeque<Entry>,
    next_id: u64,
}

impl Inbox {
    pub(crate) fn push(&mut self, at: Instant, name: String, text: String) {
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push_front(Entry { id, at, name, text });
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// Newest first.
    pub(crate) fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `Just now`, `12 min ago` or `3 h ago`.
pub(crate) fn age_text(age: Duration) -> String {
    let minutes = age.as_secs() / SECS_PER_MINUTE;
    match (minutes / MINUTES_PER_HOUR, minutes) {
        (0, 0) => t("notifications.just_now"),
        (0, minutes) => tf("notifications.minutes_ago", &[("minutes", &minutes)]),
        (hours, _) => tf("notifications.hours_ago", &[("hours", &hours)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(inbox: &Inbox) -> Vec<&str> {
        inbox.entries().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn the_newest_entry_comes_first_and_clear_all_empties_the_list() {
        let mut inbox = Inbox::default();
        let now = Instant::now();
        inbox.push(now, "first".to_owned(), String::new());
        inbox.push(now, "second".to_owned(), String::new());

        assert_eq!(names(&inbox), ["second", "first"], "newest first");

        let ids: Vec<u64> = inbox.entries().map(|entry| entry.id).collect();
        assert_ne!(ids[0], ids[1], "distinct ids");

        inbox.clear();
        assert!(inbox.is_empty(), "cleared");

        inbox.push(now, "third".to_owned(), String::new());
        let reused = inbox.entries().any(|entry| ids.contains(&entry.id));
        assert!(!reused, "ids aren't reused after a clear");
    }

    #[test]
    fn an_entry_reads_its_age_in_minutes_then_hours() {
        assert_eq!(age_text(Duration::from_secs(30)), "Just now", "seconds");
        assert_eq!(age_text(Duration::from_secs(150)), "2 min ago", "minutes");
        assert_eq!(age_text(Duration::from_mins(185)), "3 h ago", "hours");
    }
}
