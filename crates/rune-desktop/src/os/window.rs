//! The window itself: its caption controls, its focus, and the one native
//! dialog the app uses.

use std::path::PathBuf;

use rune::{FileDialogOptions, Tx};

use super::Category;
use crate::state::AppState;
use crate::strings::os as copy;
use crate::update::{self, update};

/// What a caption button asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Minimize,
    /// Maximize, or restore when already maximized.
    ToggleMaximize,
    Close,
}

/// Act on a caption button.
pub fn control(app: &mut AppState, tx: &mut Tx, control: Control) {
    app.os.log.write(Category::Window, &format!("{control:?}"));
    match control {
        Control::Minimize => tx.minimize(),
        Control::ToggleMaximize => tx.toggle_maximized(),
        Control::Close => tx.close_window(),
    }
}

/// The window gained or lost keyboard focus.
///
/// Daemon events are not replayed, so anything that changed while the
/// window was away is picked up by re-reading when it comes back.
pub fn focus_changed(app: &mut AppState, focused: bool) {
    if app.os.window_focused == focused {
        return;
    }
    app.os.window_focused = focused;
    if focused {
        // Not just `Refresh`: screens keep their own data current from
        // events too (an open chat), and re-read it on a resync.
        update(app, update::Msg::Resync);
    }
}

/// How a folder picker ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderChoice {
    Picked(PathBuf),
    Cancelled,
}

/// Show the operating system's folder picker and hand the answer to
/// `on_answer`. When no picker can be shown (a Linux desktop with no file
/// chooser portal) the notice line says so and the answer is `Cancelled`:
/// path fields always accept typing, so the person is not stuck.
pub fn pick_folder(
    tx: &mut Tx,
    title: &str,
    start_in: Option<PathBuf>,
    on_answer: impl FnOnce(&mut AppState, FolderChoice) + 'static,
) {
    let options = FileDialogOptions {
        title: title.to_owned(),
        directory: start_in,
        ..FileDialogOptions::new()
    };
    tx.open_folder(options, move |app: &mut AppState, answer, _: &mut Tx| {
        let choice = match answer {
            Ok(Some(folder)) => FolderChoice::Picked(folder),
            Ok(None) => FolderChoice::Cancelled,
            Err(error) => {
                let message = copy::folder_picker_unavailable(&error.to_string());
                app.os.log.write(Category::Error, &message);
                app.shell.notice = Some(message);
                FolderChoice::Cancelled
            }
        };
        on_answer(app, choice);
    });
}
