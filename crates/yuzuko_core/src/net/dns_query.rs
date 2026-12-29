//! Typed DNS records through the system resolver.
//!
//! `"A"` and `"AAAA"` stay on `getaddrinfo`. Every other type asks the
//! system resolver and parses the answer. The wire parser does not follow a
//! `CNAME` into another type. HTTPS (65) and SVCB (64) are service bindings
//! for the HTTP client. Their alias chain is followed by the caller.

#[cfg(unix)]
use std::sync::Mutex;

#[cfg(any(unix, test))]
const CLASS_IN: u16 = 1;
#[cfg(unix)]
const HOST_NOT_FOUND: i32 = 1;
#[cfg(unix)]
const NO_DATA: i32 = 4;
#[cfg(any(unix, test))]
const HOP_LIMIT: u8 = 64;

#[cfg(unix)]
static RESOLVER: Mutex<()> = Mutex::new(());

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
  Cname,
  Ns,
  Ptr,
  Mx,
  Txt,
  Srv,
  Soa,
  Caa,
  Naptr,
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
impl Kind {
  pub(crate) fn parse(name: &str) -> Option<Self> {
    Some(match name {
      "CNAME" => Self::Cname,
      "NS" => Self::Ns,
      "PTR" => Self::Ptr,
      "MX" => Self::Mx,
      "TXT" => Self::Txt,
      "SRV" => Self::Srv,
      "SOA" => Self::Soa,
      "CAA" => Self::Caa,
      "NAPTR" => Self::Naptr,
      _ => return None,
    })
  }

