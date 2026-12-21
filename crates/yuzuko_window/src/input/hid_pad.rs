//! Non-exclusive HID for one DualShock 4 or DualSense.
//!
//! gilrs already holds the pad. A second open uses a shared handle and never
//! blocks the event loop. Failure leaves that pad without motion samples.

use super::sense::Bus;

pub(crate) struct Device {
  inner: Imp,
  bus: Bus,
  seq: u8,
  can_write: bool,
}

impl Device {
  pub(crate) fn open(vendor: u16, product: u16, index: u32) -> Option<Self> {
    let opened = Imp::open(vendor, product, index)?;
    Some(Self {
      inner: opened.imp,
      bus: opened.bus,
      seq: 0,
      can_write: opened.can_write,
    })
  }

  pub(crate) fn poll_report(&mut self) -> Option<Vec<u8>> {
    self.inner.poll_report()
  }

  pub(crate) fn write_report(&mut self, bytes: &[u8]) -> bool {
    if !self.can_write || bytes.is_empty() {
      return false;
    }
    self.inner.write_report(bytes)
  }

  pub(crate) fn bus(&self) -> Bus {
    self.bus
  }

  pub(crate) fn next_seq(&mut self) -> u8 {
    let seq = self.seq;
    self.seq = self.seq.wrapping_add(1);
    seq
  }

  pub(crate) fn can_write(&self) -> bool {
    self.can_write
  }
}

struct Opened {
  imp: Imp,
  bus: Bus,
  can_write: bool,
}

#[cfg(target_os = "linux")]
struct Imp {
  file: std::fs::File,
}

#[cfg(target_os = "linux")]
impl Imp {
  fn open(vendor: u16, product: u16, index: u32) -> Option<Opened> {
    let mut found = list_hidraw(vendor, product)?;
    found.sort_by(|left, right| left.1.cmp(&right.1));
    let (bus, path) = found.into_iter().nth(index as usize)?;
    let (file, can_write) = open_hidraw(&path)?;
    Some(Opened {
      imp: Self { file },
      bus,
      can_write,
    })
  }

  fn poll_report(&mut self) -> Option<Vec<u8>> {
    read_latest(&mut self.file)
  }

  fn write_report(&mut self, bytes: &[u8]) -> bool {
    std::io::Write::write_all(&mut self.file, bytes).is_ok()
  }
}

#[cfg(target_os = "linux")]
fn list_hidraw(
  vendor: u16,
  product: u16,
) -> Option<Vec<(Bus, std::path::PathBuf)>> {
  let mut found = Vec::new();
  for entry in std::fs::read_dir("/sys/class/hidraw").ok()?.flatten() {
    let name = entry.file_name();
    let Ok(text) = std::fs::read_to_string(entry.path().join("device/uevent"))
    else {
      continue;
    };
    let Some((bus, id_vendor, id_product)) = hid_id(&text) else {
      continue;
    };
    if id_vendor == vendor && id_product == product {
      found.push((bus, std::path::PathBuf::from("/dev").join(name)));
    }
  }
  Some(found)
}

#[cfg(target_os = "linux")]
fn hid_id(text: &str) -> Option<(Bus, u16, u16)> {
  for line in text.lines() {
    let Some(rest) = line.strip_prefix("HID_ID=") else {
      continue;
    };
    let mut parts = rest.split(':');
    let bus = u32::from_str_radix(parts.next()?, 16).ok()?;
    let vendor = u16::from_str_radix(parts.next()?, 16).ok()?;
    let product = u16::from_str_radix(parts.next()?, 16).ok()?;
    let bus = if bus == 5 { Bus::Bluetooth } else { Bus::Usb };
    return Some((bus, vendor, product));
  }
  None
}

#[cfg(target_os = "linux")]
fn open_hidraw(path: &std::path::Path) -> Option<(std::fs::File, bool)> {
  use std::fs::OpenOptions;
  use std::os::unix::fs::OpenOptionsExt;
  // Linux `O_NONBLOCK`. A blocking read would stall the event loop.
  const NONBLOCK: i32 = 0x800;
  if let Ok(file) = OpenOptions::new()
    .read(true)
    .write(true)
    .custom_flags(NONBLOCK)
    .open(path)
  {
    return Some((file, true));
  }
  let file = OpenOptions::new()
    .read(true)
    .custom_flags(NONBLOCK)
    .open(path)
    .ok()?;
  Some((file, false))
}

