//! The tokio runtime beside GPUI's executor, for work fischl and the network code need.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};

use gpui_kit::{App, Global};
use tokio::runtime::Handle;
use tokio::task::{JoinError, JoinHandle};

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

impl<T> Future for RuntimeTask<T> {
    type Output = Result<T, JoinError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(context)
    }
}

pub(crate) fn spawn<F>(cx: &App, future: F) -> RuntimeTask<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    RuntimeTask(cx.global::<Runtime>().0.spawn(future))
}
