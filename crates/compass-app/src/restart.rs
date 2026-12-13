//! Starts the updated Compass once this one has let go of the data folder.

use std::io;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use compass_core::self_update::Swap;
use tracing::{error, info, warn};

use crate::instance;

/// The new Compass takes the folder before its window exists, so a crash this soon rolls back.
const SETTLE_WAIT: Duration = Duration::from_secs(10);
const TAKEOVER_POLL: Duration = Duration::from_millis(100);
const ROLL_BACK_TRIES: u32 = 10;
/// Windows can hold the new image a moment after its process exits.
const ROLL_BACK_GAP: Duration = Duration::from_millis(200);

static REQUESTED: Mutex<Option<Swap>> = Mutex::new(None);

/// Asks `main` to start the swapped-in Compass once the window has closed.
pub(crate) fn request(swap: Swap) {
    *REQUESTED.lock().unwrap_or_else(PoisonError::into_inner) = Some(swap);
}

/// Takes back a `request`, so the window closing starts nothing.
pub(crate) fn cancel() {
    *REQUESTED.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

/// Starts the requested Compass, putting the old one back if the new one dies before it takes over.
pub(crate) fn run_requested(data_dir: &Path) {
    let Some(swap) = REQUESTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
    else {
        return;
    };

    info!("starting the updated Compass at {}", swap.target.display());
    if takes_over(&swap.target, data_dir) {
        return;
    }

    if let Err(rollback) = roll_back(&swap) {
        error!(
            "can't put the old Compass back at {}: {rollback}",
            swap.target.display()
        );
        return;
    }

    warn!("put the old Compass back");
    if let Err(spawn) = Command::new(&swap.target).spawn() {
        error!("can't start the old Compass again: {spawn}");
    }
}

fn roll_back(swap: &Swap) -> io::Result<()> {
    let mut rolled_back = swap.roll_back();
    for _ in 1..ROLL_BACK_TRIES {
        if rolled_back.is_ok() {
            break;
        }
        thread::sleep(ROLL_BACK_GAP);
        rolled_back = swap.roll_back();
    }

    rolled_back
}

/// Has `exe` held the data folder for `SETTLE_WAIT`, or at least not died with an error?
fn takes_over(exe: &Path, data_dir: &Path) -> bool {
    let mut child = match Command::new(exe).spawn() {
        Ok(child) => child,
        Err(spawn) => {
            warn!("can't start the updated Compass: {spawn}");
            return false;
        }
    };

    let mut settled_at = None;
    loop {
        if settled_at.is_none() && instance::held_by(data_dir, child.id()) {
            settled_at = Some(Instant::now() + SETTLE_WAIT);
        }

        if settled_at.is_some_and(|at| Instant::now() >= at) {
            return true;
        }

        // A clean exit is a second Compass someone started meanwhile, raising the first.
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => {
                warn!("the updated Compass exited before starting: {status}");
                return false;
            }
            Ok(Some(_)) => return true,
            Ok(None) => {}
            Err(wait) => {
                warn!("can't watch the updated Compass, leaving it be: {wait}");
                return true;
            }
        }

        thread::sleep(TAKEOVER_POLL);
    }
}