#[cfg(target_os = "linux")]
fn read_latest(file: &mut std::fs::File) -> Option<Vec<u8>> {
  use std::io::ErrorKind;
  use std::io::Read;
  let mut latest = None;
  let mut buffer = [0u8; 128];
  for _ in 0..8 {
    match file.read(&mut buffer) {
      Ok(0) => break,
      Ok(size) => latest = Some(buffer[..size].to_vec()),
      Err(error) if error.kind() == ErrorKind::Interrupted => continue,
      Err(error) if error.kind() == ErrorKind::WouldBlock => break,
      Err(_) => break,
    }
  }
  latest
}

#[cfg(target_os = "macos")]
struct Imp {
  state: Box<Mac>,
}

#[cfg(target_os = "macos")]
struct Mac {
  manager: *mut std::ffi::c_void,
  device: *mut std::ffi::c_void,
  slot: Slot,
  scheduled: bool,
}

#[cfg(target_os = "macos")]
struct Slot {
  latest: std::sync::Mutex<Vec<u8>>,
  buffer: [u8; 128],
}

#[cfg(target_os = "macos")]
impl Imp {
  fn open(vendor: u16, product: u16, index: u32) -> Option<Opened> {
    mac::open(vendor, product, index)
  }

  fn poll_report(&mut self) -> Option<Vec<u8>> {
    let guard = self
      .state
      .slot
      .latest
      .lock()
      .unwrap_or_else(|error| error.into_inner());
    if guard.is_empty() {
      None
    } else {
      Some(guard.clone())
    }
  }

  fn write_report(&mut self, bytes: &[u8]) -> bool {
    mac::set_report(self.state.device, bytes)
  }
}

#[cfg(target_os = "macos")]
impl Drop for Mac {
  fn drop(&mut self) {
    mac::close(self);
  }
}

#[cfg(target_os = "macos")]
mod mac {
  use std::ffi::CStr;
  use std::ffi::c_char;
  use std::ffi::c_void;

  use super::super::sense::Bus;
  use super::Mac;
  use super::Opened;
  use super::Slot;

  const UTF8: u32 = 0x0800_0100;
  const NUMBER_I32: i32 = 3;

  #[link(name = "CoreFoundation", kind = "framework")]
  unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;

    fn CFRelease(value: *const c_void);
    fn CFRetain(value: *const c_void) -> *const c_void;
    fn CFStringCreateWithCString(
      allocator: *const c_void,
      string: *const c_char,
      encoding: u32,
    ) -> *const c_void;
    fn CFStringGetCString(
      string: *const c_void,
      buffer: *mut c_char,
      size: isize,
      encoding: u32,
    ) -> u8;
    fn CFNumberCreate(
      allocator: *const c_void,
      kind: i32,
      value: *const c_void,
    ) -> *const c_void;
    fn CFNumberGetValue(
      number: *const c_void,
      kind: isize,
      value: *mut c_void,
    ) -> u8;
    fn CFDictionaryCreate(
      allocator: *const c_void,
      keys: *const *const c_void,
      values: *const *const c_void,
      count: isize,
      key_callbacks: *const c_void,
      value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFSetGetCount(set: *const c_void) -> isize;
    fn CFSetGetValues(set: *const c_void, values: *mut *const c_void);
    fn CFRunLoopGetCurrent() -> *mut c_void;
  }

  #[link(name = "IOKit", kind = "framework")]
  unsafe extern "C" {
    fn IOHIDManagerCreate(
      allocator: *const c_void,
      options: u32,
    ) -> *mut c_void;
    fn IOHIDManagerSetDeviceMatching(
      manager: *mut c_void,
      matching: *const c_void,
    );
    fn IOHIDManagerCopyDevices(manager: *mut c_void) -> *const c_void;
    fn IOHIDManagerScheduleWithRunLoop(
      manager: *mut c_void,
      run_loop: *mut c_void,
      mode: *const c_void,
    );
    fn IOHIDManagerUnscheduleFromRunLoop(
      manager: *mut c_void,
      run_loop: *mut c_void,
      mode: *const c_void,
    );
    fn IOHIDDeviceOpen(device: *mut c_void, options: u32) -> i32;
    fn IOHIDDeviceClose(device: *mut c_void, options: u32) -> i32;
    fn IOHIDDeviceGetProperty(
      device: *mut c_void,
      key: *const c_void,
    ) -> *const c_void;
    fn IOHIDDeviceSetReport(
      device: *mut c_void,
      kind: u32,
      report_id: isize,
      report: *const u8,
      length: isize,
    ) -> i32;
    fn IOHIDDeviceRegisterInputReportCallback(
      device: *mut c_void,
      report: *mut u8,
      length: isize,
      callback: extern "C" fn(
        *mut c_void,
        i32,
        *mut c_void,
        u32,
        u32,
        *mut u8,
        isize,
      ),
      context: *mut c_void,
    );
  }

