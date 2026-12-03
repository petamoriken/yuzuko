//! Attribute values shared by the pipeline and the exporters.

#[derive(Clone, Debug, PartialEq)]
pub enum Attr {
  Str(String),
  Bool(bool),
  Int(i64),
  Double(f64),
  Strs(Vec<String>),
  Bools(Vec<bool>),
  Ints(Vec<i64>),
  Doubles(Vec<f64>),
}

impl Attr {
  pub fn display(&self) -> String {
    match self {
      Self::Str(value) => value.clone(),
      Self::Bool(value) => value.to_string(),
      Self::Int(value) => value.to_string(),
      Self::Double(value) => format_number(*value),
      Self::Strs(values) => join(values.iter().map(|value| value.as_str())),
      Self::Bools(values) => join(
        values
          .iter()
          .map(|value| if *value { "true" } else { "false" }),
      ),
      Self::Ints(values) => join(values.iter().map(|value| value.to_string())),
      Self::Doubles(values) => {
        join(values.iter().map(|value| format_number(*value)))
      }
    }
  }
}

pub fn format_number(value: f64) -> String {
  if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
    format!("{}", value as i64)
  } else {
    format!("{value}")
  }
}

fn join(values: impl Iterator<Item = impl AsRef<str>>) -> String {
  let mut out = String::from("[");
  for (index, value) in values.enumerate() {
    if index > 0 {
      out.push(',');
    }
    out.push_str(value.as_ref());
  }
  out.push(']');
  out
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyValue {
  pub key: String,
  pub value: Attr,
}

pub fn truncate(value: String, limit: Option<usize>) -> String {
  let Some(limit) = limit else {
    return value;
  };
  if value.chars().count() <= limit {
    return value;
  }
  value.chars().take(limit).collect()
}

pub fn push_attr(
  list: &mut Vec<KeyValue>,
  dropped: &mut u32,
  limit: usize,
  length: Option<usize>,
  key: String,
  mut value: Attr,
) {
  value = trim_attr(value, length);
  if let Some(slot) = list.iter_mut().find(|item| item.key == key) {
    slot.value = value;
    return;
  }
  if list.len() >= limit {
    *dropped = dropped.saturating_add(1);
    return;
  }
  list.push(KeyValue { key, value });
}

fn trim_attr(value: Attr, length: Option<usize>) -> Attr {
  match value {
    Attr::Str(text) => Attr::Str(truncate(text, length)),
    Attr::Strs(values) => Attr::Strs(
      values
        .into_iter()
        .map(|text| truncate(text, length))
        .collect(),
    ),
    other => other,
  }
}
