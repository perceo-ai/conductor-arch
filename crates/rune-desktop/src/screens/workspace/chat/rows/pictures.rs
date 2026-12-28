//! The images a row carries, under its line and always in view. Bytes are
//! fetched by `cards`; this only draws where each picture stands.

use rune::{El, SurfaceFit, Tx, col, el};
use rune_kit::{Button, ButtonVariant};

use super::super::cards::{Msg, Picture, update};
use super::super::keys;
use super::Ctx;
use crate::domain::chat::Row;
use crate::domain::chat::tunables::IMAGE_AUTO_LOAD_BYTES;
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::chat as chat_copy;
use crate::strings::chat_cards as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui;

/// The pictures of `this`, or `None` when it has none. `from` names the
/// row in each picture's description.
pub fn strip(ctx: Ctx<'_>, this: &Row, from: &str) -> Option<El> {
    if this.images.is_empty() {
        return None;
    }
    let total = this.images.len();
    let mut strip = col().w_full().gap(space::MD).items_start();
    for (index, image) in this.images.iter().enumerate() {
        let alt = copy::image_alt(index, total, from);
        let key = keys::picture(&this.id, index);
        let id = (this.id.clone(), index);
        let thread_id = ctx.chat.thread_id;
        let child = match ctx.chat.cards.picture(&this.id, index) {
            None if image.bytes > IMAGE_AUTO_LOAD_BYTES => {
                ask(ctx, &copy::show_image(image.bytes), thread_id, id)
            }
            None | Some(Picture::Fetching) => waiting(ctx, &alt),
            Some(Picture::Failed(reason)) => failed(ctx, reason, thread_id, id),
            Some(Picture::Loaded { image, enlarged }) => match (image.error(), image.size()) {
                (Some(error), _) => failed(ctx, &error.to_string(), thread_id, id),
                (None, Some(size)) if image.is_ready() => {
                    picture(ctx, image, size, *enlarged, &alt, thread_id, id)
                }
                _ => waiting(ctx, &alt),
            },
        };
        strip = strip.child(child.key(key));
    }
    Some(strip)
}

fn waiting(ctx: Ctx<'_>, alt: &str) -> El {
    ui::label(copy::IMAGE_LOADING, typography::CAPTION, ctx.theme.text.faint)
        .role("status")
        .label(copy::image_action(alt, copy::IMAGE_LOADING))
}

fn ask(ctx: Ctx<'_>, label: &str, thread_id: i64, id: (String, usize)) -> El {
    let button = Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |app: &mut AppState, _: &mut Tx| {
            update(app, Msg::LoadImage { thread_id, picture: id.clone() });
        })
        .build(ctx.kit);
    handoff::to_message_field(thread_id, button)
}

fn failed(ctx: Ctx<'_>, reason: &str, thread_id: i64, id: (String, usize)) -> El {
    col()
        .w_full()
        .gap(space::XS)
        .items_start()
        .child(
            ui::label(&copy::image_unavailable(reason), typography::SMALL, ctx.theme.status.error)
                .wrap(),
        )
        .child(ask(ctx, chat_copy::RETRY, thread_id, id))
}

/// A picture that is here. Pressing it swaps between a thumbnail and its
/// own size; it never grows past the column.
fn picture(
    ctx: Ctx<'_>,
    image: &rune::Image,
    [width, height]: [u32; 2],
    enlarged: bool,
    alt: &str,
    thread_id: i64,
    id: (String, usize),
) -> El {
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    let (thumb_width, thumb_height) = size::CHAT_IMAGE_THUMB;
    let shrink = (thumb_width / width).min(thumb_height / height).min(1.0);
    let frame = el()
        .radius(radius::MD)
        .pixels_fit(image.pixels(), SurfaceFit::Fit)
        .role("image")
        .label(alt);
    let frame = if enlarged {
        frame.w_full().max_w(width).aspect_ratio(width / height)
    } else {
        frame.w(width * shrink).h(height * shrink)
    };
    let hint = if enlarged { copy::IMAGE_SHRINK } else { copy::IMAGE_ENLARGE };
    let holder = if enlarged { el().w_full() } else { el() };
    // The button is named by the picture it holds and what a press does.
    holder
        .radius(radius::MD)
        .role("button")
        .label(copy::image_action(alt, hint))
        .help(hint)
        .expanded(enlarged)
        .focusable(true)
        .focus_ring(size::FOCUS_RING, size::BORDER, ctx.theme.accent.fill.into())
        .on_press(move |app: &mut AppState| {
            update(app, Msg::ToggleImage { thread_id, picture: id.clone() });
        })
        .child(frame)
}