  struct Listed {
    location: i32,
    device: *mut c_void,
  }

  pub(super) fn open(vendor: u16, product: u16, index: u32) -> Option<Opened> {
    unsafe {
      let manager = IOHIDManagerCreate(std::ptr::null(), 0);
      if manager.is_null() {
        return None;
      }
      let matching = matching_dict(vendor, product);
      if matching.is_null() {
        CFRelease(manager);
        return None;
      }
      IOHIDManagerSetDeviceMatching(manager, matching);
      CFRelease(matching);
      let set = IOHIDManagerCopyDevices(manager);
      if set.is_null() {
        CFRelease(manager);
        return None;
      }
      let mut devices = devices_from_set(set);
      CFRelease(set);
      devices.sort_by_key(|item| item.location);
      if (index as usize) >= devices.len() {
        release_devices(&devices);
        CFRelease(manager);
        return None;
      }
      let chosen = devices.remove(index as usize);
      release_devices(&devices);
      if IOHIDDeviceOpen(chosen.device, 0) != 0 {
        CFRelease(chosen.device);
        CFRelease(manager);
        return None;
      }
      let bus = transport(chosen.device);
      let mut state = Box::new(Mac {
        manager,
        device: chosen.device,
        slot: Slot {
          latest: std::sync::Mutex::new(Vec::new()),
          buffer: [0; 128],
        },
        scheduled: false,
      });
      IOHIDDeviceRegisterInputReportCallback(
        state.device,
        state.slot.buffer.as_mut_ptr(),
        state.slot.buffer.len() as isize,
        on_report,
        &raw mut state.slot as *mut c_void,
      );
      let run_loop = CFRunLoopGetCurrent();
      if !run_loop.is_null() {
        IOHIDManagerScheduleWithRunLoop(
          state.manager,
          run_loop,
          kCFRunLoopDefaultMode,
        );
        state.scheduled = true;
      }
      Some(Opened {
        imp: super::Imp { state },
        bus,
        can_write: true,
      })
    }
  }

  pub(super) fn close(mac: &mut Mac) {
    unsafe {
      if mac.scheduled {
        let run_loop = CFRunLoopGetCurrent();
        if !run_loop.is_null() {
          IOHIDManagerUnscheduleFromRunLoop(
            mac.manager,
            run_loop,
            kCFRunLoopDefaultMode,
          );
        }
      }
      if !mac.device.is_null() {
        IOHIDDeviceClose(mac.device, 0);
        CFRelease(mac.device);
        mac.device = std::ptr::null_mut();
      }
      if !mac.manager.is_null() {
        CFRelease(mac.manager);
        mac.manager = std::ptr::null_mut();
      }
    }
  }

  pub(super) fn set_report(device: *mut c_void, bytes: &[u8]) -> bool {
    if device.is_null() || bytes.is_empty() {
      return false;
    }
    unsafe {
      IOHIDDeviceSetReport(
        device,
        1,
        isize::from(bytes[0]),
        bytes.as_ptr(),
        bytes.len() as isize,
      ) == 0
    }
  }

  extern "C" fn on_report(
    context: *mut c_void,
    _result: i32,
    _sender: *mut c_void,
    _kind: u32,
    _report_id: u32,
    report: *mut u8,
    length: isize,
  ) {
    if context.is_null() || report.is_null() || length <= 0 {
      return;
    }
    let slot = unsafe { &*(context as *const Slot) };
    let bytes = unsafe { std::slice::from_raw_parts(report, length as usize) };
    let Ok(mut latest) = slot.latest.try_lock() else {
      return;
    };
    latest.clear();
    latest.extend_from_slice(bytes);
  }

