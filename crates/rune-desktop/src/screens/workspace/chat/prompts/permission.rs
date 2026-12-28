//! A permission: what the agent wants to do, and the three answers.

use archductor_core::archcar::harness_contract::ProviderInteractionResolution;
use archductor_core::provider_interactions::ProviderInteractionRecord;
use rune::{El, ScrollSpec, col, row};
use rune_kit::{Button, ButtonVariant};

use super::super::keys;
use super::super::state::Chat;
use super::update::{Msg, update};
use crate::screens::workspace::composer::handoff;
use crate::state::AppState;
use crate::strings::prompts as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui};

pub fn view(ui: &Ui, chat: &Chat, record: &ProviderInteractionRecord) -> El {
    let theme = &ui.theme;
    let thread_id = chat.thread_id;
    let busy = chat.prompt.sending.is_some();
    let answer = |label: &str, variant: ButtonVariant, key: &str, resolution: ProviderInteractionResolution| {
        let interaction = record.id.clone();
        let button = Button::new(label)
            .variant(variant)
            .disabled(busy)
            .on_press(move |app: &mut AppState| {
                update(
                    app,
                    Msg::Resolve {
                        thread_id,
                        interaction: interaction.clone(),
                        resolution: resolution.clone(),
                    },
                );
            })
            .build(&ui.kit);
        // The banner keeps the keyboard until the answer has landed.
        handoff::while_on(
            button,
            format!("chat-prompt-{thread_id}-{key}"),
            !busy,
            keys::prompt(thread_id),
        )
    };
    let actions = row()
        .w_full()
        .items_center()
        .gap(space::MD)
        .flex_wrap()
        .child(answer(
            copy::ALLOW_ONCE,
            ButtonVariant::Contrast,
            "allow",
            ProviderInteractionResolution::Approve,
        ))
        .child(handoff::while_on(
            Button::new(copy::ALLOW_SESSION)
                .help(copy::ALLOW_SESSION_HELP)
                .disabled(busy)
                .on_press({
                    let interaction = record.id.clone();
                    move |app: &mut AppState| {
                        update(
                            app,
                            Msg::Resolve {
                                thread_id,
                                interaction: interaction.clone(),
                                resolution: ProviderInteractionResolution::ApproveForSession,
                            },
                        );
                    }
                })
                .build(&ui.kit),
            format!("chat-prompt-{thread_id}-allow-session"),
            !busy,
            keys::prompt(thread_id),
        ))
        .child(answer(
            copy::DENY,
            ButtonVariant::Danger,
            "deny",
            ProviderInteractionResolution::Deny { reason: None },
        ))
        .child(ui::label(copy::PERMISSION_KEYS, typography::CAPTION, theme.text.faint));

    let mut body = col().w_full().gap(space::MD);
    let detail = record.detail.trim();
    if !detail.is_empty() {
        body = body.child(
            col()
                .w_full()
                .max_h(size::CHAT_PROMPT_DETAIL)
                .padding(space::MD)
                .radius(radius::MD)
                .fill(theme.surface.code.into())
                .scroll(ScrollSpec { stick_bottom: false })
                .key(format!("chat-prompt-{thread_id}-detail"))
                .child(
                    ui::label(detail, typography::CODE_SMALL, theme.text.body)
                        .wrap()
                        .w_full()
                        .selectable(true),
                ),
        );
    }
    body.child(actions)
}
