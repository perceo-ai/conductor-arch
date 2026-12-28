//! What happens to a paste. Short text goes in as text. Long text, images
//! and files are saved in the workspace by the daemon and go in as chips.

use std::path::{Path, PathBuf};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rune::ClipboardContent;

use super::document::{Chip, file_name};
use super::limits::{ATTACHMENT_MAX_BYTES, PASTE_AS_FILE_OVER};
use super::model;
use crate::daemon::{DaemonError, Transport};
use crate::expect_response;
use crate::os;
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::ui::overlay;
use crate::ui::toast::Toast;

/// What the daemon files a pasted attachment as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Image,
    File,
}

impl Kind {
    /// The word the daemon knows it by.
    const fn wire(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::File => "file",
        }
    }

    fn of(path: &Path) -> Self {
        const IMAGES: [&str; 5] = ["png", "jpg", "jpeg", "gif", "webp"];
        let extension = path.extension().and_then(|extension| extension.to_str());
        let image = extension.is_some_and(|extension| {
            IMAGES.iter().any(|known| known.eq_ignore_ascii_case(extension))
        });
        if image { Self::Image } else { Self::File }
    }
}

/// Something pasted, read and ready to save.
struct Attachment {
    label: String,
    kind: Kind,
    data_base64: String,
}

/// A paste arrived in the input of chat `thread_id`. Returns whether it
/// was taken; if not, the editor pastes the plain text itself.
pub fn pasted(app: &mut AppState, thread_id: i64, content: &ClipboardContent) -> bool {
    // With files or an image on the clipboard, its text is only their names.
    if !content.files().is_empty() {
        attach_files(app, thread_id, content.files().to_vec());
        return true;
    }
    if let Some(image) = content.image() {
        let png = image.png();
        if u64::try_from(png.len()).unwrap_or(u64::MAX) > ATTACHMENT_MAX_BYTES {
            skipped(app, &[copy::PASTED_IMAGE.to_owned()]);
        } else {
            let attachment = Attachment {
                label: copy::PASTED_IMAGE.to_owned(),
                kind: Kind::Image,
                data_base64: STANDARD.encode(png),
            };
            save(app, thread_id, vec![attachment], Vec::new());
        }
        return true;
    }
    let text = content.text();
    if text.chars().count() <= PASTE_AS_FILE_OVER {
        return false;
    }
    save_text(app, thread_id, text.to_owned());
    true
}

/// Save long text as a file and put its chip in. If it cannot be saved,
/// the text goes in as text: a paste is never lost.
pub(super) fn save_text(app: &mut AppState, thread_id: i64, text: String) {
    let key = model::draft_key(app, thread_id);
    let request = ArchcarRequest::SaveChatPaste {
        thread_id,
        text: text.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let saved = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ChatPasteSaved { relative_path, .. } => relative_path)
        });
        let draft = app.screens.workspace.composer.draft_mut(key);
        match saved {
            Ok(path) => draft.insert_chip(None, Chip::File { path }),
            Err(_) => draft.edit.insert(&text),
        }
        app.screens.workspace.composer.touched();
    });
}

/// Read pasted files off the UI thread, then save the ones that fit.
fn attach_files(app: &mut AppState, thread_id: i64, paths: Vec<PathBuf>) {
    os::run(
        app,
        move |host| {
            let mut read = Vec::new();
            let mut failed = Vec::new();
            for path in paths {
                let label = file_name(&path.to_string_lossy()).to_owned();
                let label = if label.is_empty() { copy::PASTED_FILE.to_owned() } else { label };
                match host.read_file(&path, ATTACHMENT_MAX_BYTES) {
                    Ok(bytes) => read.push(Attachment {
                        label,
                        kind: Kind::of(&path),
                        data_base64: STANDARD.encode(bytes),
                    }),
                    Err(_) => failed.push(label),
                }
            }
            (read, failed)
        },
        move |app, (read, failed)| save(app, thread_id, read, failed),
    );
}

/// Save each attachment with the daemon and put a chip in for each that
/// was saved. One that fails does not stop the rest.
fn save(app: &mut AppState, thread_id: i64, attachments: Vec<Attachment>, mut failed: Vec<String>) {
    let key = model::draft_key(app, thread_id);
    app.daemon.run(
        move |transport| {
            let mut saved = Vec::new();
            for attachment in attachments {
                let label = attachment.label.clone();
                match save_one(transport, thread_id, attachment) {
                    Ok(path) => saved.push(path),
                    Err(DaemonError::Superseded) => return Err(DaemonError::Superseded),
                    Err(_) => failed.push(label),
                }
            }
            Ok((saved, failed))
        },
        move |app, outcome| {
            let Ok((saved, failed)) = outcome else {
                return;
            };
            let draft = app.screens.workspace.composer.draft_mut(key);
            for path in saved {
                draft.insert_chip(None, Chip::File { path });
            }
            app.screens.workspace.composer.touched();
            skipped(app, &failed);
        },
    );
}

fn save_one(
    transport: &dyn Transport,
    thread_id: i64,
    attachment: Attachment,
) -> Result<String, DaemonError> {
    let response = transport.send(ArchcarRequest::SaveChatAttachment {
        thread_id,
        label: attachment.label,
        kind: attachment.kind.wire().to_owned(),
        data_base64: attachment.data_base64,
    })?;
    expect_response!(response, ArchcarResponse::ChatPasteSaved { relative_path, .. } => relative_path)
}

fn skipped(app: &mut AppState, names: &[String]) {
    if !names.is_empty() {
        let toast = Toast::error(copy::PASTE_FAILED).detail(&copy::paste_skipped(names));
        overlay::toast(app, toast);
    }
}
