//! `OTEL_PROPAGATORS` for `tracecontext` and `baggage`.

use std::sync::atomic::{AtomicU8, Ordering};

use crate::config::Propagators;

const TRACECONTEXT: u8 = 1;
const BAGGAGE: u8 = 2;

static FLAGS: AtomicU8 = AtomicU8::new(TRACECONTEXT | BAGGAGE);

pub fn install(propagators: Propagators) {
  let mut bits = 0;
  if propagators.tracecontext {
    bits |= TRACECONTEXT;
  }
  if propagators.baggage {
    bits |= BAGGAGE;
  }
  FLAGS.store(bits, Ordering::Release);
}

pub fn tracecontext() -> bool {
  (FLAGS.load(Ordering::Acquire) & TRACECONTEXT) != 0
}

pub fn baggage() -> bool {
  (FLAGS.load(Ordering::Acquire) & BAGGAGE) != 0
}
