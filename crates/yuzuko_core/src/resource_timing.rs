//! Resource-timing samples reported on the realm thread.
//!
//! The HTTP worker records protocol and sizes on the response. It does not
//! call into this module. The realm that receives the body reports the sample.

use std::sync::Mutex;

/// One completed `fetch` or `XMLHttpRequest` body.
pub struct ResourceSample {
  pub name: String,
  pub initiator_type: &'static str,
  pub fetch_start: f64,
  pub response_start: f64,
  pub response_end: f64,
  pub protocol: String,
  pub status: u16,
  pub content_type: String,
  pub decoded_body_size: u64,
  pub encoded_body_size: u64,
}

type Reporter = for<'s, 'i> fn(&mut v8::PinScope<'s, 'i>, &ResourceSample);

static REPORTER: Mutex<Option<Reporter>> = Mutex::new(None);

pub fn set_reporter(reporter: Reporter) {
  let mut guard = REPORTER.lock().unwrap_or_else(|error| error.into_inner());
  *guard = Some(reporter);
}

pub fn report(scope: &mut v8::PinScope, sample: &ResourceSample) {
  let reporter = {
    let guard = REPORTER.lock().unwrap_or_else(|error| error.into_inner());
    *guard
  };
  if let Some(reporter) = reporter {
    reporter(scope, sample);
  }
}
