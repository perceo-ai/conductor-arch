//! The images a row carries, under its line and always in view. Bytes are
//! fetched by `cards`; this only draws where each picture stands.

use rune::{El, SurfaceFit, Tx, col, el};
use rune_kit::{Button, ButtonVariant};

use super::super::cards::{Msg, Picture, update};
use super::super::keys;
use super::Ctx;
use crate::domain::chat::card::Card;
use crate::domain::chat::{Row, RowShape};
use crate::domain::chat::tunables::IMAGE_AUTO_LOAD_BYTES;
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::chat as chat_copy;
use crate::strings::chat_cards as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui;

/// Which picture number `index` of `this` is, for someone who cannot see
/// it.
pub fn description(this: &Row, index: usize) -> String {
    let from = if this.kind.shape() == Some(RowShape::UserMessage) {
        chat_copy::speaker(this.kind.speaker()).to_owned()
    } else {
        let card = Card::of(this);
        copy::card_title(card.verb, &card.target)
    };
    copy::image_alt(index, this.images.len(), &from)
}

/// The pictures of `this`, or `None` when it has none.
pub fn strip(ctx: Ctx<'_>, this: &Row) -> Option<El> {
    if this.images.is_empty() {
        return None;
    }
    let mut strip = col().w_full().gap(space::MD).items_start();
    for (index, image) in this.images.iter().enumerate() {
        let alt = description(this, index);
        let key = keys::picture(&this.id, index);
        let id = (this.id.clone(), index);
        let thread_id = ctx.chat.thread_id;
        let child = match ctx.chat.cards.picture(&this.id, index) {
            None if image.bytes > IMAGE_AUTO_LOAD_BYTES => {
                ask(ctx, &copy::show_image(image.bytes), thread_id, id)
            }
            None | Some(Picture::Fetching) => waiting(ctx, &alt),
            Some(Picture::Failed(reason)) => failed(ctx, reason, thread_id, id),
            Some(Picture::Loaded { image, .. }) => match (image.error(), image.size()) {
                (Some(error), _) => failed(ctx, &error.to_string(), thread_id, id),
                (None, Some(size)) if image.is_ready() => {
                    picture(ctx, image, size, &alt, thread_id, id)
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

/// A picture that is here, as a thumbnail. Pressing it shows it large.
fn picture(
    ctx: Ctx<'_>,
    image: &rune::Image,
    [width, height]: [u32; 2],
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
        .w(width * shrink)
        .h(height * shrink)
        .pixels_fit(image.pixels(), SurfaceFit::Fit)
        .role("image")
        .label(alt);
    // The button is named by the picture it holds and what a press does.
    el().radius(radius::MD)
        .role("button")
        .label(copy::image_action(alt, copy::IMAGE_ENLARGE))
        .help(copy::IMAGE_ENLARGE)
        .focusable(true)
        .focus_ring(size::FOCUS_RING, size::BORDER, ctx.theme.accent.fill.into())
        .on_press(move |app: &mut AppState| {
            update(app, Msg::ViewImage { thread_id, picture: id.clone() });
        })
        .child(frame)
}