  fn matching_dict(vendor: u16, product: u16) -> *const c_void {
    unsafe {
      let vendor_key = cf_string(c"VendorID");
      let product_key = cf_string(c"ProductID");
      let vendor_num = cf_i32(i32::from(vendor));
      let product_num = cf_i32(i32::from(product));
      if vendor_key.is_null()
        || product_key.is_null()
        || vendor_num.is_null()
        || product_num.is_null()
      {
        release(vendor_key);
        release(product_key);
        release(vendor_num);
        release(product_num);
        return std::ptr::null();
      }
      let keys = [vendor_key, product_key];
      let values = [vendor_num, product_num];
      let dict = CFDictionaryCreate(
        std::ptr::null(),
        keys.as_ptr(),
        values.as_ptr(),
        2,
        &raw const kCFTypeDictionaryKeyCallBacks as *const c_void,
        &raw const kCFTypeDictionaryValueCallBacks as *const c_void,
      );
      release(vendor_key);
      release(product_key);
      release(vendor_num);
      release(product_num);
      dict
    }
  }

  fn devices_from_set(set: *const c_void) -> Vec<Listed> {
    unsafe {
      let count = CFSetGetCount(set);
      if count <= 0 {
        return Vec::new();
      }
      let mut values = vec![std::ptr::null(); count as usize];
      CFSetGetValues(set, values.as_mut_ptr());
      let mut listed = Vec::new();
      for value in values {
        if value.is_null() {
          continue;
        }
        let device = CFRetain(value) as *mut c_void;
        let location = number_property(device, c"LocationID").unwrap_or(0);
        listed.push(Listed { location, device });
      }
      listed
    }
  }

  fn number_property(device: *mut c_void, name: &CStr) -> Option<i32> {
    unsafe {
      let key = cf_string(name);
      if key.is_null() {
        return None;
      }
      let value = IOHIDDeviceGetProperty(device, key);
      release(key);
      if value.is_null() {
        return None;
      }
      let mut number = 0i32;
      let ok = CFNumberGetValue(
        value,
        NUMBER_I32 as isize,
        &raw mut number as *mut c_void,
      );
      if ok == 0 { None } else { Some(number) }
    }
  }

  fn transport(device: *mut c_void) -> Bus {
    unsafe {
      let key = cf_string(c"Transport");
      if key.is_null() {
        return Bus::Usb;
      }
      let value = IOHIDDeviceGetProperty(device, key);
      release(key);
      if value.is_null() {
        return Bus::Usb;
      }
      let mut buffer = [0u8; 64];
      let ok = CFStringGetCString(
        value,
        buffer.as_mut_ptr() as *mut c_char,
        buffer.len() as isize,
        UTF8,
      );
      if ok == 0 {
        return Bus::Usb;
      }
      let text = CStr::from_ptr(buffer.as_ptr() as *const c_char);
      if text
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("bluetooth")
      {
        Bus::Bluetooth
      } else {
        Bus::Usb
      }
    }
  }

  fn release_devices(devices: &[Listed]) {
    for device in devices {
      release(device.device);
    }
  }

  fn cf_string(text: &CStr) -> *const c_void {
    unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) }
  }

  fn cf_i32(value: i32) -> *const c_void {
    unsafe {
      CFNumberCreate(
        std::ptr::null(),
        NUMBER_I32,
        &raw const value as *const c_void,
      )
    }
  }

  fn release(value: *const c_void) {
    if !value.is_null() {
      unsafe { CFRelease(value) };
    }
  }
}

#[cfg(windows)]
struct Imp {
  state: Box<Win>,
}

#[cfg(windows)]
struct Win {
  handle: windows_sys::Win32::Foundation::HANDLE,
  overlapped: windows_sys::Win32::System::IO::OVERLAPPED,
  pending: bool,
  buffer: [u8; 128],
  synced: Option<Vec<u8>>,
}

#[cfg(windows)]
impl Imp {
  fn open(vendor: u16, product: u16, index: u32) -> Option<Opened> {
    win::open(vendor, product, index)
  }

  fn poll_report(&mut self) -> Option<Vec<u8>> {
    win::poll(&mut self.state)
  }

  fn write_report(&mut self, bytes: &[u8]) -> bool {
    win::write(&mut self.state, bytes)
  }
}

#[cfg(windows)]
impl Drop for Win {
  fn drop(&mut self) {
    win::close(self);
  }
}

