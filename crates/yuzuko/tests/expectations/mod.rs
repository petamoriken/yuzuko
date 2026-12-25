//! Expectation notes that the conformance suites share.

/// An annotation and the hosts it covers. Every arm carries a reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Note {
  No,
  All { reason: String },
  Clauses(Vec<Clause>),
}

/// One operating system covered by an ignore or flaky reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Clause {
  pub(crate) platform: Platform,
  pub(crate) reason: String,
}

/// Names match `std::env::consts::OS` for the supported targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Platform {
  Linux,
  Macos,
  Windows,
}

impl Platform {
  pub(crate) fn host() -> Self {
    match std::env::consts::OS {
      "linux" => Self::Linux,
      "macos" => Self::Macos,
      "windows" => Self::Windows,
      other => panic!("unsupported platform {other}"),
    }
  }

  pub(crate) fn as_str(self) -> &'static str {
    match self {
      Self::Linux => "linux",
      Self::Macos => "macos",
      Self::Windows => "windows",
    }
  }
}

pub(crate) const PLATFORMS: [Platform; 3] =
  [Platform::Linux, Platform::Macos, Platform::Windows];

pub(crate) fn env_flag(name: &str) -> bool {
  std::env::var(name).ok().is_some_and(|value| value == "1")
}

pub(crate) fn noted_on(note: &Note, host: Platform) -> bool {
  match note {
    Note::No => false,
    Note::All { .. } => true,
    Note::Clauses(clauses) => {
      clauses.iter().any(|clause| clause.platform == host)
    }
  }
}

pub(crate) fn platform_index(platform: Platform) -> usize {
  match platform {
    Platform::Linux => 0,
    Platform::Macos => 1,
    Platform::Windows => 2,
  }
}

pub(crate) fn compact(slots: &[Option<String>; 3]) -> Note {
  if slots.iter().all(Option::is_none) {
    return Note::No;
  }
  if slots.iter().all(Option::is_some)
    && let Some(reason) = shared_slot_reason(slots)
  {
    return Note::All { reason };
  }
  let mut clauses = Vec::new();
  for (index, slot) in slots.iter().enumerate() {
    let Some(reason) = slot else {
      continue;
    };
    clauses.push(Clause {
      platform: PLATFORMS[index],
      reason: reason.clone(),
    });
  }
  if clauses.is_empty() {
    Note::No
  } else {
    Note::Clauses(clauses)
  }
}

/// Drop the operating system that just ran. An all-host reason is one
/// note, so dropping this host drops that note.
pub(crate) fn subtract_host(note: &Note, host: Platform) -> Note {
  match note {
    Note::No => Note::No,
    Note::All { .. } => Note::No,
    Note::Clauses(clauses) => {
      let mut slots = expand(clauses);
      slots[platform_index(host)] = None;
      compact(&slots)
    }
  }
}

pub(crate) fn expand(clauses: &[Clause]) -> [Option<String>; 3] {
  let mut slots: [Option<String>; 3] = [None, None, None];
  for clause in clauses {
    fill(
      &mut slots,
      clause.platform,
      clause.reason.clone(),
      "",
      "ignore",
    );
  }
  slots
}

pub(crate) fn shared_slot_reason(slots: &[Option<String>]) -> Option<String> {
  let mut found = None;
  for slot in slots {
    let Some(reason) = slot else {
      continue;
    };
    match &found {
      None => found = Some(reason.clone()),
      Some(previous) if previous == reason => {}
      Some(_) => return None,
    }
  }
  found
}

pub(crate) fn fill(
  slots: &mut [Option<String>; 3],
  platform: Platform,
  reason: String,
  key: &str,
  label: &str,
) {
  let index = platform_index(platform);
  match &slots[index] {
    Some(previous) if previous != &reason => {
      panic!("{key}: {label} gives two reasons for one host");
    }
    Some(_) => {}
    None => slots[index] = Some(reason),
  }
}
