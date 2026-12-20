mod contacts;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub(super) use windows::{Registration, install};
