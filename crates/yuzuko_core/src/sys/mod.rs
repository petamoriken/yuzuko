//! Process state, child processes, signals, and foreign function calls.

#[cfg(feature = "child")]
pub(crate) mod child;
pub(crate) mod fd_path;
#[cfg(feature = "ffi")]
pub(crate) mod ffi;
#[cfg(any(feature = "signal", feature = "child"))]
pub(crate) mod posix_signal;
pub(crate) mod process;
#[cfg(feature = "signal")]
pub(crate) mod signal;
