//! Win32 dialogs for one window.

pub(super) fn parent(
  id: u64,
) -> Result<windows_sys::Win32::Foundation::HWND, String> {
  use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
  crate::native::with_window(id, |window| {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
      RawWindowHandle::Win32(win) => Some(win.hwnd.get() as _),
      _ => None,
    }
  })
  .flatten()
  .ok_or_else(|| "This window has no dialog.".to_string())
}

pub(super) fn present(
  parent: windows_sys::Win32::Foundation::HWND,
  title: &str,
  message: &str,
  dialog: super::Dialog<'_>,
) -> Result<super::Answer, String> {
  use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDOK, MB_OK, MB_OKCANCEL, MessageBoxW,
  };
  let caption = wide(title);
  let text = wide(message);
  match dialog {
    super::Dialog::Alert => {
      unsafe {
        MessageBoxW(parent, text.as_ptr(), caption.as_ptr(), MB_OK);
      }
      Ok(super::Answer::Ok)
    }
    super::Dialog::Confirm => {
      let code = unsafe {
        MessageBoxW(parent, text.as_ptr(), caption.as_ptr(), MB_OKCANCEL)
      };
      if code == IDOK {
        Ok(super::Answer::Ok)
      } else {
        Ok(super::Answer::Cancel)
      }
    }
    super::Dialog::Prompt(default_value) => {
      prompt(parent, title, message, default_value)
    }
  }
}

