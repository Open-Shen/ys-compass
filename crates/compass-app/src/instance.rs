//! One running Compass per data folder: a lock file, and a socket a second launch says "show" on.

use std::fs::{File, TryLockError};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::{self, Write as _};
use std::path::Path;

use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::traits::Stream as _;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Name};
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::sync::mpsc;
use tracing::{debug, warn};

const LOCK_FILE: &str = "compass.lock";
const SHOW: &str = "show";

/// The lock on `compass.lock`; `None` when another Compass holds it.
pub(crate) fn lock(data_dir: &Path) -> io::Result<Option<File>> {
    let file = File::create(data_dir.join(LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

/// Asks the Compass that holds the lock to raise its window.
pub(crate) fn show_first(data_dir: &Path) -> io::Result<()> {
    let mut stream = interprocess::local_socket::Stream::connect(socket_name(data_dir)?)?;

    stream.write_all(format!("{SHOW}\n").as_bytes())
}

/// Sends on `show` each time a second launch asks for the window.
pub(crate) async fn listen(data_dir: &Path, show: mpsc::Sender<()>) {
    let listener = match socket_name(data_dir)
        .and_then(|name| ListenerOptions::new().name(name).create_tokio())
    {
        Ok(listener) => listener,
        Err(error) => {
            warn!("a second launch can't raise this window: {error}");
            return;
        }
    };

    loop {
        let stream = match listener.accept().await {
            Ok(stream) => stream,
            Err(error) => {
                warn!("instance socket accept failed: {error}");
                continue;
            }
        };

        let mut line = String::new();
        if let Err(error) = BufReader::new(&stream).read_line(&mut line).await {
            debug!("a second launch hung up early: {error}");
            continue;
        }

        if line.trim() == SHOW && show.send(()).await.is_err() {
            return;
        }
    }
}

/// Hashed from the data folder, so two portable copies don't answer each other.
fn socket_name(data_dir: &Path) -> io::Result<Name<'static>> {
    let mut hasher = DefaultHasher::new();
    data_dir.hash(&mut hasher);

    format!("ys-compass-{:016x}.sock", hasher.finish()).to_ns_name::<GenericNamespaced>()
}
