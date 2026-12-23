//! An Archductor watch digest: what the chats being watched did, as a card
//! and not as something the reader typed.

use rune::{El, col, icon, row};

use crate::domain::chat::card::watch::{Change, Digest, Tone};
use crate::strings::chat_cards as copy;
use crate::theme::{Rgba, Theme, radius, size, space, typography};
use crate::ui::{self, icons};

pub fn view(theme: &Theme, digest: &Digest) -> El {
    let title = match digest {
        Digest::Changes(changes) => copy::watch_changes(changes.len()),
        Digest::Targets(_) => copy::WATCH_TARGETS.to_owned(),
        Digest::Stopped | Digest::Note(_) => copy::WATCH_TITLE.to_owned(),
    };
    let mut card = col()
        .w_full()
        .max_w(size::CHAT_MEASURE)
        .gap(space::SM)
        .px(space::LG)
        .py(space::MD)
        .radius(radius::MD)
        .border(size::BORDER, theme.border.hairline.into())
        .role("group")
        .label(title.clone())
        .child(
            row()
                .items_center()
                .gap(space::SM)
                .child(
                    icon(&icons::RADAR, size::ICON_SM)
                        .color(theme.text.label.into())
                        .a11y_hidden(),
                )
                .child(ui::label(&title, typography::SMALL_STRONG, theme.text.label)),
        );
    match digest {
        Digest::Changes(changes) => {
            for change in changes {
                card = card.child(self::change(theme, change));
            }
        }
        Digest::Targets(targets) => {
            for target in targets {
                card = card.child(line(target, theme.text.body));
            }
        }
        Digest::Stopped => card = card.child(line(copy::WATCH_STOPPED, theme.text.body)),
        Digest::Note(note) => card = card.child(line(note, theme.text.body)),
    }
    card
}

fn line(text: &str, color: Rgba) -> El {
    ui::label(text, typography::SMALL, color).wrap().selectable(true)
}

/// One change. The tone is said in a word; its colour only repeats it.
fn change(theme: &Theme, change: &Change) -> El {
    let color = match change.tone {
        Tone::Waiting => theme.status.warning,
        Tone::Trouble => theme.status.error,
        Tone::Finished => theme.status.success,
        Tone::Quiet => theme.text.label,
    };
    let chat = copy::watch_chat(change.chat.as_deref(), change.chat_id);
    let said = copy::watch_change(change.tone, &change.workspace, &chat, &change.what);
    row()
        .w_full()
        .gap(space::MD)
        .role("listitem")
        .label(said)
        .child(
            ui::label(copy::watch_tone(change.tone), typography::CAPTION_STRONG, color).a11y_hidden(),
        )
        .child(
            ui::label(
                &copy::watch_where(&change.workspace, &chat, &change.what),
                typography::SMALL,
                theme.text.body,
            )
            .wrap()
            .selectable(true)
            .grow(1.0)
            .min_w(0.0),
        )
}
