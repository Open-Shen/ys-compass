//! The tokio runtime beside GPUI's executor, for work fischl and the network code need.

use gpui_kit::{App, Global};
use tokio::runtime::Handle;
use tokio::task::JoinHandle;

pub(crate) struct Runtime(pub(crate) Handle);

impl Global for Runtime {}

/// Work on the tokio runtime; await it from a GPUI task, drop it to abort.
#[derive(Debug)]
pub(crate) struct RuntimeTask<T>(JoinHandle<T>);

impl<T> Drop for RuntimeTask<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

pub(crate) fn spawn<F>(cx: &App, future: F) -> RuntimeTask<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    RuntimeTask(cx.global::<Runtime>().0.spawn(future))
}