  fn wire(self) -> u16 {
    match self {
      Self::Cname => 5,
      Self::Ns => 2,
      Self::Ptr => 12,
      Self::Mx => 15,
      Self::Txt => 16,
      Self::Srv => 33,
      Self::Soa => 6,
      Self::Caa => 257,
      Self::Naptr => 35,
    }
  }
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MxRecord {
  pub preference: u16,
  pub exchange: String,
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SrvRecord {
  pub priority: u16,
  pub weight: u16,
  pub port: u16,
  pub target: String,
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SoaRecord {
  pub mname: String,
  pub rname: String,
  pub serial: u32,
  pub refresh: u32,
  pub retry: u32,
  pub expire: u32,
  pub minimum: u32,
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CaaRecord {
  pub critical: bool,
  pub tag: String,
  pub value: String,
}

/// HTTPS is DNS type 65. SVCB is DNS type 64.
pub const SERVICE_HTTPS: u16 = 65;
/// SVCB, used for an `https` URL whose port is not 443.
pub const SERVICE_SVCB: u16 = 64;

/// One HTTPS or SVCB record. An empty [`ServiceBinding::target`] is not
/// produced: a root target name is the owner name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceBinding {
  pub priority: u16,
  /// Domain to query or dial, without a trailing dot.
  pub target: String,
  pub ttl: u32,
  pub params: Vec<ServiceParam>,
}

/// A service parameter this parser understands.
/// Any other key is [`ServiceParam::Other`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceParam {
  Alpn(Vec<String>),
  NoDefaultAlpn,
  Port(u16),
  Ipv4(Vec<std::net::Ipv4Addr>),
  Ipv6(Vec<std::net::Ipv6Addr>),
  /// ECHConfigList bytes from SvcParam key 5. The caller decides whether
  /// rustls can use them.
  Ech(Vec<u8>),
  /// Keys the client must understand. The value does not include key 0.
  Mandatory(Vec<u16>),
  Other(u16),
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NaptrRecord {
  pub order: u16,
  pub preference: u16,
  pub flags: String,
  pub services: String,
  pub regexp: String,
  pub replacement: String,
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Typed {
  Names(Vec<String>),
  Mx(Vec<MxRecord>),
  Txt(Vec<Vec<String>>),
  Srv(Vec<SrvRecord>),
  Soa(Vec<SoaRecord>),
  Caa(Vec<CaaRecord>),
  Naptr(Vec<NaptrRecord>),
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
impl Typed {
  fn empty(kind: Kind) -> Self {
    match kind {
      Kind::Cname | Kind::Ns | Kind::Ptr => Self::Names(Vec::new()),
      Kind::Mx => Self::Mx(Vec::new()),
      Kind::Txt => Self::Txt(Vec::new()),
      Kind::Srv => Self::Srv(Vec::new()),
      Kind::Soa => Self::Soa(Vec::new()),
      Kind::Caa => Self::Caa(Vec::new()),
      Kind::Naptr => Self::Naptr(Vec::new()),
    }
  }
}

#[cfg(any(feature = "tcp", feature = "udp"))]
pub(crate) fn lookup(host: &str, kind: Kind) -> Result<Typed, ()> {
  #[cfg(unix)]
  {
    let packet = unix_query(host, kind.wire())?;
    if packet.is_empty() {
      return Ok(Typed::empty(kind));
    }
    parse_message(&packet, kind)
  }
  #[cfg(windows)]
  {
    windows_query(host, kind)
  }
  #[cfg(not(any(unix, windows)))]
  {
    let _ = (host, kind);
    Err(())
  }
}

/// HTTPS or SVCB records for `host`.
///
/// An empty vector is a name that has no records of that type, including
/// `NXDOMAIN`. A resolver failure is `Err`. Alias targets are not queried
/// again here. The error carries no extra detail: the caller only chooses
/// between a cached miss and trying again later.
#[allow(clippy::result_unit_err)]
pub fn lookup_service(
  host: &str,
  qtype: u16,
) -> Result<Vec<ServiceBinding>, ()> {
  #[cfg(unix)]
  {
    let packet = unix_service(host, qtype)?;
    if packet.is_empty() {
      return Ok(Vec::new());
    }
    parse_service_message(&packet, qtype)
  }
  #[cfg(windows)]
  {
    windows_service(host, qtype)
  }
  #[cfg(not(any(unix, windows)))]
  {
    let _ = (host, qtype);
    Err(())
  }
}

fn accept_binding(
  out: &mut Vec<ServiceBinding>,
  owner: &str,
  priority: u16,
  target: &str,
  ttl: u32,
  params: Vec<ServiceParam>,
) {
  let owner = owner.trim_end_matches('.').to_string();
  let target = target.trim_end_matches('.');
  let target = if target.is_empty() || target == "." {
    owner.clone()
  } else {
    target.to_string()
  };
  if target.is_empty() || owner.is_empty() {
    return;
  }
  // AliasMode cannot carry parameters or point at itself.
  if priority == 0
    && (!params.is_empty() || target.eq_ignore_ascii_case(&owner))
  {
    return;
  }
  out.push(ServiceBinding {
    priority,
    target,
    ttl,
    params,
  });
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[cfg(any(unix, test))]
fn parse_message(message: &[u8], kind: Kind) -> Result<Typed, ()> {
  if message.len() < 12 {
    return Err(());
  }
  let flags = u16_at(message, 2)?;
  let rcode = flags & 0x000f;
  if rcode != 0 {
    return Err(());
  }
  let questions = u16_at(message, 4)? as usize;
  let answers = u16_at(message, 6)? as usize;
  let mut pos = 12;
  for _ in 0..questions {
    pos = skip_name(message, pos)?;
    pos = pos.checked_add(4).ok_or(())?;
    if pos > message.len() {
      return Err(());
    }
  }
  let mut found = Typed::empty(kind);
  let qtype = kind.wire();
  for _ in 0..answers {
    pos = skip_name(message, pos)?;
    if pos.checked_add(10).ok_or(())? > message.len() {
      return Err(());
    }
    let typ = u16_at(message, pos)?;
    let class = u16_at(message, pos + 2)?;
    let rdlen = u16_at(message, pos + 8)? as usize;
    let rdata = pos + 10;
    let next = rdata.checked_add(rdlen).ok_or(())?;
    if next > message.len() {
      return Err(());
    }
    if typ == qtype && class == CLASS_IN {
      push_rdata(&mut found, message, rdata, next)?;
    }
    pos = next;
  }
  Ok(found)
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[cfg(any(unix, test))]
fn push_rdata(
  found: &mut Typed,
  message: &[u8],
  start: usize,
  end: usize,
) -> Result<(), ()> {
  match found {
    Typed::Names(rows) => {
      let (name, at) = read_name(message, start)?;
      if at > end {
        return Err(());
      }
      rows.push(name);
    }
    Typed::Mx(rows) => {
      if start + 2 > end {
        return Err(());
      }
      let preference = u16_at(message, start)?;
      let (exchange, at) = read_name(message, start + 2)?;
      if at > end {
        return Err(());
      }
      rows.push(MxRecord {
        preference,
        exchange,
      });
    }
    Typed::Txt(rows) => {
      let mut strings = Vec::new();
      let mut at = start;
      while at < end {
        let (text, next) = read_char_string(message, at, end)?;
        strings.push(text);
        at = next;
      }
      rows.push(strings);
    }
    Typed::Srv(rows) => {
      if start + 6 > end {
        return Err(());
      }
      let priority = u16_at(message, start)?;
      let weight = u16_at(message, start + 2)?;
      let port = u16_at(message, start + 4)?;
      let (target, at) = read_name(message, start + 6)?;
      if at > end {
        return Err(());
      }
      rows.push(SrvRecord {
        priority,
        weight,
        port,
        target,
      });
    }
    Typed::Soa(rows) => {
      let (mname, at) = read_name(message, start)?;
      if at > end {
        return Err(());
      }
      let (rname, at) = read_name(message, at)?;
      if at.checked_add(20).ok_or(())? > end {
        return Err(());
      }
      rows.push(SoaRecord {
        mname,
        rname,
        serial: u32_at(message, at)?,
        refresh: u32_at(message, at + 4)?,
        retry: u32_at(message, at + 8)?,
        expire: u32_at(message, at + 12)?,
        minimum: u32_at(message, at + 16)?,
      });
    }
    Typed::Caa(rows) => {
      if start + 2 > end {
        return Err(());
      }
      let flag = message[start];
      let tag_len = message[start + 1] as usize;
      let tag_at = start + 2;
      let value_at = tag_at.checked_add(tag_len).ok_or(())?;
      if value_at > end {
        return Err(());
      }
      rows.push(CaaRecord {
        critical: (flag & 0x80) != 0,
        tag: String::from_utf8_lossy(&message[tag_at..value_at]).into_owned(),
        value: String::from_utf8_lossy(&message[value_at..end]).into_owned(),
      });
    }
    Typed::Naptr(rows) => {
      if start + 4 > end {
        return Err(());
      }
      let order = u16_at(message, start)?;
      let preference = u16_at(message, start + 2)?;
      let (flags, at) = read_char_string(message, start + 4, end)?;
      let (services, at) = read_char_string(message, at, end)?;
      let (regexp, at) = read_char_string(message, at, end)?;
      let (replacement, name_end) = read_name(message, at)?;
      if name_end > end {
        return Err(());
      }
      rows.push(NaptrRecord {
        order,
        preference,
        flags,
        services,
        regexp,
        replacement,
      });
    }
  }
  Ok(())
}

#[cfg(any(unix, test))]
fn u16_at(message: &[u8], pos: usize) -> Result<u16, ()> {
  let end = pos.checked_add(2).ok_or(())?;
  let bytes = message.get(pos..end).ok_or(())?;
  Ok(u16::from_be_bytes([bytes[0], bytes[1]]))
}

#[cfg(any(unix, test))]
fn u32_at(message: &[u8], pos: usize) -> Result<u32, ()> {
  let end = pos.checked_add(4).ok_or(())?;
  let bytes = message.get(pos..end).ok_or(())?;
  Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[cfg(any(unix, test))]
fn read_char_string(
  message: &[u8],
  pos: usize,
  limit: usize,
) -> Result<(String, usize), ()> {
  if pos >= limit || pos >= message.len() {
    return Err(());
  }
  let len = message[pos] as usize;
  let start = pos + 1;
  let end = start.checked_add(len).ok_or(())?;
  if end > limit || end > message.len() {
    return Err(());
  }
  Ok((
    String::from_utf8_lossy(&message[start..end]).into_owned(),
    end,
  ))
}

/// A domain name and the position just after it in the uncompressed stream.
#[cfg(any(unix, test))]
fn read_name(message: &[u8], mut pos: usize) -> Result<(String, usize), ()> {
  let mut labels = Vec::new();
  let mut hops = 0u8;
  let mut end = None;
  loop {
    if pos >= message.len() {
      return Err(());
    }
    let len = message[pos];
    if len == 0 {
      if end.is_none() {
        end = Some(pos + 1);
      }
      break;
    }
    if (len & 0xC0) == 0xC0 {
      if pos + 1 >= message.len() {
        return Err(());
      }
      if end.is_none() {
        end = Some(pos + 2);
      }
      let offset = (((len as usize) & 0x3F) << 8) | message[pos + 1] as usize;
      hops = hops.checked_add(1).ok_or(())?;
      if hops > HOP_LIMIT {
        return Err(());
      }
      pos = offset;
      continue;
    }
    if (len & 0xC0) != 0 {
      return Err(());
    }
    let start = pos + 1;
    let stop = start + len as usize;
    if stop > message.len() {
      return Err(());
    }
    labels.push(String::from_utf8_lossy(&message[start..stop]).into_owned());
    pos = stop;
    hops = hops.checked_add(1).ok_or(())?;
    if hops > HOP_LIMIT {
      return Err(());
    }
  }
  Ok((labels.join("."), end.ok_or(())?))
}

#[cfg(any(unix, test))]
fn skip_name(message: &[u8], pos: usize) -> Result<usize, ()> {
  let (_, end) = read_name(message, pos)?;
  Ok(end)
}

/// Answer records of `qtype`. A malformed record is skipped. `NXDOMAIN` is
/// an empty list. Any other response code is an error.
#[cfg(any(unix, test))]
fn parse_service_message(
  message: &[u8],
  qtype: u16,
) -> Result<Vec<ServiceBinding>, ()> {
  if message.len() < 12 {
    return Err(());
  }
  let rcode = u16_at(message, 2)? & 0x000f;
  if rcode == 3 {
    return Ok(Vec::new());
  }
  if rcode != 0 {
    return Err(());
  }
  let questions = u16_at(message, 4)? as usize;
  let answers = u16_at(message, 6)? as usize;
  let mut pos = 12;
  for _ in 0..questions {
    pos = skip_name(message, pos)?;
    pos = pos.checked_add(4).ok_or(())?;
    if pos > message.len() {
      return Err(());
    }
  }
  let mut found = Vec::new();
  for _ in 0..answers {
    let (owner, next) = read_name(message, pos)?;
    pos = next;
    if pos.checked_add(10).ok_or(())? > message.len() {
      return Err(());
    }
    let typ = u16_at(message, pos)?;
    let class = u16_at(message, pos + 2)?;
    let ttl = u32_at(message, pos + 4)?;
    let rdlen = u16_at(message, pos + 8)? as usize;
    let rdata = pos + 10;
    let end = rdata.checked_add(rdlen).ok_or(())?;
    if end > message.len() {
      return Err(());
    }
    if typ == qtype
      && class == CLASS_IN
      && let Ok((priority, target, params)) = read_service(message, rdata, end)
    {
      accept_binding(&mut found, &owner, priority, &target, ttl, params);
    }
    pos = end;
  }
  Ok(found)
}

#[cfg(any(unix, test))]
fn read_service(
  message: &[u8],
  start: usize,
  end: usize,
) -> Result<(u16, String, Vec<ServiceParam>), ()> {
  if start + 2 > end {
    return Err(());
  }
  let priority = u16_at(message, start)?;
  let (target, pos) = read_name(message, start + 2)?;
  if pos > end {
    return Err(());
  }
  let params = parse_params(&message[pos..end])?;
  Ok((priority, target, params))
}

#[cfg(any(unix, test))]
fn parse_params(value: &[u8]) -> Result<Vec<ServiceParam>, ()> {
  let mut params = Vec::new();
  let mut at = 0;
  let mut last: Option<u16> = None;
  while at < value.len() {
    if at + 4 > value.len() {
      return Err(());
    }
    let key = u16::from_be_bytes([value[at], value[at + 1]]);
    let len = u16::from_be_bytes([value[at + 2], value[at + 3]]) as usize;
    if last.is_some_and(|prev| key <= prev) {
      return Err(());
    }
    last = Some(key);
    at += 4;
    let stop = at.checked_add(len).ok_or(())?;
    if stop > value.len() {
      return Err(());
    }
    params.push(decode_param(key, &value[at..stop])?);
    at = stop;
  }
  Ok(params)
}

#[cfg(any(unix, test))]
fn decode_param(key: u16, value: &[u8]) -> Result<ServiceParam, ()> {
  Ok(match key {
    0 => ServiceParam::Mandatory(read_mandatory(value)?),
    1 => ServiceParam::Alpn(read_alpn(value)?),
    2 => {
      if !value.is_empty() {
        return Err(());
      }
      ServiceParam::NoDefaultAlpn
    }
    3 => {
      if value.len() != 2 {
        return Err(());
      }
      ServiceParam::Port(u16::from_be_bytes([value[0], value[1]]))
    }
    4 => ServiceParam::Ipv4(read_ipv4(value)?),
    5 => ServiceParam::Ech(value.to_vec()),
    6 => ServiceParam::Ipv6(read_ipv6(value)?),
    other => ServiceParam::Other(other),
  })
}

#[cfg(any(unix, test))]
fn read_mandatory(value: &[u8]) -> Result<Vec<u16>, ()> {
  if !value.len().is_multiple_of(2) {
    return Err(());
  }
  let mut keys = Vec::new();
  let mut last: Option<u16> = None;
  for chunk in value.chunks(2) {
    let key = u16::from_be_bytes([chunk[0], chunk[1]]);
    if key == 0 || last.is_some_and(|prev| key <= prev) {
      return Err(());
    }
    last = Some(key);
    keys.push(key);
  }
  Ok(keys)
}

#[cfg(any(unix, test))]
fn read_alpn(value: &[u8]) -> Result<Vec<String>, ()> {
  let mut ids = Vec::new();
  let mut at = 0;
  while at < value.len() {
    let len = value[at] as usize;
    let start = at + 1;
    let stop = start.checked_add(len).ok_or(())?;
    if stop > value.len() {
      return Err(());
    }
    ids.push(String::from_utf8_lossy(&value[start..stop]).into_owned());
    at = stop;
  }
  Ok(ids)
}

#[cfg(any(unix, test))]
fn read_ipv4(value: &[u8]) -> Result<Vec<std::net::Ipv4Addr>, ()> {
  if !value.len().is_multiple_of(4) {
    return Err(());
  }
  Ok(
    value
      .chunks(4)
      .map(|chunk| {
        std::net::Ipv4Addr::new(chunk[0], chunk[1], chunk[2], chunk[3])
      })
      .collect(),
  )
}

#[cfg(any(unix, test))]
fn read_ipv6(value: &[u8]) -> Result<Vec<std::net::Ipv6Addr>, ()> {
  if !value.len().is_multiple_of(16) {
    return Err(());
  }
  Ok(
    value
      .chunks(16)
      .map(|chunk| {
        let mut octets = [0u8; 16];
        octets.copy_from_slice(chunk);
        std::net::Ipv6Addr::from(octets)
      })
      .collect(),
  )
}

#[cfg(unix)]
fn unix_query(host: &str, qtype: u16) -> Result<Vec<u8>, ()> {
  let Ok(name) = std::ffi::CString::new(host) else {
    return Err(());
  };
  let mut buf = vec![0u8; 65535];
  let _guard = RESOLVER.lock().unwrap_or_else(|error| error.into_inner());
  let len = unsafe {
    res_query(
      name.as_ptr(),
      CLASS_IN as libc::c_int,
      qtype as libc::c_int,
      buf.as_mut_ptr(),
      buf.len() as libc::c_int,
    )
  };
  if len < 0 {
    return if h_errno_value() == NO_DATA {
      Ok(Vec::new())
    } else {
      Err(())
    };
  }
  let len = len as usize;
  if len > buf.len() {
    return Err(());
  }
  buf.truncate(len);
  Ok(buf)
}

#[cfg(unix)]
fn unix_service(host: &str, qtype: u16) -> Result<Vec<u8>, ()> {
  match unix_query(host, qtype) {
    Ok(packet) => Ok(packet),
    // `NXDOMAIN` has no HTTPS record. A timeout or a server failure does.
    Err(()) if h_errno_value() == HOST_NOT_FOUND => Ok(Vec::new()),
    Err(()) => Err(()),
  }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[link(name = "resolv")]
unsafe extern "C" {
  #[link_name = "res_9_query"]
  fn res_query(
    dname: *const libc::c_char,
    class: libc::c_int,
    type_: libc::c_int,
    answer: *mut u8,
    anslen: libc::c_int,
  ) -> libc::c_int;
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
#[link(name = "resolv")]
unsafe extern "C" {
  // glibc's plain `res_query` exists only from 2.34. The older export is
  // versioned `__res_query` at that architecture's baseline: `GLIBC_2.2.5`
  // on x86_64 and `GLIBC_2.17` on aarch64. aarch64 has no `GLIBC_2.2.5`
  // version node. rust-lld does not bind an unversioned `__res_query`.
  #[cfg_attr(
    all(target_env = "gnu", target_arch = "x86_64"),
    link_name = "__res_query@GLIBC_2.2.5"
  )]
  #[cfg_attr(
    all(target_env = "gnu", target_arch = "aarch64"),
    link_name = "__res_query@GLIBC_2.17"
  )]
  fn res_query(
    dname: *const libc::c_char,
    class: libc::c_int,
    type_: libc::c_int,
    answer: *mut u8,
    anslen: libc::c_int,
  ) -> libc::c_int;
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
unsafe extern "C" {
  static h_errno: libc::c_int;
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn h_errno_value() -> i32 {
  unsafe { h_errno }
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
unsafe extern "C" {
  fn __h_errno_location() -> *mut libc::c_int;
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
fn h_errno_value() -> i32 {
  unsafe { *__h_errno_location() }
}

#[cfg(any(feature = "tcp", feature = "udp"))]
#[cfg(windows)]
fn windows_query(host: &str, kind: Kind) -> Result<Typed, ()> {
  use std::ffi::CString;

  use windows_sys::Win32::NetworkManagement::Dns::{
    DNS_QUERY_STANDARD, DNS_RECORDA, DnsFree, DnsFreeRecordList, DnsQuery_A,
  };

  const DNS_INFO_NO_RECORDS: u32 = 9501;
  let Ok(name) = CString::new(host) else {
    return Err(());
  };
  let qtype = kind.wire();
  let mut head: *mut DNS_RECORDA = std::ptr::null_mut();
  let status = unsafe {
    DnsQuery_A(
      name.as_ptr() as windows_sys::core::PCSTR,
      qtype,
      DNS_QUERY_STANDARD,
      std::ptr::null_mut(),
      &mut head,
      std::ptr::null_mut(),
    )
  };
  if status == DNS_INFO_NO_RECORDS {
    return Ok(Typed::empty(kind));
  }
  if status != 0 || head.is_null() {
    if !head.is_null() {
      unsafe { DnsFree(head.cast(), DnsFreeRecordList) };
    }
    return Err(());
  }
  let mut found = Typed::empty(kind);
  let mut record = head;
  while !record.is_null() {
    let current = unsafe { &*record };
    let section = unsafe { current.Flags.DW } & 0b11;
    if section == 1
      && current.wType == qtype
      && windows_push(&mut found, current).is_err()
    {
      unsafe { DnsFree(head.cast(), DnsFreeRecordList) };
      return Err(());
    }
    record = current.pNext;
  }
  unsafe { DnsFree(head.cast(), DnsFreeRecordList) };
  Ok(found)
}

#[cfg(windows)]
fn windows_service(host: &str, qtype: u16) -> Result<Vec<ServiceBinding>, ()> {
  use std::ffi::CString;

  use windows_sys::Win32::NetworkManagement::Dns::{
    DNS_QUERY_STANDARD, DNS_RECORDA, DnsFree, DnsFreeRecordList, DnsQuery_A,
  };

  const DNS_INFO_NO_RECORDS: u32 = 9501;
  const DNS_ERROR_RCODE_NAME_ERROR: u32 = 9003;
  let Ok(name) = CString::new(host) else {
    return Err(());
  };
  let mut head: *mut DNS_RECORDA = std::ptr::null_mut();
  let status = unsafe {
    DnsQuery_A(
      name.as_ptr() as windows_sys::core::PCSTR,
      qtype,
      DNS_QUERY_STANDARD,
      std::ptr::null_mut(),
      &mut head,
      std::ptr::null_mut(),
    )
  };
  if status == DNS_INFO_NO_RECORDS || status == DNS_ERROR_RCODE_NAME_ERROR {
    if !head.is_null() {
      unsafe { DnsFree(head.cast(), DnsFreeRecordList) };
    }
    return Ok(Vec::new());
  }
  if status != 0 || head.is_null() {
    if !head.is_null() {
      unsafe { DnsFree(head.cast(), DnsFreeRecordList) };
    }
    return Err(());
  }
  let mut found = Vec::new();
  let mut record = head;
  while !record.is_null() {
    let current = unsafe { &*record };
    let section = unsafe { current.Flags.DW } & 0b11;
    if section == 1
      && current.wType == qtype
      && let Some(binding) = windows_binding(current)
    {
      found.push(binding);
    }
    record = current.pNext;
  }
  unsafe { DnsFree(head.cast(), DnsFreeRecordList) };
  Ok(found)
}

#[cfg(windows)]
fn windows_binding(
  record: &windows_sys::Win32::NetworkManagement::Dns::DNS_RECORDA,
) -> Option<ServiceBinding> {
  let owner = dns_text(record.pName);
  let data = unsafe { record.Data.SVCB };
  let target = if data.pszTargetName.is_null() {
    String::new()
  } else {
    dns_text(data.pszTargetName)
  };
  let params = windows_params(&data).ok()?;
  let mut out = Vec::new();
  accept_binding(
    &mut out,
    &owner,
    data.wSvcPriority,
    &target,
    record.dwTtl,
    params,
  );
  out.pop()
}

#[cfg(windows)]
fn windows_params(
  data: &windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_DATA,
) -> Result<Vec<ServiceParam>, ()> {
  if data.cSvcParams == 0 {
    return Ok(Vec::new());
  }
  if data.pSvcParams.is_null() {
    return Err(());
  }
  let mut params = Vec::new();
  let mut last: Option<u16> = None;
  for index in 0..data.cSvcParams as usize {
    let param = unsafe { &*data.pSvcParams.add(index) };
    if last.is_some_and(|prev| param.wSvcParamKey <= prev) {
      return Err(());
    }
    last = Some(param.wSvcParamKey);
    params.push(windows_param(param)?);
  }
  Ok(params)
}

#[cfg(windows)]
fn windows_param(
  param: &windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_PARAM,
) -> Result<ServiceParam, ()> {
  Ok(match param.wSvcParamKey {
    0 => {
      let mandatory = unsafe { param.Anonymous.pMandatory };
      if mandatory.is_null() {
        return Err(());
      }
      let mandatory = unsafe { &*mandatory };
      ServiceParam::Mandatory(windows_mandatory(mandatory)?)
    }
    1 => {
      let alpn = unsafe { param.Anonymous.pAlpn };
      if alpn.is_null() {
        return Err(());
      }
      ServiceParam::Alpn(windows_alpn(unsafe { &*alpn })?)
    }
    2 => ServiceParam::NoDefaultAlpn,
    3 => ServiceParam::Port(unsafe { param.Anonymous.wPort }),
    4 => {
      let hints = unsafe { param.Anonymous.pIpv4Hints };
      if hints.is_null() {
        return Err(());
      }
      ServiceParam::Ipv4(windows_ipv4(unsafe { &*hints })?)
    }
    5 => {
      let unknown = unsafe { param.Anonymous.pUnknown };
      if unknown.is_null() {
        return Err(());
      }
      let unknown = unsafe { &*unknown };
      let len = usize::from(unknown.cBytes);
      // `pbSvcParamValue` is a flexible array. A zero length does not read it.
      let bytes = if len == 0 {
        &[]
      } else {
        unsafe {
          std::slice::from_raw_parts(unknown.pbSvcParamValue.as_ptr(), len)
        }
      };
      ServiceParam::Ech(bytes.to_vec())
    }
    6 => {
      let hints = unsafe { param.Anonymous.pIpv6Hints };
      if hints.is_null() {
        return Err(());
      }
      ServiceParam::Ipv6(windows_ipv6(unsafe { &*hints })?)
    }
    other => ServiceParam::Other(other),
  })
}

#[cfg(windows)]
fn windows_mandatory(
  mandatory: &windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_PARAM_MANDATORY,
) -> Result<Vec<u16>, ()> {
  let mut keys = Vec::new();
  let mut last: Option<u16> = None;
  let base = mandatory.rgwMandatoryKeys.as_ptr();
  for index in 0..mandatory.cMandatoryKeys as usize {
    let key = unsafe { *base.add(index) };
    if key == 0 || last.is_some_and(|prev| key <= prev) {
      return Err(());
    }
    last = Some(key);
    keys.push(key);
  }
  Ok(keys)
}

#[cfg(windows)]
fn windows_alpn(
  alpn: &windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_PARAM_ALPN,
) -> Result<Vec<String>, ()> {
  let mut ids = Vec::new();
  let base = alpn.rgIds.as_ptr();
  for index in 0..alpn.cIds as usize {
    let id = unsafe { &*base.add(index) };
    if id.pbId.is_null() && id.cBytes > 0 {
      return Err(());
    }
    let bytes = if id.cBytes == 0 {
      &[]
    } else {
      unsafe { std::slice::from_raw_parts(id.pbId, id.cBytes as usize) }
    };
    ids.push(String::from_utf8_lossy(bytes).into_owned());
  }
  Ok(ids)
}

#[cfg(windows)]
fn windows_ipv4(
  hints: &windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_PARAM_IPV4,
) -> Result<Vec<std::net::Ipv4Addr>, ()> {
  let mut addrs = Vec::new();
  let base = hints.rgIps.as_ptr();
  for index in 0..hints.cIps as usize {
    // The address is stored in network order. On little-endian that is the
    // in-memory byte order of the `u32`.
    let raw = unsafe { *base.add(index) };
    let bytes = raw.to_ne_bytes();
    addrs.push(std::net::Ipv4Addr::new(
      bytes[0], bytes[1], bytes[2], bytes[3],
    ));
  }
  Ok(addrs)
}

#[cfg(windows)]
fn windows_ipv6(
  hints: &windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_PARAM_IPV6,
) -> Result<Vec<std::net::Ipv6Addr>, ()> {
  let mut addrs = Vec::new();
  let base = hints.rgIps.as_ptr();
  for index in 0..hints.cIps as usize {
    let bytes = unsafe { (*base.add(index)).IP6Byte };
    addrs.push(std::net::Ipv6Addr::from(bytes));
  }
  Ok(addrs)
}

#[cfg(any(test, feature = "tcp", feature = "udp"))]
#[cfg(windows)]
fn windows_push(
  found: &mut Typed,
  record: &windows_sys::Win32::NetworkManagement::Dns::DNS_RECORDA,
) -> Result<(), ()> {
  match found {
    Typed::Names(rows) => {
      let data = unsafe { record.Data.PTR };
      rows.push(dns_text(data.pNameHost));
    }
    Typed::Mx(rows) => {
      let data = unsafe { record.Data.MX };
      rows.push(MxRecord {
        preference: data.wPreference,
        exchange: dns_text(data.pNameExchange),
      });
    }
    Typed::Txt(rows) => {
      // `pStringArray` is a one-element array that the record extends.
      // Read it in place. A copy of the union holds only the first pointer.
      let data = &raw const record.Data.TXT;
      let count = unsafe { (*data).dwStringCount } as usize;
      let base = unsafe { &raw const (*data).pStringArray }
        .cast::<windows_sys::core::PSTR>();
      let mut strings = Vec::with_capacity(count);
      for index in 0..count {
        let pointer = unsafe { *base.add(index) };
        strings.push(lossy_c(pointer));
      }
      rows.push(strings);
    }
    Typed::Srv(rows) => {
      let data = unsafe { record.Data.SRV };
      rows.push(SrvRecord {
        priority: data.wPriority,
        weight: data.wWeight,
        port: data.wPort,
        target: dns_text(data.pNameTarget),
      });
    }
    Typed::Soa(rows) => {
      let data = unsafe { record.Data.SOA };
      rows.push(SoaRecord {
        mname: dns_text(data.pNamePrimaryServer),
        rname: dns_text(data.pNameAdministrator),
        serial: data.dwSerialNo,
        refresh: data.dwRefresh,
        retry: data.dwRetry,
        expire: data.dwExpire,
        minimum: data.dwDefaultTtl,
      });
    }
    Typed::Caa(rows) => {
      // Windows has no CAA data struct. `Data` holds the raw RDATA, which
      // is `wDataLength` bytes and runs past the union. It is not
      // `DNS_UNKNOWN_DATA`, so there is no byte count in front.
      let count = usize::from(record.wDataLength);
      if count < 2 {
        return Err(());
      }
      let base = (&raw const record.Data).cast::<u8>();
      let bytes = unsafe { std::slice::from_raw_parts(base, count) };
      let tag_len = bytes[1] as usize;
      if tag_len + 2 > bytes.len() {
        return Err(());
      }
      rows.push(CaaRecord {
        critical: (bytes[0] & 0x80) != 0,
        tag: String::from_utf8_lossy(&bytes[2..2 + tag_len]).into_owned(),
        value: String::from_utf8_lossy(&bytes[2 + tag_len..]).into_owned(),
      });
    }
    Typed::Naptr(rows) => {
      let data = unsafe { record.Data.NAPTR };
      rows.push(NaptrRecord {
        order: data.wOrder,
        preference: data.wPreference,
        flags: lossy_c(data.pFlags),
        services: lossy_c(data.pService),
        regexp: lossy_c(data.pRegularExpression),
        replacement: dns_text(data.pReplacement),
      });
    }
  }
  Ok(())
}

#[cfg(windows)]
fn dns_text(pointer: windows_sys::core::PSTR) -> String {
  let text = lossy_c(pointer);
  text.strip_suffix('.').unwrap_or(&text).to_string()
}

#[cfg(windows)]
fn lossy_c(pointer: windows_sys::core::PSTR) -> String {
  if pointer.is_null() {
    return String::new();
  }
  unsafe {
    std::ffi::CStr::from_ptr(pointer.cast())
      .to_string_lossy()
      .into_owned()
  }
}

#[cfg(test)]
mod tests {
  use super::{
    Kind, SERVICE_HTTPS, ServiceParam, Typed, parse_message,
    parse_service_message,
  };
  #[cfg(windows)]
  use windows_sys::Win32::NetworkManagement::Dns::DNS_RECORDA;

  fn mx_packet() -> Vec<u8> {
    vec![
      0x00, 0x01, 0x81, 0x80, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
      0x07, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 0x03, b'c', b'o', b'm',
      0x00, 0x00, 0x0f, 0x00, 0x01, 0xC0, 0x0C, 0x00, 0x0f, 0x00, 0x01, 0x00,
      0x00, 0x00, 0x3c, 0x00, 0x09, 0x00, 0x0a, 0x04, b'm', b'a', b'i', b'l',
      0xC0, 0x0C,
    ]
  }

  #[test]
  fn mx_answer_uses_compression_and_ignores_another_type() {
    let parsed = parse_message(&mx_packet(), Kind::Mx).expect("mx");
    let Typed::Mx(rows) = parsed else {
      panic!("not mx");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].preference, 10);
    assert_eq!(rows[0].exchange, "mail.example.com");

    let mut mixed = mx_packet();
    mixed[7] = 2;
    // Insert a CNAME answer before the MX by raising ANCOUNT and prefixing
    // a record that is not MX. The existing MX stays the second answer.
    let cname = [
      0xC0, 0x0C, 0x00, 0x05, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3c, 0x00, 0x02,
      0xC0, 0x0C,
    ];
    let at = 12 + 1 + 7 + 1 + 3 + 1 + 4;
    mixed.splice(at..at, cname);
    let parsed = parse_message(&mixed, Kind::Mx).expect("mixed");
    let Typed::Mx(rows) = parsed else {
      panic!("not mx");
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].exchange, "mail.example.com");
    let Typed::Names(names) = parse_message(&mixed, Kind::Cname).unwrap()
    else {
      panic!("cname");
    };
    assert_eq!(names, vec!["example.com".to_string()]);
  }

  #[test]
  fn record_type_names_are_exact() {
    for name in [
      "CNAME", "NS", "PTR", "MX", "TXT", "SRV", "SOA", "CAA", "NAPTR",
    ] {
      assert!(Kind::parse(name).is_some(), "{name}");
    }
    assert_eq!(Kind::parse("mx"), None);
    assert_eq!(Kind::parse("A"), None);
  }

  #[test]
  fn nxdomain_and_a_pointer_loop_fail() {
    let mut packet = mx_packet();
    packet[3] = 0x83;
    assert!(parse_message(&packet, Kind::Mx).is_err());
    let looped = [
      0x00, 0x01, 0x81, 0x80, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
      0xC0, 0x0C, 0x00, 0x0f, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04,
      0x00, 0x01, 0xC0, 0x0C,
    ];
    assert!(parse_message(&looped, Kind::Mx).is_err());
  }

  #[test]
  fn txt_caa_and_srv_rdata_keep_every_record() {
    let txt = [
      0x00, 0x01, 0x81, 0x80, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
      0x00, 0x00, 0x10, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x03,
      b'f', b'o', b'o', 0x03, b'b', b'a', b'r',
    ];
    let Typed::Txt(rows) = parse_message(&txt, Kind::Txt).unwrap() else {
      panic!("txt");
    };
    assert_eq!(rows, vec![vec!["foo".to_string(), "bar".to_string()]]);

    let caa = [
      0x00, 0x01, 0x81, 0x80, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
      0x00, 0x01, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x09, 0x80,
      0x05, b'i', b's', b's', b'u', b'e', b'c', b'a',
    ];
    let Typed::Caa(rows) = parse_message(&caa, Kind::Caa).unwrap() else {
      panic!("caa");
    };
    assert!(rows[0].critical);
    assert_eq!(rows[0].tag, "issue");
    assert_eq!(rows[0].value, "ca");
    // RFC 8659 numbers the flags from the high bit, so the low bit is not
    // Issuer Critical.
    let mut low = caa;
    low[23] = 0x01;
    let Typed::Caa(rows) = parse_message(&low, Kind::Caa).unwrap() else {
      panic!("caa");
    };
    assert!(!rows[0].critical);

    let srv = [
      0x00, 0x01, 0x81, 0x80, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
      0x00, 0x00, 0x21, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0f, 0x00,
      0x01, 0x00, 0x02, 0x01, 0xbb, 0x07, b'e', b'x', b'a', b'm', b'p', b'l',
      b'e', 0x00,
    ];
    let Typed::Srv(rows) = parse_message(&srv, Kind::Srv).unwrap() else {
      panic!("srv");
    };
    assert_eq!(rows[0].priority, 1);
    assert_eq!(rows[0].weight, 2);
    assert_eq!(rows[0].port, 443);
    assert_eq!(rows[0].target, "example");
  }

  fn https_packet(rdata: &[u8], answers: u16) -> Vec<u8> {
    let mut packet = vec![
      0x00, 0x01, 0x81, 0x80, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    packet.extend_from_slice(&[2, b'h', b'3']);
    packet.extend_from_slice(&[7]);
    packet.extend_from_slice(b"invalid");
    packet.push(0);
    packet.extend_from_slice(&[0x00, 0x41, 0x00, 0x01]);
    packet[6] = (answers >> 8) as u8;
    packet[7] = answers as u8;
    if answers == 0 {
      return packet;
    }
    // The question name starts at offset 12.
    packet.extend_from_slice(&[
      0xC0, 0x0C, 0x00, 0x41, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3c,
    ]);
    packet.extend_from_slice(&(rdata.len() as u16).to_be_bytes());
    packet.extend_from_slice(rdata);
    packet
  }

  #[test]
  fn https_record_keeps_alpn_port_hints_and_a_root_target() {
    let mut rdata = vec![0x00, 0x01, 0x00];
    // alpn = h3
    rdata.extend_from_slice(&[0x00, 0x01, 0x00, 0x03, 0x02, b'h', b'3']);
    // port 443
    rdata.extend_from_slice(&[0x00, 0x03, 0x00, 0x02, 0x01, 0xbb]);
    // ipv4 127.0.0.1 and ipv6 ::1
    rdata.extend_from_slice(&[
      0x00, 0x04, 0x00, 0x04, 127, 0, 0, 1, 0x00, 0x05, 0x00, 0x02, 0x01, 0x02,
      0x00, 0x06, 0x00, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1,
    ]);
    let parsed = parse_service_message(&https_packet(&rdata, 1), SERVICE_HTTPS)
      .expect("https");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].priority, 1);
    assert_eq!(parsed[0].target, "h3.invalid");
    assert_eq!(parsed[0].ttl, 60);
    assert_eq!(
      parsed[0].params,
      vec![
        ServiceParam::Alpn(vec!["h3".to_string()]),
        ServiceParam::Port(443),
        ServiceParam::Ipv4(vec![std::net::Ipv4Addr::LOCALHOST]),
        ServiceParam::Ech(vec![1, 2]),
        ServiceParam::Ipv6(vec![std::net::Ipv6Addr::LOCALHOST]),
      ]
    );
  }

  #[test]
  fn https_record_drops_an_unsorted_parameter_and_keeps_an_alias() {
    let unsorted = vec![
      0x00, 0x01, 0x00, 0x00, 0x03, 0x00, 0x02, 0x01, 0xbb, 0x00, 0x01, 0x00,
      0x03, 0x02, b'h', b'3',
    ];
    let parsed =
      parse_service_message(&https_packet(&unsorted, 1), SERVICE_HTTPS)
        .expect("unsorted");
    assert!(parsed.is_empty());

    let mut alias = vec![0x00, 0x00];
    alias.extend_from_slice(&[5]);
    alias.extend_from_slice(b"alias");
    alias.extend_from_slice(&[7]);
    alias.extend_from_slice(b"invalid");
    alias.push(0);
    let parsed = parse_service_message(&https_packet(&alias, 1), SERVICE_HTTPS)
      .expect("alias");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].priority, 0);
    assert_eq!(parsed[0].target, "alias.invalid");
    assert!(parsed[0].params.is_empty());

    let mut nx = https_packet(&[], 0);
    nx[3] = 0x83;
    let parsed = parse_service_message(&nx, SERVICE_HTTPS).expect("nxdomain");
    assert!(parsed.is_empty());
  }

  /// A `DNS_RECORDA` followed by `extra` bytes, as `DnsQuery_A` lays out a
  /// record whose data runs past the union.
  #[cfg(windows)]
  fn windows_record(extra: usize) -> (Vec<u64>, *mut DNS_RECORDA) {
    let bytes = std::mem::size_of::<DNS_RECORDA>() + extra;
    let mut buffer = vec![0u64; bytes.div_ceil(8)];
    let record = buffer.as_mut_ptr().cast();
    (buffer, record)
  }

  #[cfg(windows)]
  #[test]
  fn windows_caa_reads_the_raw_rdata_past_the_union() {
    use super::windows_push;

    // flags 128, tag "issue", value "letsencrypt.org", 22 bytes.
    let mut rdata = vec![0x80, 5];
    rdata.extend_from_slice(b"issue");
    rdata.extend_from_slice(b"letsencrypt.org");
    let (_buffer, record) = windows_record(rdata.len());
    unsafe {
      (*record).wType = 257;
      (*record).wDataLength = rdata.len() as u16;
      std::ptr::copy_nonoverlapping(
        rdata.as_ptr(),
        (&raw mut (*record).Data).cast::<u8>(),
        rdata.len(),
      );
    }
    let mut found = Typed::empty(Kind::Caa);
    windows_push(&mut found, unsafe { &*record }).expect("caa");
    let Typed::Caa(rows) = found else {
      panic!("caa");
    };
    assert!(rows[0].critical);
    assert_eq!(rows[0].tag, "issue");
    assert_eq!(rows[0].value, "letsencrypt.org");
  }

  #[cfg(windows)]
  #[test]
  fn windows_txt_reads_every_string_of_one_record() {
    use super::windows_push;
    use windows_sys::core::PSTR;

    let strings = [c"first", c"second", c"third"];
    let (_buffer, record) =
      windows_record(strings.len() * std::mem::size_of::<PSTR>());
    unsafe {
      (*record).wType = 16;
      let data = &raw mut (*record).Data.TXT;
      (*data).dwStringCount = strings.len() as u32;
      let base = (&raw mut (*data).pStringArray).cast::<PSTR>();
      for (index, text) in strings.iter().enumerate() {
        base.add(index).write(text.as_ptr().cast_mut().cast());
      }
    }
    let mut found = Typed::empty(Kind::Txt);
    windows_push(&mut found, unsafe { &*record }).expect("txt");
    assert_eq!(
      found,
      Typed::Txt(vec![vec![
        "first".to_string(),
        "second".to_string(),
        "third".to_string(),
      ]])
    );
  }

  #[cfg(windows)]
  #[test]
  fn windows_svcb_reads_alpn_port_and_ipv4() {
    use windows_sys::Win32::NetworkManagement::Dns::{
      DNS_SVCB_DATA, DNS_SVCB_PARAM, DNS_SVCB_PARAM_ALPN,
      DNS_SVCB_PARAM_ALPN_ID, DNS_SVCB_PARAM_IPV4,
    };

    let mut id = *b"h3";
    let alpn = DNS_SVCB_PARAM_ALPN {
      cIds: 1,
      rgIds: [DNS_SVCB_PARAM_ALPN_ID {
        cBytes: 2,
        pbId: id.as_mut_ptr(),
      }],
    };
    let hints = DNS_SVCB_PARAM_IPV4 {
      cIps: 1,
      rgIps: [u32::from_ne_bytes([127, 0, 0, 1])],
    };
    let mut unknown =
      windows_sys::Win32::NetworkManagement::Dns::DNS_SVCB_PARAM_UNKNOWN {
        cBytes: 1,
        pbSvcParamValue: [0xab],
      };
    let mut params: [DNS_SVCB_PARAM; 4] = unsafe { std::mem::zeroed() };
    params[0].wSvcParamKey = 1;
    params[0].Anonymous.pAlpn = (&raw const alpn).cast_mut();
    params[1].wSvcParamKey = 3;
    params[1].Anonymous.wPort = 443;
    params[2].wSvcParamKey = 4;
    params[2].Anonymous.pIpv4Hints = (&raw const hints).cast_mut();
    params[3].wSvcParamKey = 5;
    params[3].Anonymous.pUnknown = (&raw mut unknown).cast();
    let owner = c"h3.invalid";
    let target = c".";
    let (_buffer, record) = windows_record(0);
    unsafe {
      (*record).wType = 65;
      (*record).dwTtl = 30;
      (*record).pName = owner.as_ptr().cast_mut().cast();
      (*record).Data.SVCB = DNS_SVCB_DATA {
        wSvcPriority: 1,
        pszTargetName: target.as_ptr().cast_mut().cast(),
        cSvcParams: 4,
        pSvcParams: params.as_mut_ptr(),
      };
    }
    let binding = super::windows_binding(unsafe { &*record }).expect("svcb");
    assert_eq!(binding.priority, 1);
    assert_eq!(binding.target, "h3.invalid");
    assert_eq!(binding.ttl, 30);
    assert_eq!(
      binding.params,
      vec![
        ServiceParam::Alpn(vec!["h3".to_string()]),
        ServiceParam::Port(443),
        ServiceParam::Ipv4(vec![std::net::Ipv4Addr::LOCALHOST]),
        ServiceParam::Ech(vec![0xab]),
      ]
    );
  }
}
