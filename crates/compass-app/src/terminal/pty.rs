//! The PTY under a terminal: its output watched for one line, its process killable.

use std::io;
#[cfg(windows)]
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite};
use polling::{Event, PollMode, Poller};
#[cfg(windows)]
use tracing::warn;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, FALSE, HANDLE,
};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

/// Enough for the longest line the watch looks for, escape codes and all.
const CARRY_LIMIT: usize = 1024;

/// Finds the first line `matches` accepts in a byte stream, however the reads split it.
pub(super) struct LineWatch {
    matches: fn(&str) -> bool,
    carry: Vec<u8>,
    seen: bool,
}

impl LineWatch {
    pub(super) fn new(matches: fn(&str) -> bool) -> Self {
        Self { matches, carry: Vec::new(), seen: false }
    }

    /// Takes the next read, and says whether a matching line has shown up yet.
    pub(super) fn feed(&mut self, bytes: &[u8]) -> bool {
        if self.seen {
            return true;
        }

        self.carry.extend_from_slice(bytes);
        self.seen = self
            .carry
            .split(|byte| *byte == b'\n')
            .any(|line| (self.matches)(&String::from_utf8_lossy(line)));

        let finished = self.carry.iter().rposition(|byte| *byte == b'\n');
        let keep_from = finished.map_or(0, |newline| newline + 1);
        let keep_from = keep_from.max(self.carry.len().saturating_sub(CARRY_LIMIT));
        self.carry.drain(..keep_from);

        self.seen
    }
}

/// A PTY whose reads also go through a `LineWatch`, so the event loop's bytes are seen first.
pub(super) struct WatchedPty {
    pty: tty::Pty,
    watch: LineWatch,
    seen: Arc<AtomicBool>,
}

impl WatchedPty {
    pub(super) fn new(pty: tty::Pty, watch: LineWatch, seen: Arc<AtomicBool>) -> Self {
        Self { pty, watch, seen }
    }
}

impl io::Read for WatchedPty {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.pty.reader().read(buf)?;
        if self.watch.feed(&buf[..read]) {
            self.seen.store(true, Ordering::Relaxed);
        }

        Ok(read)
    }
}

impl EventedReadWrite for WatchedPty {
    type Reader = Self;
    type Writer = <tty::Pty as EventedReadWrite>::Writer;

    unsafe fn register(
        &mut self,
        poll: &Arc<Poller>,
        event: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        // SAFETY: the PTY lives in `self`, so it outlives its registration as long as we do.
        unsafe { self.pty.register(poll, event, mode) }
    }

    fn reregister(&mut self, poll: &Arc<Poller>, event: Event, mode: PollMode) -> io::Result<()> {
        self.pty.reregister(poll, event, mode)
    }

    fn deregister(&mut self, poll: &Arc<Poller>) -> io::Result<()> {
        self.pty.deregister(poll)
    }

    fn reader(&mut self) -> &mut Self {
        self
    }

    fn writer(&mut self) -> &mut Self::Writer {
        self.pty.writer()
    }
}

impl EventedPty for WatchedPty {
    fn next_child_event(&mut self) -> Option<ChildEvent> {
        self.pty.next_child_event()
    }
}

impl OnResize for WatchedPty {
    fn on_resize(&mut self, size: WindowSize) {
        self.pty.on_resize(size);
    }
}

/// The program's process group, which it leads as its PTY's session leader.
#[cfg(unix)]
#[derive(Debug)]
pub(super) struct ChildProcess {
    group: libc::pid_t,
}

#[cfg(unix)]
impl ChildProcess {
    pub(super) fn of(pty: &tty::Pty) -> io::Result<Self> {
        let group = libc::pid_t::try_from(pty.child().id()).map_err(io::Error::other)?;
        Ok(Self { group })
    }

    pub(super) fn kill(&self) {
        // SAFETY: `kill` takes two integers and touches none of our memory.
        unsafe { libc::kill(-self.group, libc::SIGKILL) };
    }
}

/// 128 + SIGKILL, what a shell reports for a killed program.
#[cfg(windows)]
const KILLED_EXIT_CODE: u32 = 137;

/// Our own handle to the program's process, open until drop so its id can't be reused.
#[cfg(windows)]
#[derive(Debug)]
pub(super) struct ChildProcess {
    process: HANDLE,
    /// Kills the process when its last handle closes, which a Compass crash does too.
    job: Option<HANDLE>,
}

