//! The tokio runtime beside GPUI's executor, for work fischl and the network code need.

use std::pin::Pin;
use std::task::{self, Poll};

use gpui_kit::{App, Global};
use tokio::runtime::Handle;
use tokio::task::{JoinError, JoinHandle};

pub(crate) struct Runtime(pub(crate) Handle);

impl Global for Runtime {}

/// Work on the tokio runtime, aborted when this is dropped.
#[derive(Debug)]
pub(crate) struct RuntimeTask<T>(JoinHandle<T>);

impl<T> RuntimeTask<T> {
    pub(crate) fn is_finished(&self) -> bool {
        self.0.is_finished()
    }
}

impl<T> Future for RuntimeTask<T> {
    type Output = Result<T, JoinError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut task::Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx)
    }
}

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