#[cfg(windows)]
mod win {
  use std::ptr;

  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::DIGCF_DEVICEINTERFACE;
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::DIGCF_PRESENT;
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SP_DEVICE_INTERFACE_DATA;
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiDestroyDeviceInfoList;
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiEnumDeviceInterfaces;
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetClassDevsW;
  use windows_sys::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetDeviceInterfaceDetailW;
  use windows_sys::Win32::Devices::HumanInterfaceDevice::HIDD_ATTRIBUTES;
  use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetAttributes;
  use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_GetHidGuid;
  use windows_sys::Win32::Foundation::CloseHandle;
  use windows_sys::Win32::Foundation::ERROR_IO_INCOMPLETE;
  use windows_sys::Win32::Foundation::ERROR_IO_PENDING;
  use windows_sys::Win32::Foundation::GENERIC_READ;
  use windows_sys::Win32::Foundation::GENERIC_WRITE;
  use windows_sys::Win32::Foundation::GetLastError;
  use windows_sys::Win32::Foundation::HANDLE;
  use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
  use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
  use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
  use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_WRITE;
  use windows_sys::Win32::Storage::FileSystem::OPEN_EXISTING;
  use windows_sys::Win32::Storage::FileSystem::ReadFile;
  use windows_sys::Win32::Storage::FileSystem::WriteFile;
  use windows_sys::Win32::System::IO::CancelIo;
  use windows_sys::Win32::System::IO::GetOverlappedResult;
  use windows_sys::Win32::System::IO::OVERLAPPED;

  use super::super::sense::Bus;
  use super::Opened;
  use super::Win;

  struct Listed {
    bus: Bus,
    path: Vec<u16>,
  }

  pub(super) fn open(vendor: u16, product: u16, index: u32) -> Option<Opened> {
    let mut found = list(vendor, product);
    found.sort_by(|left, right| left.path.cmp(&right.path));
    let chosen = found.into_iter().nth(index as usize)?;
    let (handle, can_write) = open_path(&chosen.path)?;
    let mut state = Box::new(Win {
      handle,
      overlapped: OVERLAPPED::default(),
      pending: false,
      buffer: [0; 128],
      synced: None,
    });
    start_read(&mut state);
    Some(Opened {
      imp: super::Imp { state },
      bus: chosen.bus,
      can_write,
    })
  }

  pub(super) fn poll(win: &mut Win) -> Option<Vec<u8>> {
    if let Some(bytes) = win.synced.take() {
      start_read(win);
      return Some(bytes);
    }
    if win.pending {
      let mut size = 0u32;
      let ok = unsafe {
        GetOverlappedResult(win.handle, &win.overlapped, &mut size, 0)
      };
      if ok != 0 {
        win.pending = false;
        let bytes = win.buffer[..size as usize].to_vec();
        start_read(win);
        return Some(bytes);
      }
      let error = unsafe { GetLastError() };
      if error == ERROR_IO_INCOMPLETE {
        return None;
      }
      win.pending = false;
    }
    start_read(win);
    win.synced.take()
  }

  pub(super) fn write(win: &mut Win, bytes: &[u8]) -> bool {
    reap(win);
    let mut overlapped = OVERLAPPED::default();
    let mut written = 0u32;
    let ok = unsafe {
      WriteFile(
        win.handle,
        bytes.as_ptr(),
        bytes.len() as u32,
        &mut written,
        &mut overlapped,
      )
    };
    let wrote = if ok != 0 {
      true
    } else if unsafe { GetLastError() } == ERROR_IO_PENDING {
      let mut written = 0u32;
      unsafe {
        GetOverlappedResult(win.handle, &overlapped, &mut written, 1) != 0
      }
    } else {
      false
    };
    start_read(win);
    wrote
  }

  pub(super) fn close(win: &mut Win) {
    unsafe {
      if win.pending {
        CancelIo(win.handle);
        win.pending = false;
      }
      if !win.handle.is_null() && win.handle != INVALID_HANDLE_VALUE {
        CloseHandle(win.handle);
        win.handle = ptr::null_mut();
      }
    }
  }

  fn list(vendor: u16, product: u16) -> Vec<Listed> {
    unsafe {
      let mut class = windows_sys::core::GUID::from_u128(0);
      HidD_GetHidGuid(&mut class);
      let info = SetupDiGetClassDevsW(
        &class,
        ptr::null(),
        ptr::null_mut(),
        DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
      );
      if info == INVALID_HANDLE_VALUE as isize {
        return Vec::new();
      }
      let mut found = Vec::new();
      let mut index = 0u32;
      loop {
        let mut data = SP_DEVICE_INTERFACE_DATA {
          cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
          ..SP_DEVICE_INTERFACE_DATA::default()
        };
        if SetupDiEnumDeviceInterfaces(
          info,
          ptr::null(),
          &class,
          index,
          &mut data,
        ) == 0
        {
          break;
        }
        index += 1;
        let Some(path) = interface_path(info, &data) else {
          continue;
        };
        let Some((handle, _)) = open_path(&path) else {
          continue;
        };
        let matches = attributes_match(handle, vendor, product);
        CloseHandle(handle);
        if matches {
          found.push(Listed {
            bus: path_bus(&path),
            path,
          });
        }
      }
      SetupDiDestroyDeviceInfoList(info);
      found
    }
  }

