//! Process state, child processes, signals, and foreign function calls.

#[cfg(feature = "child")]
pub(crate) mod child;
#[cfg(feature = "ffi")]
pub(crate) mod ffi;
pub(crate) mod opened_path;
pub(crate) mod process;
#[cfg(feature = "signal")]
pub(crate) mod signal;
#[cfg(any(feature = "signal", feature = "child"))]
pub(crate) mod signal_names;
