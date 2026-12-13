//! One running Compass per data folder: a lock file, and a socket a second launch says "show" on.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, Write as _};
use std::path::Path;
use std::time::{Duration, Instant};
use std::{process, thread};

use interprocess::local_socket::tokio::Stream as AsyncStream;
use interprocess::local_socket::tokio::prelude::*;
use interprocess::local_socket::traits::Stream as _;
use interprocess::local_socket::{GenericNamespaced, ListenerOptions, Stream};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, BufReader};
use tokio::sync::mpsc;
use tokio::time;
use tracing::{debug, warn};

const LOCK_FILE: &str = "compass.lock";
/// The running Compass's socket name. Not in `compass.lock`: Windows can't read a locked file.
const SOCKET_FILE: &str = "compass.socket";
const SHOW: &str = "show";
const CONNECT_FOR: Duration = Duration::from_secs(3);
const CONNECT_RETRY: Duration = Duration::from_millis(100);
const READ_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_MESSAGE_BYTES: u64 = 64;
const FIRST_BACKOFF: Duration = Duration::from_millis(100);
const MAX_BACKOFF: Duration = Duration::from_secs(5);

/// Locks `compass.lock` and writes the socket name for a second launch to find.
///
/// `None` when another Compass holds the lock.
pub(crate) fn lock(data_dir: &Path) -> io::Result<Option<File>> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(data_dir.join(LOCK_FILE))?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(error)) => return Err(error),
    }

    fs::write(data_dir.join(SOCKET_FILE), socket_name())?;

    Ok(Some(file))
}

/// Asks the Compass that holds the lock to raise its window.
///
/// Retries for a few seconds, since that Compass may still be starting.
pub(crate) fn show_first(data_dir: &Path) -> io::Result<()> {
    let started = Instant::now();
    loop {
        match connect(data_dir) {
            Ok(mut stream) => return stream.write_all(format!("{SHOW}\n").as_bytes()),
            Err(error) if started.elapsed() >= CONNECT_FOR => return Err(error),
            Err(_) => thread::sleep(CONNECT_RETRY),
        }
    }
}

fn connect(data_dir: &Path) -> io::Result<Stream> {
    let name = fs::read_to_string(data_dir.join(SOCKET_FILE))?;

    Stream::connect(name.trim().to_owned().to_ns_name::<GenericNamespaced>()?)
}

/// Sends on `show` each time a second launch asks for the window.
pub(crate) async fn listen(show: mpsc::Sender<()>) {
    let listener = match socket_name()
        .to_ns_name::<GenericNamespaced>()
        .and_then(|name| ListenerOptions::new().name(name).create_tokio())
    {
        Ok(listener) => listener,
        Err(error) => {
            warn!("a second launch can't raise this window: {error}");
            return;
        }
    };

    let mut backoff = FIRST_BACKOFF;
    loop {
        let stream = match listener.accept().await {
            Ok(stream) => stream,
            Err(error) => {
                warn!("instance socket accept failed, retrying in {backoff:?}: {error}");
                time::sleep(backoff).await;
                backoff = (backoff * 2).min(MAX_BACKOFF);
                continue;
            }
        };

        backoff = FIRST_BACKOFF;
        if read_show(stream).await && show.send(()).await.is_err() {
            return;
        }
    }
}

/// Reads one short line, so a second launch that stalls or floods can't block the next.
async fn read_show(stream: AsyncStream) -> bool {
    let mut reader = BufReader::new(stream.take(MAX_MESSAGE_BYTES));
    let mut line = String::new();
    let read = time::timeout(READ_TIMEOUT, reader.read_line(&mut line)).await;

    match read {
        Ok(Ok(_)) => line.trim() == SHOW,
        Ok(Err(error)) => {
            debug!("a second launch hung up early: {error}");
            false
        }
        Err(_) => {
            debug!("a second launch stalled for {READ_TIMEOUT:?}");
            false
        }
    }
}

/// Has process `pid` taken the data folder, writing its socket name?
pub(crate) fn held_by(data_dir: &Path, pid: u32) -> bool {
    fs::read_to_string(data_dir.join(SOCKET_FILE))
        .is_ok_and(|name| name.trim() == socket_name_of(pid))
}

/// Unique among running processes, which is all a name read from `compass.socket` needs.
fn socket_name() -> String {
    socket_name_of(process::id())
}

fn socket_name_of(pid: u32) -> String {
    format!("ys-compass-{pid}.sock")
}