  fn interface_path(
    info: isize,
    data: &SP_DEVICE_INTERFACE_DATA,
  ) -> Option<Vec<u16>> {
    unsafe {
      let mut required = 0u32;
      SetupDiGetDeviceInterfaceDetailW(
        info,
        data,
        ptr::null_mut(),
        0,
        &mut required,
        ptr::null_mut(),
      );
      if !(8..=4096).contains(&required) {
        return None;
      }
      let mut buffer = vec![0u8; required as usize];
      buffer[..4].copy_from_slice(&8u32.to_ne_bytes());
      if SetupDiGetDeviceInterfaceDetailW(
        info,
        data,
        buffer.as_mut_ptr() as *mut _,
        required,
        ptr::null_mut(),
        ptr::null_mut(),
      ) == 0
      {
        return None;
      }
      let mut path = Vec::new();
      let mut offset = 4;
      while offset + 1 < buffer.len() {
        let unit = u16::from_ne_bytes([buffer[offset], buffer[offset + 1]]);
        offset += 2;
        if unit == 0 {
          break;
        }
        path.push(unit);
      }
      if path.is_empty() {
        return None;
      }
      path.push(0);
      Some(path)
    }
  }

  fn open_path(path: &[u16]) -> Option<(HANDLE, bool)> {
    let shared = FILE_SHARE_READ | FILE_SHARE_WRITE;
    let handle = unsafe {
      windows_sys::Win32::Storage::FileSystem::CreateFileW(
        path.as_ptr(),
        GENERIC_READ | GENERIC_WRITE,
        shared,
        ptr::null(),
        OPEN_EXISTING,
        FILE_FLAG_OVERLAPPED,
        ptr::null_mut(),
      )
    };
    if handle != INVALID_HANDLE_VALUE {
      return Some((handle, true));
    }
    let handle = unsafe {
      windows_sys::Win32::Storage::FileSystem::CreateFileW(
        path.as_ptr(),
        GENERIC_READ,
        shared,
        ptr::null(),
        OPEN_EXISTING,
        FILE_FLAG_OVERLAPPED,
        ptr::null_mut(),
      )
    };
    if handle == INVALID_HANDLE_VALUE {
      None
    } else {
      Some((handle, false))
    }
  }

  fn attributes_match(handle: HANDLE, vendor: u16, product: u16) -> bool {
    unsafe {
      let mut attributes = HIDD_ATTRIBUTES {
        Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
        ..HIDD_ATTRIBUTES::default()
      };
      HidD_GetAttributes(handle, &mut attributes) != 0
        && attributes.VendorID == vendor
        && attributes.ProductID == product
    }
  }

  fn path_bus(path: &[u16]) -> Bus {
    let text = String::from_utf16_lossy(path).to_ascii_lowercase();
    if text.contains("bth") {
      Bus::Bluetooth
    } else {
      Bus::Usb
    }
  }

  fn start_read(win: &mut Win) {
    if win.pending {
      return;
    }
    win.overlapped = OVERLAPPED::default();
    let mut size = 0u32;
    let ok = unsafe {
      ReadFile(
        win.handle,
        win.buffer.as_mut_ptr(),
        win.buffer.len() as u32,
        &mut size,
        &mut win.overlapped,
      )
    };
    if ok != 0 {
      win.synced = Some(win.buffer[..size as usize].to_vec());
      return;
    }
    if unsafe { GetLastError() } == ERROR_IO_PENDING {
      win.pending = true;
    }
  }

  fn reap(win: &mut Win) {
    if !win.pending {
      win.synced = None;
      return;
    }
    unsafe {
      CancelIo(win.handle);
      let mut size = 0u32;
      GetOverlappedResult(win.handle, &win.overlapped, &mut size, 1);
    }
    win.pending = false;
    win.synced = None;
  }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
struct Imp;

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
impl Imp {
  fn open(_vendor: u16, _product: u16, _index: u32) -> Option<Opened> {
    None
  }

  fn poll_report(&mut self) -> Option<Vec<u8>> {
    None
  }

  fn write_report(&mut self, _bytes: &[u8]) -> bool {
    false
  }
}