fn wide(text: &str) -> Vec<u16> {
  text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Width of `text` in the stock dialog font. The prompt treats this as a
/// 96-DPI width and scales the button. A failed measurement returns 0, and
/// the button then uses its 86-pixel minimum.
fn text_width(text: &str) -> i32 {
  use windows_sys::Win32::Foundation::SIZE;
  use windows_sys::Win32::Graphics::Gdi::{
    DEFAULT_GUI_FONT, GetDC, GetStockObject, GetTextExtentPoint32W, ReleaseDC,
    SelectObject,
  };
  let units: Vec<u16> = text.encode_utf16().collect();
  if units.is_empty() || units.len() > i32::MAX as usize {
    return 0;
  }
  unsafe {
    let dc = GetDC(std::ptr::null_mut());
    if dc.is_null() {
      return 0;
    }
    let font = GetStockObject(DEFAULT_GUI_FONT);
    let previous = SelectObject(dc, font);
    let mut size = SIZE::default();
    let measured =
      GetTextExtentPoint32W(dc, units.as_ptr(), units.len() as i32, &mut size);
    if !previous.is_null() {
      SelectObject(dc, previous);
    }
    ReleaseDC(std::ptr::null_mut(), dc);
    if measured == 0 { 0 } else { size.cx }
  }
}

/// The `prompt` window class. Its accept and cancel buttons use the dialog
/// IDs `IDOK` and `IDCANCEL`, so `IsDialogMessageW` maps Enter and Esc onto
/// them. The titles come from `Yuzuko.setDialogLabels`.
const PROMPT_CLASS: &str = "YuzukoPrompt";

fn prompt(
  parent: windows_sys::Win32::Foundation::HWND,
  title: &str,
  message: &str,
  default_value: &str,
) -> Result<super::Answer, String> {
  use std::sync::Once;
  use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
  use windows_sys::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, DEFAULT_GUI_FONT, GetStockObject,
  };
  use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
  use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
  use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, SetFocus,
  };
  use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CREATESTRUCTW,
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    ES_AUTOHSCROLL, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW,
    GetWindowRect, HMENU, IDCANCEL, IDOK, IsDialogMessageW, MSG,
    RegisterClassW, SW_SHOW, SendMessageW, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_SETFONT, WNDCLASSW,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_DLGMODALFRAME, WS_OVERLAPPED,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
  };
  const EDIT: isize = 101;
  const EM_SETSEL: u32 = 0x00b1;
  /// Client height in 96-DPI pixels. The width comes from the label row.
  const HEIGHT: i32 = 134;
  struct State {
    parent: HWND,
    edit: HWND,
    ok: bool,
    text: String,
    done: bool,
    default_value: String,
    message: String,
    scale: f64,
    buttons: super::labels::PromptButtons,
    ok_label: String,
    cancel_label: String,
  }
  fn finish(hwnd: HWND, state: &mut State, ok: bool) {
    if ok {
      state.text = edit_text(state.edit);
    }
    state.ok = ok;
    state.done = true;
    // Enable the owner before the dialog goes away so activation returns to
    // it instead of another application's window.
    unsafe {
      EnableWindow(state.parent, 1);
      DestroyWindow(hwnd);
    }
  }
  unsafe extern "system" fn proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> LRESULT {
    if msg == WM_CREATE {
      let created = lparam as *const CREATESTRUCTW;
      let state = unsafe { (*created).lpCreateParams as *mut State };
      unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as _) };
      let state = unsafe { &mut *state };
      let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
      let font = unsafe { GetStockObject(DEFAULT_GUI_FONT) };
      let content_w = state.buttons.width - 24;
      let ok_label = state.ok_label.clone();
      let cancel_label = state.cancel_label.clone();
      let ok_x = state.buttons.ok_x;
      let ok_w = state.buttons.ok_width;
      let cancel_x = state.buttons.cancel_x;
      let cancel_w = state.buttons.cancel_width;
      let px = |value: i32| (f64::from(value) * state.scale).round() as i32;
      let child = |class: &str,
                   text: &str,
                   style: u32,
                   rect: (i32, i32, i32, i32),
                   id: isize| {
        let class = wide(class);
        let text = wide(text);
        let control = unsafe {
          CreateWindowExW(
            0,
            class.as_ptr(),
            text.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            px(rect.0),
            px(rect.1),
            px(rect.2),
            px(rect.3),
            hwnd,
            id as HMENU,
            instance,
            std::ptr::null_mut(),
          )
        };
        unsafe { SendMessageW(control, WM_SETFONT, font as WPARAM, 1) };
        control
      };
      child("STATIC", &state.message, 0, (12, 12, content_w, 40), 0);
      state.edit = child(
        "EDIT",
        &state.default_value,
        WS_BORDER | WS_TABSTOP | ES_AUTOHSCROLL as u32,
        (12, 56, content_w, 24),
        EDIT,
      );
      child(
        "BUTTON",
        &ok_label,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        (ok_x, 96, ok_w, 26),
        IDOK as isize,
      );
      child(
        "BUTTON",
        &cancel_label,
        WS_TABSTOP | BS_PUSHBUTTON as u32,
        (cancel_x, 96, cancel_w, 26),
        IDCANCEL as isize,
      );
      return 0;
    }
    let state = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut State;
    if state.is_null() {
      return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let state = unsafe { &mut *state };
    match msg {
      WM_COMMAND => {
        let id = (wparam & 0xffff) as i32;
        if id == IDOK {
          finish(hwnd, state, true);
        } else if id == IDCANCEL {
          finish(hwnd, state, false);
        }
        0
      }
      WM_CLOSE => {
        finish(hwnd, state, false);
        0
      }
      _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
  }
  static REGISTER: Once = Once::new();
  REGISTER.call_once(|| {
    let class_name = wide(PROMPT_CLASS);
    let class = WNDCLASSW {
      lpfnWndProc: Some(proc),
      hInstance: unsafe { GetModuleHandleW(std::ptr::null()) },
      lpszClassName: class_name.as_ptr(),
      hbrBackground: (COLOR_BTNFACE + 1) as usize as _,
      ..unsafe { std::mem::zeroed() }
    };
    // RegisterClassW copies the name, so the buffer can drop afterward.
    unsafe { RegisterClassW(&class) };
  });
  let dpi = unsafe { GetDpiForWindow(parent) };
  let scale = if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 };
  let labels = super::labels::current();
  let ok_label = super::labels::win_label(&labels.ok);
  let cancel_label = super::labels::win_label(&labels.cancel);
  let buttons = super::labels::prompt_button_row(
    text_width(&labels.ok),
    text_width(&labels.cancel),
  );
  let client_width = buttons.width;
  // The window procedure writes this state through the pointer it gets at
  // creation, so the loop below reads it through the same pointer.
  let state = Box::into_raw(Box::new(State {
    parent,
    edit: std::ptr::null_mut(),
    ok: false,
    text: String::new(),
    done: false,
    default_value: default_value.to_string(),
    message: message.to_string(),
    scale,
    buttons,
    ok_label,
    cancel_label,
  }));
  let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
  let mut frame = RECT {
    left: 0,
    top: 0,
    right: (f64::from(client_width) * scale).round() as i32,
    bottom: (f64::from(HEIGHT) * scale).round() as i32,
  };
  unsafe { AdjustWindowRectEx(&mut frame, style, 0, WS_EX_DLGMODALFRAME) };
  let width = frame.right - frame.left;
  let height = frame.bottom - frame.top;
  let mut owner = RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
  };
  unsafe { GetWindowRect(parent, &mut owner) };
  let x = owner.left + (owner.right - owner.left - width) / 2;
  let y = owner.top + (owner.bottom - owner.top - height) / 2;
  let caption = wide(title);
  let class_name = wide(PROMPT_CLASS);
  unsafe { EnableWindow(parent, 0) };
  let hwnd = unsafe {
    CreateWindowExW(
      WS_EX_DLGMODALFRAME,
      class_name.as_ptr(),
      caption.as_ptr(),
      style,
      x,
      y,
      width,
      height,
      parent,
      std::ptr::null_mut(),
      GetModuleHandleW(std::ptr::null()),
      state.cast(),
    )
  };
  if hwnd.is_null() {
    unsafe {
      EnableWindow(parent, 1);
      drop(Box::from_raw(state));
    }
    return Err("This window has no dialog.".to_string());
  }
  unsafe {
    ShowWindow(hwnd, SW_SHOW);
    SetFocus((*state).edit);
    SendMessageW((*state).edit, EM_SETSEL, 0, -1);
  }
  loop {
    // `DispatchMessageW` runs the window procedure, which sets `done`.
    if unsafe { (*state).done } {
      break;
    }
    let mut message = unsafe { std::mem::zeroed::<MSG>() };
    let code = unsafe { GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) };
    if code == 0 || code == -1 {
      break;
    }
    // Tab moves focus, Enter presses OK, and Esc presses Cancel.
    if unsafe { IsDialogMessageW(hwnd, &message) } != 0 {
      continue;
    }
    unsafe {
      TranslateMessage(&message);
      DispatchMessageW(&message);
    }
  }
  if !unsafe { (*state).done } {
    unsafe {
      EnableWindow(parent, 1);
      DestroyWindow(hwnd);
    }
  }
  // The window is destroyed, so its procedure no longer holds the pointer.
  let state = unsafe { Box::from_raw(state) };
  if state.ok {
    Ok(super::Answer::Text(state.text))
  } else {
    Ok(super::Answer::Cancel)
  }
}

