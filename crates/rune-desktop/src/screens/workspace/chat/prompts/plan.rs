//! The plan the agent proposed, drawn in the timeline as the message it
//! is, with its own actions.

use rune::{El, ScrollSpec, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, Markdown};

use super::super::keys;
use super::super::state::Chat;
use super::update::{Msg, update};
use crate::commands::{CommandId, keymap};
use crate::domain::chat::ask;
use crate::os;
use crate::screens::workspace::composer::{self, handoff};
use crate::screens::workspace::file_tab;
use crate::state::AppState;
use crate::strings::prompts as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};

/// The card for the plan waiting on chat `chat`, or `None`. `approve_keys`
/// is the shortcut that approves it, as the keymap has it now.
#[must_use]
pub fn view(ui: &Ui, chat: &Chat, approve_keys: Option<&str>) -> Option<El> {
    let record = ask::plan(&chat.interactions)?;
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let busy = chat.prompt.sending.is_some();

    let mut head = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .child(icon(&icons::FILE_TEXT, size::ICON).color(theme.text.label.into()))
        .child(ui::label(copy::PLAN, typography::SMALL_STRONG, theme.text.heading));
    if let Some(path) = &record.plan_path {
        head = head.child(
            ui::label(path, typography::CODE_SMALL, theme.text.faint)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    }

    let workspace = record.workspace.clone();
    let document = Markdown::new(record.detail.clone())
        .selectable(true)
        .on_link_tx(move |app: &mut AppState, href: &str, tx: &mut Tx| {
            follow(app, tx, &workspace, href);
        })
        .key(format!("chat-plan-{thread_id}-text"))
        .build(&ui.kit);
    let body = col()
        .w_full()
        .max_h(size::CHAT_PLAN_BODY)
        .scroll(ScrollSpec { stick_bottom: false })
        .role("document")
        .label(copy::PLAN_BODY)
        .key(format!("chat-plan-{thread_id}-body"))
        .child(document);

    let mut actions = row().w_full().items_center().gap(space::MD).flex_wrap();
    if record.plan_path.is_some() {
        actions = actions.child(
            Button::new(copy::OPEN_PLAN)
                .variant(ButtonVariant::Ghost)
                .icon(&icons::EXTERNAL)
                .on_press(move |app: &mut AppState, tx: &mut Tx| {
                    update(app, Msg::OpenPlan { thread_id });
                    tx.focus(file_tab::FOCUS_KEY, tx.by_keys());
                })
                .build(&ui.kit)
                .key(format!("chat-plan-{thread_id}-open")),
        );
    }
    let mut approve = Button::new(copy::APPROVE_PLAN)
        .variant(ButtonVariant::Contrast)
        .disabled(busy)
        .on_press(move |app: &mut AppState| update(app, Msg::ApprovePlan { thread_id }));
    if let Some(keys) = approve_keys {
        approve = approve.shortcut(keys);
    }
    actions = actions
        .child(
            ui::label(copy::PLAN_HINT, typography::SMALL, theme.text.faint)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(handoff::while_on(
            approve.build(&ui.kit),
            format!("chat-plan-{thread_id}-approve"),
            !busy,
            composer::keys::input(thread_id),
        ));

    let mut card = col()
        .key(keys::plan(thread_id))
        .role("region")
        .label(copy::PLAN)
        .w_full()
        .padding(space::LG)
        .gap(space::MD)
        .radius(radius::LG)
        .fill(theme.surface.raised.into())
        .border(size::BORDER, theme.border.hairline.into())
        .child(head)
        .child(body)
        .child(actions);
    if chat.prompt.is_sending(&record.id) {
        card = card.child(
            ui::label(copy::SENDING, typography::SMALL, theme.text.label).role("status"),
        );
    }
    if let Some(error) = chat.prompt.error.as_ref().filter(|_| ask::banner(&chat.interactions).is_none()) {
        card = card.child(
            ui::label(error, typography::SMALL, theme.status.error)
                .wrap()
                .w_full()
                .role("alert")
                .key(format!("chat-plan-{thread_id}-error")),
        );
    }
    // Room above, as a message has.
    Some(col().w_full().pt(space::XL).no_scroll_anchor().child(handoff::to_message_field(thread_id, card)))
}

/// The keys that approve a plan, for the button's hint.
#[must_use]
pub fn approve_keys(app: &AppState) -> Option<String> {
    keymap::label(&app.prefs.keymap, CommandId::ApprovePlan)
}

/// A link in the plan: web links open outside the app, and a link to a file
/// in the workspace opens that file beside the chat.
fn follow(app: &mut AppState, tx: &mut Tx, workspace: &str, href: &str) {
    let folder = app
        .inventory
        .workspace_summary(workspace)
        .map(|summary| summary.path.clone());
    if let Some(link) = os::open::follow_link(app, tx, href, folder.as_deref()) {
        let workspace = workspace.to_owned();
        file_tab::update(
            app,
            file_tab::Msg::Open {
                workspace,
                path: link.path,
            },
        );
    }
}
