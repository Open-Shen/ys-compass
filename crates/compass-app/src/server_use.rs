//! What uses the Open Shen server's files and ports, so two uses that clash never overlap.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
#[cfg(any(not(windows), test))]
use std::time::Duration;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServerUse {
    /// The Server page's server, from the press of Start until it exits.
    Local,
    /// An Offline launch, from its checks until the game exits.
    Offline,
    /// The Server page's download.
    Download,
    /// A background update's download, which any other use cancels.
    Update,
}

#[derive(Debug, Default)]
struct Users {
    local: bool,
    offline: bool,
    download: bool,
    /// Set to cancel the background update under way.
    update: Option<Arc<AtomicBool>>,
}

impl Users {
    /// The use already under way that `wanted` can't run beside, if any.
    fn clash(&self, wanted: ServerUse) -> Option<ServerUse> {
        match wanted {
            ServerUse::Offline | ServerUse::Update if self.local => Some(ServerUse::Local),
            ServerUse::Offline | ServerUse::Update if self.download => Some(ServerUse::Download),
            ServerUse::Update if self.update.is_some() => Some(ServerUse::Update),
            ServerUse::Local | ServerUse::Download | ServerUse::Offline | ServerUse::Update => {
                self.offline.then_some(ServerUse::Offline)
            }
        }
    }

    fn take(&mut self, wanted: ServerUse) -> Result<(), ServerUse> {
        if let Some(clash) = self.clash(wanted) {
            return Err(clash);
        }

        if let Some(cancel) = &self.update {
            cancel.store(true, Ordering::Relaxed);
        }

        match wanted {
            ServerUse::Local => self.local = true,
            ServerUse::Offline => self.offline = true,
            ServerUse::Download => self.download = true,
            ServerUse::Update => self.update = Some(Arc::default()),
        }

        Ok(())
    }

    fn give_back(&mut self, used: ServerUse) {
        match used {
            ServerUse::Local => self.local = false,
            ServerUse::Offline => self.offline = false,
            ServerUse::Download => self.download = false,
            ServerUse::Update => self.update = None,
        }
    }
}

static USERS: Mutex<Users> = Mutex::new(Users {
    local: false,
    offline: false,
    download: false,
    update: None,
});

/// A use under way, until it's dropped.
#[derive(Debug)]
pub(crate) struct Claim(ServerUse);

impl Drop for Claim {
    fn drop(&mut self) {
        users().give_back(self.0);
    }
}

/// Starts a `wanted` use, or names the one under way it would clash with.
pub(crate) fn claim(wanted: ServerUse) -> Result<Claim, ServerUse> {
    users().take(wanted).map(|()| Claim(wanted))
}

/// Starts a background update and gives its cancel flag, unless anything uses the server.
pub(crate) fn claim_update() -> Option<(Claim, Arc<AtomicBool>)> {
    #[cfg(not(windows))]
    if offline_server_lingers() {
        return None;
    }

    let mut users = users();
    users.take(ServerUse::Update).ok()?;
    let cancel = users.update.clone()?;

    Some((Claim(ServerUse::Update), cancel))
}

fn users() -> MutexGuard<'static, Users> {
    USERS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Under Wine the patch stops its server on a heartbeat, a few seconds after the game exits.
#[cfg(any(not(windows), test))]
const LINGER: Duration = Duration::from_secs(15);

static OFFLINE_ENDED: Mutex<Option<Instant>> = Mutex::new(None);

pub(crate) fn offline_game_ended() {
    *OFFLINE_ENDED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
}

/// Has an Offline game ended so recently that its server may still hold the ports?
#[cfg(not(windows))]
pub(crate) fn offline_server_lingers() -> bool {
    let ended = *OFFLINE_ENDED.lock().unwrap_or_else(PoisonError::into_inner);

    lingers(ended, Instant::now())
}

#[cfg(any(not(windows), test))]
fn lingers(ended: Option<Instant>, now: Instant) -> bool {
    ended.is_some_and(|ended| now.saturating_duration_since(ended) < LINGER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_server_and_an_offline_game_refuse_each_other() {
        let mut users = Users::default();

        users.take(ServerUse::Local).unwrap();
        let offline = users.take(ServerUse::Offline);
        users.give_back(ServerUse::Local);
        users.take(ServerUse::Offline).unwrap();
        let local = users.take(ServerUse::Local);

        assert_eq!(offline, Err(ServerUse::Local), "Offline while Local runs");
        assert_eq!(local, Err(ServerUse::Offline), "Local while Offline plays");
    }

    #[test]
    fn a_download_and_an_offline_game_refuse_each_other() {
        let mut users = Users::default();

        users.take(ServerUse::Download).unwrap();
        let offline = users.take(ServerUse::Offline);
        users.give_back(ServerUse::Download);
        users.take(ServerUse::Offline).unwrap();
        let download = users.take(ServerUse::Download);

        assert_eq!(
            offline,
            Err(ServerUse::Download),
            "Offline while downloading"
        );
        assert_eq!(
            download,
            Err(ServerUse::Offline),
            "download while Offline plays"
        );
    }

    #[test]
    fn every_other_use_cancels_a_background_update_and_goes_ahead() {
        for wanted in [ServerUse::Local, ServerUse::Offline, ServerUse::Download] {
            let mut users = Users::default();
            users.take(ServerUse::Update).unwrap();
            let cancel = users.update.clone().expect("update flag");

            let taken = users.take(wanted);

            assert_eq!(taken, Ok(()), "{wanted:?} goes ahead");
            assert!(cancel.load(Ordering::Relaxed), "{wanted:?} cancels");
        }
    }

    #[test]
    fn a_background_update_waits_for_every_other_use() {
        for under_way in [
            ServerUse::Local,
            ServerUse::Offline,
            ServerUse::Download,
            ServerUse::Update,
        ] {
            let mut users = Users::default();
            users.take(under_way).unwrap();

            assert_eq!(
                users.take(ServerUse::Update),
                Err(under_way),
                "{under_way:?}"
            );
        }
    }

    #[test]
    fn a_second_offline_game_waits_for_the_first_to_end() {
        let mut users = Users::default();

        users.take(ServerUse::Offline).unwrap();
        let second = users.take(ServerUse::Offline);
        users.give_back(ServerUse::Offline);
        let after = users.take(ServerUse::Offline);

        assert_eq!(second, Err(ServerUse::Offline), "two Offline games");
        assert_eq!(after, Ok(()), "the first ended");
    }

    #[test]
    fn only_a_game_that_just_ended_may_leave_its_server_behind() {
        let now = Instant::now();
        let ago = |seconds| now.checked_sub(Duration::from_secs(seconds));

        assert!(lingers(ago(3), now), "3 s ago");
        assert!(!lingers(ago(60), now), "a minute ago");
        assert!(!lingers(None, now), "none since Compass started");
    }
}
