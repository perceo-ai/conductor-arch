//! One of a chat's pictures, as large as the window allows, with the way to
//! the others and out of the app.

use std::sync::Arc;

use rune::{El, FileDialogOptions, Image, Key, SurfaceFit, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant};

use super::cards::{Msg, Shown, update};
use super::keys;
use super::rows::pictures;
use super::state::Chat;
use crate::os;
use crate::state::AppState;
use crate::strings::chat_cards as copy;
use crate::theme::{radius, space};
use crate::ui::dialog::{Dialog, DialogWidth};
use crate::ui::toast::Toast;
use crate::ui::{self, Ui, icons, overlay};

pub const PREVIOUS: &str = "previous";
pub const NEXT: &str = "next";
pub const PICTURE: &str = "picture";
pub const COPY: &str = "copy";
pub const SAVE: &str = "save";

/// Draw the viewer of `chat` into the overlay layer, if it is open.
pub fn view(app: &AppState, ui: &mut Ui, chat: &Chat) {
    let thread_id = chat.thread_id;
    let key = keys::viewer(thread_id);
    if !app.overlays.is_open(&key) {
        return;
    }
    let album = chat.cards.album(&chat.rows);
    let Some(at) = chat.cards.viewed(&album) else {
        return;
    };
    let Some(shown) = album.get(at) else {
        return;
    };
    let alt = pictures::description(shown.row, shown.index);
    let several = album.len() > 1;
    let mut stage = row().w_full().grow(1.0).min_h(0.0).gap(space::MD).items_center();
    if several {
        stage = stage.child(arrow(ui, thread_id, -1));
    }
    stage = stage.child(picture(thread_id, shown.image, &alt));
    if several {
        stage = stage.child(arrow(ui, thread_id, 1));
    }
    let mut dialog = Dialog::new(&key, &alt)
        .width(DialogWidth::Picture)
        .opener(&keys::picture(&shown.row.id, shown.index))
        .child(stage)
        .action(copy_button(ui, thread_id, shown.image))
        .action(save_button(ui, thread_id, shown));
    if several {
        dialog = dialog
            .description(&copy::image_place(at, album.len()))
            .on_key(move |app, event| {
                let step = match event.key {
                    Key::Left => -1,
                    Key::Right => 1,
                    _ => return false,
                };
                update(app, Msg::StepImage { thread_id, step });
                true
            });
    }
    dialog.build(app, ui);
}

/// The picture, whole, and never larger than it is.
fn picture(thread_id: i64, image: &Image, alt: &str) -> El {
    let [width, height] = image.size().unwrap_or([1, 1]);
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let frame = el()
        .key(keys::viewer_part(thread_id, PICTURE))
        .w_full()
        .h_full()
        .max_w(width)
        .max_h(height)
        .radius(radius::MD)
        .pixels_fit(image.pixels(), SurfaceFit::Fit)
        .role("image")
        .label(alt);
    col().grow(1.0).min_w(0.0).h_full().center().child(frame)
}

fn arrow(ui: &Ui, thread_id: i64, step: isize) -> El {
    let (icon, label, part) = if step < 0 {
        (&icons::CHEVRON_LEFT, copy::IMAGE_PREVIOUS, PREVIOUS)
    } else {
        (&icons::CHEVRON_RIGHT, copy::IMAGE_NEXT, NEXT)
    };
    ui::icon_button(icon, label)
        .on_press(move |app: &mut AppState| update(app, Msg::StepImage { thread_id, step }))
        .build(&ui.kit)
        .key(keys::viewer_part(thread_id, part))
}

fn copy_button(ui: &Ui, thread_id: i64, image: &Image) -> El {
    let image = image.clone();
    Button::new(copy::IMAGE_COPY)
        .variant(ButtonVariant::Outline)
        .on_press(move |_: &mut AppState, tx: &mut Tx| {
            tx.copy_image_then(&image, |app: &mut AppState, result, _| {
                let result = result.map_err(|error| error.to_string());
                say(app, copy::IMAGE_COPIED, copy::IMAGE_NOT_COPIED, result);
            });
        })
        .build(&ui.kit)
        .key(keys::viewer_part(thread_id, COPY))
}

/// Ask where, then write the file as it came from the agent.
fn save_button(ui: &Ui, thread_id: i64, shown: &Shown<'_>) -> El {
    let bytes = Arc::clone(shown.bytes);
    let media_type = shown.row.images.get(shown.index).map(|image| image.media_type.as_str());
    let name = copy::image_file(extension(media_type.unwrap_or_default()));
    Button::new(copy::IMAGE_SAVE)
        .variant(ButtonVariant::Outline)
        .on_press(move |_: &mut AppState, tx: &mut Tx| {
            let options = FileDialogOptions {
                title: copy::IMAGE_SAVE.to_owned(),
                file_name: Some(name.clone()),
                ..FileDialogOptions::new()
            };
            let bytes = Arc::clone(&bytes);
            tx.save_file(options, move |app: &mut AppState, chosen, _| match chosen {
                Ok(Some(path)) => os::run(
                    app,
                    move |host| host.save_file(&path, &bytes),
                    |app, result| say(app, copy::IMAGE_SAVED, copy::IMAGE_NOT_SAVED, result),
                ),
                Ok(None) => {}
                Err(error) => {
                    let result = Err(error.to_string());
                    say(app, copy::IMAGE_SAVED, copy::IMAGE_NOT_SAVED, result);
                }
            });
        })
        .build(&ui.kit)
        .key(keys::viewer_part(thread_id, SAVE))
}

fn say(app: &mut AppState, done: &str, failed: &str, result: Result<(), String>) {
    let toast = match result {
        Ok(()) => Toast::success(done),
        Err(reason) => Toast::error(failed).detail(&reason),
    };
    overlay::toast(app, toast);
}

/// What files of this type are called.
fn extension(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    }
}
