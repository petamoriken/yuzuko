//! AppKit `NSAlert` dialogs for one window.

pub(super) fn parent(
  id: u64,
) -> Result<Option<objc2::rc::Retained<objc2_app_kit::NSWindow>>, String> {
  use objc2::rc::Retained;
  use objc2_app_kit::NSView;
  use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
  let view = crate::native::with_window(id, |window| {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
      RawWindowHandle::AppKit(appkit) => {
        Some(appkit.ns_view.as_ptr() as *mut NSView)
      }
      _ => None,
    }
  })
  .ok_or_else(|| "This window has no dialog.".to_string())?;
  let Some(view) = view else {
    return Err("This window has no dialog.".to_string());
  };
  let view = unsafe { Retained::retain(view) }
    .ok_or_else(|| "This window has no dialog.".to_string())?;
  Ok(view.window())
}

pub(super) fn present(
  parent: Option<&objc2_app_kit::NSWindow>,
  title: &str,
  message: &str,
  dialog: super::Dialog<'_>,
) -> Result<super::Answer, String> {
  use objc2::MainThreadMarker;
  use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSTextField, NSWindow,
  };
  use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
  let Some(mtm) = MainThreadMarker::new() else {
    return Err("Dialogs run on the main thread.".to_string());
  };
  let _ = parent;
  let alert = NSAlert::new(mtm);
  let labels = super::labels::current();
  alert.setMessageText(&NSString::from_str(message));
  alert.addButtonWithTitle(&NSString::from_str(&labels.ok));
  let field = match dialog {
    super::Dialog::Alert => None,
    super::Dialog::Confirm => {
      alert.addButtonWithTitle(&NSString::from_str(&labels.cancel));
      None
    }
    super::Dialog::Prompt(default_value) => {
      alert.addButtonWithTitle(&NSString::from_str(&labels.cancel));
      let field = NSTextField::textFieldWithString(
        &NSString::from_str(default_value),
        mtm,
      );
      field.setFrame(NSRect {
        origin: NSPoint { x: 0.0, y: 0.0 },
        size: NSSize {
          width: 260.0,
          height: 24.0,
        },
      });
      alert.setAccessoryView(Some(&field));
      Some(field)
    }
  };
  alert.layout();
  let panel: objc2::rc::Retained<NSWindow> = alert.window();
  panel.setTitle(&NSString::from_str(title));
  let response = alert.runModal();
  if response != NSAlertFirstButtonReturn {
    return Ok(super::Answer::Cancel);
  }
  if let Some(field) = field {
    let value: objc2::rc::Retained<NSString> =
      unsafe { objc2::msg_send![&*field, stringValue] };
    return Ok(super::Answer::Text(value.to_string()));
  }
  Ok(super::Answer::Ok)
}

pub(super) fn pick(title: &str, picker: super::Picker, done: super::Done) {
  use objc2::ClassType;
  use objc2::MainThreadMarker;
  use objc2_app_kit::{NSOpenPanel, NSSavePanel};
  let Some(mtm) = MainThreadMarker::new() else {
    return done(Err("Dialogs run on the main thread.".to_string()));
  };
  let (multiple, filters, directories) = match picker {
    super::Picker::Open { multiple, filters } => (multiple, filters, false),
    super::Picker::Directory => (false, Vec::new(), true),
    super::Picker::Save { suggested, filters } => {
      let panel = NSSavePanel::savePanel(mtm);
      configure_panel(&panel, title, suggested.as_deref(), &filters);
      let chosen = panel.clone();
      return begin(&panel, done, move || {
        let path = chosen.URL().and_then(|url| url.path());
        path
          .map(|path| {
            vec![crate::util::absolute_path(std::path::PathBuf::from(
              path.to_string(),
            ))]
          })
          .into_iter()
          .flatten()
          .collect()
      });
    }
  };
  let panel = NSOpenPanel::openPanel(mtm);
  panel.setCanChooseFiles(!directories);
  panel.setCanChooseDirectories(directories);
  panel.setAllowsMultipleSelection(multiple);
  let save = panel.as_super();
  if directories {
    save.setCanCreateDirectories(true);
  }
  configure_panel(save, title, None, &filters);
  let chosen = panel.clone();
  begin(save, done, move || {
    let urls = chosen.URLs();
    let mut paths = Vec::new();
    for index in 0..urls.count() {
      let url = urls.objectAtIndex(index);
      let Some(path) = url.path() else {
        continue;
      };
      paths.push(crate::util::absolute_path(std::path::PathBuf::from(
        path.to_string(),
      )));
    }
    paths
  });
}

/// Shows `panel` without a modal loop. The winit loop runs its events, and the
/// handler answers `done`.
fn begin(
  panel: &objc2_app_kit::NSSavePanel,
  done: super::Done,
  paths: impl Fn() -> Vec<String> + 'static,
) {
  use objc2_app_kit::{NSModalResponse, NSModalResponseOK};
  let done = std::cell::RefCell::new(Some(done));
  let handler = block2::RcBlock::new(move |response: NSModalResponse| {
    let Some(done) = done.borrow_mut().take() else {
      return;
    };
    done(if response < 0 {
      Err("The file dialog failed.".to_string())
    } else if response != NSModalResponseOK {
      Ok(None)
    } else {
      Ok(Some(paths()).filter(|paths| !paths.is_empty()))
    });
  });
  panel.beginWithCompletionHandler(&handler);
}

fn configure_panel(
  panel: &objc2_app_kit::NSSavePanel,
  title: &str,
  suggested: Option<&str>,
  filters: &[super::FileFilter],
) {
  use objc2_foundation::NSString;
  panel.setTitle(Some(&NSString::from_str(title)));
  if let Some(name) = suggested {
    panel.setNameFieldStringValue(&NSString::from_str(name));
  }
  apply_extensions(panel, filters);
}

/// AppKit has one allowed-type list. Names are not shown. `*` allows every file.
#[allow(deprecated)]
fn apply_extensions(
  panel: &objc2_app_kit::NSSavePanel,
  filters: &[super::FileFilter],
) {
  use objc2_foundation::{NSArray, NSString};
  if filters.is_empty() || filters.iter().any(|filter| filter.all) {
    return;
  }
  let mut names = Vec::new();
  for filter in filters {
    for extension in &filter.extensions {
      if !names.iter().any(|known: &String| known == extension) {
        names.push(extension.clone());
      }
    }
  }
  if names.is_empty() {
    return;
  }
  let strings: Vec<_> =
    names.iter().map(|name| NSString::from_str(name)).collect();
  let refs: Vec<&NSString> = strings.iter().map(|item| item.as_ref()).collect();
  let array = NSArray::from_slice(&refs);
  panel.setAllowedFileTypes(Some(&array));
}