#[cfg(windows)]
impl ChildProcess {
    pub(super) fn of(pty: &tty::Pty) -> io::Result<Self> {
        // SAFETY: a pseudo-handle for this process, which needs no closing.
        let current = unsafe { GetCurrentProcess() };
        let mut process = ptr::null_mut();
        // SAFETY: the PTY we borrow keeps the source handle open, and the copy is ours to close.
        let copied = unsafe {
            DuplicateHandle(
                current,
                pty.child_watcher().raw_handle(),
                current,
                &raw mut process,
                0,
                FALSE,
                DUPLICATE_SAME_ACCESS,
            )
        };
        if copied == FALSE {
            return Err(io::Error::last_os_error());
        }

        let job = kill_on_close_job(process)
            .inspect_err(|error| {
                warn!("the server outlives a Compass crash: no job object: {error}");
            })
            .ok();

        Ok(Self { process, job })
    }

    pub(super) fn kill(&self) {
        // SAFETY: `process` stays open until `drop`.
        unsafe { TerminateProcess(self.process, KILLED_EXIT_CODE) };
    }
}

// SAFETY: a process handle may be used and closed from any thread.
#[cfg(windows)]
unsafe impl Send for ChildProcess {}

#[cfg(windows)]
impl Drop for ChildProcess {
    fn drop(&mut self) {
        for handle in self.job.into_iter().chain([self.process]) {
            // SAFETY: we opened each handle and nothing uses it after this.
            unsafe { CloseHandle(handle) };
        }
    }
}

/// A new job that kills `process` once the job's last handle closes.
#[cfg(windows)]
fn kill_on_close_job(process: HANDLE) -> io::Result<HANDLE> {
    // SAFETY: no attributes and no name ask for a fresh anonymous job.
    let job = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
    if job.is_null() {
        return Err(io::Error::last_os_error());
    }

    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let size =
        u32::try_from(size_of_val(&limits)).expect("the limits struct is a few hundred bytes");
    // SAFETY: `limits` is the struct this class reads, alive for the whole call.
    let limited = unsafe {
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size,
        )
    };
    // SAFETY: both handles are open.
    let assigned = limited != FALSE && unsafe { AssignProcessToJobObject(job, process) } != FALSE;
    if !assigned {
        let error = io::Error::last_os_error();
        // SAFETY: we just opened `job`, and nothing else holds it.
        unsafe { CloseHandle(job) };
        return Err(error);
    }

    Ok(job)
}

#[cfg(test)]
mod tests {
    use compass_core::openshen::readiness::is_shutdown_requested;

    use super::*;

    fn fed(chunks: &[&str]) -> Vec<bool> {
        let mut watch = LineWatch::new(is_shutdown_requested);
        chunks
            .iter()
            .map(|chunk| watch.feed(chunk.as_bytes()))
            .collect()
    }

    #[test]
    fn a_line_split_across_reads_still_matches_once_its_end_arrives() {
        assert_eq!(
            fed(&["INFO server ready\r\nINFO shutdown req", "uested\r\n"]),
            [false, true],
            "split in the phrase"
        );
        assert_eq!(
            fed(&["\u{1b}[3", "2m INFO\u{1b}[0m shutdown requested"]),
            [false, true],
            "split in a colour code"
        );
    }

    #[test]
    fn the_watch_stays_latched_and_ignores_lines_that_dont_match() {
        assert_eq!(
            fed(&[
                "INFO shutdown requested\n",
                "ERROR second shutdown signal\n"
            ]),
            [true, true],
            "latched"
        );
        assert_eq!(
            fed(&["INFO shutdown\n", "requested\n"]),
            [false, false],
            "the phrase broken by a newline is two lines"
        );
    }

    #[test]
    fn a_long_line_without_a_newline_keeps_only_its_tail() {
        let mut watch = LineWatch::new(is_shutdown_requested);
        watch.feed(&[b'x'; 10 * CARRY_LIMIT]);
        assert!(
            watch.carry.len() <= CARRY_LIMIT,
            "{} bytes kept",
            watch.carry.len()
        );
        assert!(watch.feed(b" shutdown requested"), "still watching");
    }
}