fn edit_text(edit: windows_sys::Win32::Foundation::HWND) -> String {
  use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowTextLengthW, GetWindowTextW,
  };
  let length = unsafe { GetWindowTextLengthW(edit) };
  if length <= 0 {
    return String::new();
  }
  let mut buffer = vec![0u16; length as usize + 1];
  let written =
    unsafe { GetWindowTextW(edit, buffer.as_mut_ptr(), buffer.len() as i32) };
  if written <= 0 {
    return String::new();
  }
  String::from_utf16_lossy(&buffer[..written as usize])
}

/// Shows the dialog on its own thread, so the owner's thread keeps running.
pub(super) fn pick(
  parent: windows_sys::Win32::Foundation::HWND,
  title: String,
  picker: super::Picker,
  done: super::Done,
) {
  use windows_sys::Win32::System::Ole::{OleInitialize, OleUninitialize};
  let owner = parent as isize;
  // A thread that does not start drops `done`, which answers the call.
  let _ = std::thread::Builder::new()
    .name("yuzuko-dialog".to_string())
    .spawn(move || {
      let owner = owner as windows_sys::Win32::Foundation::HWND;
      // The folder browser and shell extensions need OLE on this thread.
      let initialized = unsafe { OleInitialize(std::ptr::null()) } >= 0;
      let picked = match picker {
        super::Picker::Open { multiple, filters } => {
          common_dialog(owner, &title, None, &filters, true, multiple)
        }
        super::Picker::Save { suggested, filters } => common_dialog(
          owner,
          &title,
          suggested.as_deref(),
          &filters,
          false,
          false,
        ),
        super::Picker::Directory => browse_folder(owner, &title),
      };
      if initialized {
        unsafe { OleUninitialize() };
      }
      done(picked);
    });
}

fn common_dialog(
  parent: windows_sys::Win32::Foundation::HWND,
  title: &str,
  suggested: Option<&str>,
  filters: &[super::FileFilter],
  open: bool,
  multiple: bool,
) -> Result<Option<Vec<String>>, String> {
  use std::mem::size_of;
  use windows_sys::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW,
    OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
  };
  let filter = filter_units(filters);
  let caption = wide(title);
  let mut buffer = vec![0u16; 32768];
  if let Some(name) = suggested {
    let units: Vec<u16> = name.encode_utf16().collect();
    let count = units.len().min(buffer.len().saturating_sub(1));
    buffer[..count].copy_from_slice(&units[..count]);
  }
  let mut flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
  if open {
    flags |= OFN_FILEMUSTEXIST;
    if multiple {
      flags |= OFN_ALLOWMULTISELECT;
    }
  } else {
    flags |= OFN_OVERWRITEPROMPT;
  }
  let mut dialog = OPENFILENAMEW {
    lStructSize: size_of::<OPENFILENAMEW>() as u32,
    hwndOwner: parent,
    lpstrFilter: filter.as_ptr(),
    lpstrFile: buffer.as_mut_ptr(),
    nMaxFile: buffer.len() as u32,
    lpstrTitle: caption.as_ptr(),
    Flags: flags,
    ..OPENFILENAMEW::default()
  };
  let accepted = unsafe {
    if open {
      GetOpenFileNameW(&mut dialog)
    } else {
      GetSaveFileNameW(&mut dialog)
    }
  };
  if accepted == 0 {
    let code = unsafe { CommDlgExtendedError() };
    if code == 0 {
      return Ok(None);
    }
    return Err(format!("The file dialog failed ({code})."));
  }
  let paths: Vec<String> = chosen_paths(&buffer, multiple)
    .into_iter()
    .map(crate::util::absolute_path)
    .collect();
  if paths.is_empty() {
    Ok(None)
  } else {
    Ok(Some(paths))
  }
}

