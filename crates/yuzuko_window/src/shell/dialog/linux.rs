//! GTK dialogs for one window.

pub(super) fn present(
  title: &str,
  message: &str,
  dialog: super::Dialog<'_>,
) -> Result<super::Answer, String> {
  use gtk::prelude::*;
  crate::shell::gtk_loop::ready()?;
  let labels = super::labels::current();
  match dialog {
    super::Dialog::Alert => {
      let alert = message_dialog(title, message);
      alert.add_button(
        &super::labels::gtk_label(&labels.ok),
        gtk::ResponseType::Ok,
      );
      alert.set_default_response(gtk::ResponseType::Ok);
      alert.show_all();
      alert.run();
      dismiss(&alert);
      Ok(super::Answer::Ok)
    }
    super::Dialog::Confirm => {
      let alert = message_dialog(title, message);
      alert.add_button(
        &super::labels::gtk_label(&labels.cancel),
        gtk::ResponseType::Cancel,
      );
      alert.add_button(
        &super::labels::gtk_label(&labels.ok),
        gtk::ResponseType::Ok,
      );
      alert.set_default_response(gtk::ResponseType::Ok);
      alert.show_all();
      let response = alert.run();
      dismiss(&alert);
      if response == gtk::ResponseType::Ok {
        Ok(super::Answer::Ok)
      } else {
        Ok(super::Answer::Cancel)
      }
    }
    super::Dialog::Prompt(default_value) => {
      let cancel = super::labels::gtk_label(&labels.cancel);
      let ok = super::labels::gtk_label(&labels.ok);
      let alert = gtk::Dialog::with_buttons(
        Some(title),
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        &[
          (cancel.as_str(), gtk::ResponseType::Cancel),
          (ok.as_str(), gtk::ResponseType::Ok),
        ],
      );
      let label = gtk::Label::new(Some(message));
      let entry = gtk::Entry::new();
      entry.set_text(default_value);
      let content = alert.content_area();
      content.add(&label);
      content.add(&entry);
      alert.set_default_response(gtk::ResponseType::Ok);
      alert.show_all();
      let response = alert.run();
      let text = entry.text().to_string();
      dismiss(&alert);
      if response == gtk::ResponseType::Ok {
        Ok(super::Answer::Text(text))
      } else {
        Ok(super::Answer::Cancel)
      }
    }
  }
}

fn message_dialog(title: &str, message: &str) -> gtk::MessageDialog {
  gtk::MessageDialog::builder()
    .modal(true)
    .buttons(gtk::ButtonsType::None)
    .text(message)
    .title(title)
    .build()
}

pub(super) fn pick(title: &str, picker: super::Picker, done: super::Done) {
  let (save, multiple, suggested, filters, directory) = match picker {
    super::Picker::Open { multiple, filters } => {
      (false, multiple, None, filters, false)
    }
    super::Picker::Save { suggested, filters } => {
      (true, false, suggested, filters, false)
    }
    super::Picker::Directory => (false, false, None, Vec::new(), true),
  };
  choose(
    title,
    save,
    multiple,
    suggested.as_deref(),
    &filters,
    directory,
    done,
  );
}

/// GTK 3 file chooser. It is not parented to the winit window, same as alert.
fn choose(
  title: &str,
  save: bool,
  multiple: bool,
  suggested: Option<&str>,
  filters: &[super::FileFilter],
  directory: bool,
  done: super::Done,
) {
  use gtk::prelude::*;
  if let Err(error) = crate::shell::gtk_loop::ready() {
    return done(Err(error));
  }
  let action = if directory {
    gtk::FileChooserAction::SelectFolder
  } else if save {
    gtk::FileChooserAction::Save
  } else {
    gtk::FileChooserAction::Open
  };
  let labels = super::labels::current();
  let accept = if directory {
    labels.select.as_str()
  } else if save {
    labels.save.as_str()
  } else {
    labels.open.as_str()
  };
  let dialog = gtk::FileChooserDialog::builder()
    .title(title)
    .action(action)
    .modal(true)
    .build();
  dialog.add_button(
    &super::labels::gtk_label(&labels.cancel),
    gtk::ResponseType::Cancel,
  );
  dialog
    .add_button(&super::labels::gtk_label(accept), gtk::ResponseType::Accept);
  dialog.set_default_response(gtk::ResponseType::Accept);
  if multiple {
    dialog.set_select_multiple(true);
  }
  if save {
    dialog.set_do_overwrite_confirmation(true);
    if let Some(name) = suggested {
      dialog.set_current_name(name);
    }
  }
  add_filters(&dialog, filters);
  // The window pump runs GTK's events, so the answer arrives as a signal.
  let done = std::cell::RefCell::new(Some(done));
  dialog.connect_response(move |dialog, response| {
    let Some(done) = done.borrow_mut().take() else {
      return;
    };
    let paths = if response == gtk::ResponseType::Accept {
      let picked = if multiple {
        dialog.filenames()
      } else {
        dialog.filename().into_iter().collect::<Vec<_>>()
      };
      let paths: Vec<String> =
        picked.into_iter().map(crate::util::absolute_path).collect();
      if paths.is_empty() { None } else { Some(paths) }
    } else {
      None
    };
    dismiss(dialog);
    done(Ok(paths));
  });
  dialog.show_all();
}

/// GTK keeps a hidden toplevel alive. `close` would emit another delete response.
fn dismiss(widget: &impl gtk::prelude::WidgetExtManual) {
  // SAFETY: callers copy the answer first and do not use the widget again.
  unsafe { widget.destroy() }
}

fn add_filters(dialog: &gtk::FileChooserDialog, filters: &[super::FileFilter]) {
  use gtk::prelude::*;
  if filters.is_empty() {
    return;
  }
  for filter in filters {
    let native = gtk::FileFilter::new();
    native.set_name(Some(&filter.name));
    if filter.all {
      native.add_pattern("*");
    } else {
      for extension in &filter.extensions {
        native.add_pattern(&format!("*.{extension}"));
      }
    }
    dialog.add_filter(native);
  }
}
