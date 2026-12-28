//! How full a chat's context is: a ring beside the composer's controls, and
//! a card with what the chat has used and what is left of the agent's plan.

use std::f32::consts::{FRAC_PI_2, TAU};

use archductor_core::chat_usage::{ChatUsage, ContextUsage};
use archductor_core::usage_summary::UsageSum;
use rune::{El, LineCap, Path, Shape, canvas_with, col, row};
use rune_kit::Placement;

use super::keys;
use super::model::Target;
use crate::screens::host_setup::usage as limits;
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::strings::usage as words;
use crate::theme::{radius, size, space, typography};
use crate::ui::{PeekCard, Ui, label};

/// From here the ring warns: an agent soon shortens the conversation.
const NEARLY_FULL: u8 = 80;

fn card_key(thread_id: i64) -> String {
    format!("peek-{}", keys::control(thread_id, keys::CONTEXT))
}

/// Whether the card of chat `thread_id` is showing.
pub fn is_open(app: &AppState, thread_id: i64) -> bool {
    app.overlays.peek.is_open(&card_key(thread_id))
}

/// Nothing until the agent has said how much it holds.
pub fn view(app: &AppState, ui: &mut Ui, target: &Target) -> Option<El> {
    let chat = app.screens.workspace.composer.chat(target.thread_id)?;
    let usage = chat.usage.value()?;
    let context = usage.context.as_ref()?;
    let key = keys::control(target.thread_id, keys::CONTEXT);
    let card_key = card_key(target.thread_id);
    let trigger = {
        let card_key = card_key.clone();
        trigger(ui, context)
            .on_press(move |app: &mut AppState| app.overlays.peek.open(&card_key))
            .key(key)
    };
    let plan = limits::of(app, target.agent.as_str());
    Some(
        PeekCard::new(&card_key, copy::CONTEXT)
            .placement(Placement::TopStart)
            .build(app, ui, trigger, |ui| card(ui, usage, context, plan)),
    )
}

fn trigger(ui: &Ui, context: &ContextUsage) -> El {
    let theme = &ui.theme;
    let short = context
        .percent
        .map_or_else(|| words::tokens(context.used_tokens), copy::context_used);
    let shown = row()
        .h(size::ICON_BUTTON)
        .items_center()
        .gap(space::XS)
        .px(space::XS)
        .radius(radius::SM)
        .child(ring(ui, context.percent).a11y_hidden())
        .child(label(&short, typography::CAPTION, theme.text.label));
    ui.kit
        .interactive(shown)
        .role("button")
        .focusable(true)
        .focus_ring(size::FOCUS_RING, 0.0, theme.accent.fill.into())
        .label(context.percent.map_or_else(
            || copy::context_without_window(&short),
            copy::context_used_label,
        ))
}

/// A circle, and over it the part that is used, clockwise from the top.
fn ring(ui: &Ui, percent: Option<u8>) -> El {
    let theme = &ui.theme;
    let track = theme.border.strong.into();
    let used = match percent {
        Some(NEARLY_FULL..) => theme.status.warning,
        _ => theme.accent.fill,
    }
    .into();
    let part = f32::from(percent.unwrap_or(0).min(100)) / 100.0;
    canvas_with(move |[width, height], _| {
        let middle = [width / 2.0, height / 2.0];
        let radius = (width.min(height) - space::HAIR) / 2.0;
        let arc = |part: f32| Path::arc(middle, radius, -FRAC_PI_2, TAU.mul_add(part, -FRAC_PI_2));
        let shape = Shape::new().stroke_path(&arc(1.0), space::HAIR, LineCap::Butt, track);
        if part > 0.0 {
            shape.stroke_path(&arc(part), space::HAIR, LineCap::Butt, used)
        } else {
            shape
        }
    })
    .size(size::ICON, size::ICON)
}

fn card(
    ui: &Ui,
    usage: &ChatUsage,
    context: &ContextUsage,
    plan: Option<(&limits::Provider, i64)>,
) -> El {
    let theme = &ui.theme;
    let heading = |text: &str| label(text, typography::SMALL_STRONG, theme.text.heading);
    let line = |text: &str| label(text, typography::SMALL, theme.text.body).wrap().w_full();
    let quiet = |text: &str| label(text, typography::CAPTION, theme.text.faint).wrap().w_full();
    let part = || col().w_full().gap(space::XS);

    let filled = context.window_tokens.map_or_else(
        || copy::context_without_window(&words::exact(context.used_tokens)),
        |window| copy::context_of(context.used_tokens, window),
    );
    let mut parts = vec![part().child(heading(copy::CONTEXT)).child(line(&filled))];
    if let Some(tokens) = usage.tokens {
        let sum = UsageSum {
            tokens,
            estimated_cost_micros: usage.estimated_cost_micros,
            cost_complete: usage.cost_complete,
            tokens_complete: usage.tokens_complete,
            cache_write_complete: usage.cache_write_complete,
        };
        parts.push(
            part()
                .child(heading(copy::CHAT_USED))
                .child(line(&copy::chat_cost(&words::cost(&sum))))
                .child(line(&words::counts(&sum)))
                .child(quiet(words::ESTIMATE)),
        );
    }
    if let Some((plan, now)) = plan.filter(|(plan, _)| !plan.meters.is_empty()) {
        parts.push(
            part()
                .child(heading(&copy::plan_limits(&plan.name)))
                .children(plan.meters.iter().flat_map(|meter| {
                    let used = line(&copy::plan_meter(&meter.label, meter.percent_used));
                    let resets = meter.resets_at.map(|at| quiet(&limits::reset_text(at, now)));
                    std::iter::once(used).chain(resets)
                })),
        );
    }
    col()
        .w_full()
        .padding(space::LG)
        .gap(space::LG)
        .children(parts)
}