/// `name\0*.ext;*.ext\0` pairs, ended by an extra NUL. `*` is its own pair.
fn filter_units(filters: &[super::FileFilter]) -> Vec<u16> {
  let mut buffer = Vec::new();
  let push = |buffer: &mut Vec<u16>, text: &str| {
    buffer.extend(text.encode_utf16());
    buffer.push(0);
  };
  if filters.is_empty() {
    push(&mut buffer, "All files");
    push(&mut buffer, "*.*");
  } else {
    for filter in filters {
      push(&mut buffer, &filter.name);
      let pattern = if filter.all {
        "*.*".to_string()
      } else {
        filter
          .extensions
          .iter()
          .map(|extension| format!("*.{extension}"))
          .collect::<Vec<_>>()
          .join(";")
      };
      push(&mut buffer, &pattern);
    }
  }
  buffer.push(0);
  buffer
}

/// Explorer multi-select is `directory\0file\0file\0\0`. One file is one path.
fn chosen_paths(buffer: &[u16], multiple: bool) -> Vec<std::path::PathBuf> {
  let mut parts = Vec::new();
  let mut start = 0usize;
  for (index, unit) in buffer.iter().enumerate() {
    if *unit != 0 {
      continue;
    }
    if index == start {
      break;
    }
    parts.push(String::from_utf16_lossy(&buffer[start..index]));
    start = index + 1;
  }
  if parts.is_empty() {
    return Vec::new();
  }
  if !multiple || parts.len() == 1 {
    return vec![std::path::PathBuf::from(parts.remove(0))];
  }
  let directory = parts.remove(0);
  parts
    .into_iter()
    .map(|name| std::path::PathBuf::from(&directory).join(name))
    .collect()
}

fn browse_folder(
  parent: windows_sys::Win32::Foundation::HWND,
  title: &str,
) -> Result<Option<Vec<String>>, String> {
  use windows_sys::Win32::Foundation::{HWND, LPARAM};
  use windows_sys::Win32::UI::Shell::{
    BFFM_INITIALIZED, BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
    BROWSEINFOW, GPFIDL_DEFAULT, ILFree, SHBrowseForFolderW,
    SHGetPathFromIDListEx,
  };
  use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW;

  /// `lpszTitle` is the instruction above the tree. This sets the caption.
  unsafe extern "system" fn browse_caption(
    hwnd: HWND,
    message: u32,
    _param: LPARAM,
    data: LPARAM,
  ) -> i32 {
    if message == BFFM_INITIALIZED && data != 0 {
      unsafe {
        SetWindowTextW(hwnd, data as *const u16);
      }
    }
    0
  }

  let caption = wide(title);
  let info = BROWSEINFOW {
    hwndOwner: parent,
    lpszTitle: caption.as_ptr(),
    ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
    lpfn: Some(browse_caption),
    lParam: caption.as_ptr() as LPARAM,
    ..BROWSEINFOW::default()
  };
  // `BIF_NEWDIALOGSTYLE` needs OLE on this thread.
  let pidl = unsafe { SHBrowseForFolderW(&info) };
  if pidl.is_null() {
    return Ok(None);
  }
  let mut buffer = vec![0u16; 32768];
  let ok = unsafe {
    SHGetPathFromIDListEx(
      pidl,
      buffer.as_mut_ptr(),
      buffer.len() as u32,
      GPFIDL_DEFAULT,
    )
  };
  unsafe { ILFree(pidl) };
  if ok == 0 {
    return Err("The file dialog failed.".to_string());
  }
  let end = buffer
    .iter()
    .position(|unit| *unit == 0)
    .unwrap_or(buffer.len());
  if end == 0 {
    return Ok(None);
  }
  let path = String::from_utf16_lossy(&buffer[..end]);
  Ok(Some(vec![crate::util::absolute_path(
    std::path::PathBuf::from(path),
  )]))
}
