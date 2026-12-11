//! What uses the Open Shen server's files and ports, so two uses that clash never overlap.

use std::sync::{Mutex, MutexGuard, PoisonError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServerUse {
    /// The Server page's server, from the press of Start until it exits.
    Local,
    /// An Offline launch, from its checks until the game exits.
    Offline,
    /// The Server page's download.
    Download,
}

#[derive(Debug, Default)]
struct Users {
    local: bool,
    offline: usize,
    download: bool,
}

impl Users {
    /// The use already under way that `wanted` can't run beside, if any.
    fn clash(&self, wanted: ServerUse) -> Option<ServerUse> {
        let offline = (self.offline > 0).then_some(ServerUse::Offline);
        match wanted {
            ServerUse::Local | ServerUse::Download => offline,
            ServerUse::Offline if self.local => Some(ServerUse::Local),
            ServerUse::Offline => self.download.then_some(ServerUse::Download),
        }
    }

    fn take(&mut self, wanted: ServerUse) -> Result<(), ServerUse> {
        if let Some(clash) = self.clash(wanted) {
            return Err(clash);
        }

        match wanted {
            ServerUse::Local => self.local = true,
            ServerUse::Offline => self.offline += 1,
            ServerUse::Download => self.download = true,
        }

        Ok(())
    }

    fn give_back(&mut self, used: ServerUse) {
        match used {
            ServerUse::Local => self.local = false,
            ServerUse::Offline => self.offline -= 1,
            ServerUse::Download => self.download = false,
        }
    }
}

static USERS: Mutex<Users> = Mutex::new(Users { local: false, offline: 0, download: false });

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

fn users() -> MutexGuard<'static, Users> {
    USERS.lock().unwrap_or_else(PoisonError::into_inner)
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
    fn the_last_offline_game_to_end_frees_the_server() {
        let mut users = Users::default();

        users.take(ServerUse::Offline).unwrap();
        let second = users.take(ServerUse::Offline);
        users.give_back(ServerUse::Offline);
        let one_left = users.clash(ServerUse::Local);
        users.give_back(ServerUse::Offline);

        assert_eq!(second, Ok(()), "two Offline games");
        assert_eq!(one_left, Some(ServerUse::Offline), "one still plays");
        assert_eq!(users.clash(ServerUse::Local), None, "both ended");
    }
}
