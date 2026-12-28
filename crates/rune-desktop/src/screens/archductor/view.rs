//! The Archductor page: who it is, what it watches, and its one chat.
//!
//! There are no chat tabs and no panels: an Archductor has one chat and no
//! worktree. The timeline is the workspace chat's own, drawn for the
//! Archductor's chat.

use archductor_core::archductors::Archductor;
use rune::{El, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::actions;
use super::chips::Chip;
use super::decisions;
use super::update::{Msg, send};
use crate::screens::workspace::chat::{self as timeline, Load as ChatLoad};
use crate::screens::workspace::composer;
use crate::shell::sidebar::update::{Msg as Sidebar, send as sidebar};
use crate::state::{AppState, Load, Route};
use crate::strings::archductor as copy;
use crate::theme::{size, space, typography};
use crate::ui::menu::{Item, Menu};
use crate::ui::{self, PageHeader, StatusTone, Ui, icons, label};

/// The key of the button that opens the watch dialog from the header.
const CHOOSE_KEY: &str = "archductor-choose";
const ADD_KEY: &str = "archductor-add";

pub fn view(app: &AppState, ui: &mut Ui) -> El {
    let Route::Archductor { id } = app.nav.current() else {
        return rune::el();
    };
    let Some(archductor) = app.inventory.archductor(*id) else {
        return missing(app, ui);
    };
    let page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(
            col()
                .w_full()
                .px(space::PAGE)
                .pt(space::PAGE)
                .pb(space::LG)
                .gap(space::LG)
                .child(header(app, ui, archductor))
                .child(watching(app, ui, archductor)),
        )
        .child(chat(app, ui, archductor));
    page.children(decisions::view(app, ui, archductor))
        .child(composer::view(app, ui, archductor.thread_id))
        .key("archductor")
}

/// Before the first read of the list nothing is known; after it, an id that
/// is not there was deleted.
fn missing(app: &AppState, ui: &Ui) -> El {
    if *app.inventory.load() == Load::Pending {
        return col()
            .w_full()
            .h_full()
            .center()
            .role("status")
            .child(label(copy::LOADING, typography::SMALL, ui.theme.text.label))
            .key("archductor-loading");
    }
    ui::empty_state(ui, &icons::RADAR, copy::GONE_TITLE, copy::GONE_DETAIL).key("archductor-gone")
}

fn header(app: &AppState, ui: &mut Ui, archductor: &Archductor) -> El {
    let id = archductor.id;
    let paused = archductor.watch_paused;
    // The agent's name as the machine's registry gives it, the same one the
    // model picker shows.
    let detail = app
        .screens
        .dialogs
        .agents
        .named(&archductor.provider)
        .map_or_else(|| copy::KIND.to_owned(), |agent| copy::kind(&agent.name));
    let choose = ui::icon_button(&icons::EYE, copy::CHOOSE)
        .on_press(send(move || Msg::OpenWatch {
            archductor: id,
            opener: Some(CHOOSE_KEY.to_owned()),
        }))
        .build(&ui.kit)
        .key(CHOOSE_KEY);
    let (words, help, glyph) = if paused {
        (copy::RESUME, copy::RESUME_HELP, &icons::PLAY)
    } else {
        (copy::PAUSE, copy::PAUSE_HELP, &icons::SQUARE)
    };
    let pause = Button::new(words)
        .variant(ButtonVariant::Neutral)
        .leading_with(move |color| icon(glyph, size::ICON_SM).color(color))
        .help(help)
        .on_press(sidebar(Sidebar::SetWatchPaused {
            id,
            paused: !paused,
        }))
        .build(&ui.kit)
        .key("archductor-pause");
    let status = actions::status(app, ui, archductor);
    let more = Menu::new("archductor-more", copy::MORE)
        .entry(
            Item::new("rename", copy::RENAME, sidebar(Sidebar::AskRenameArchductor(id)))
                .icon(&icons::PENCIL),
        )
        .entry(
            Item::new("delete", copy::DELETE, sidebar(Sidebar::AskDeleteArchductor(id)))
                .destructive(),
        )
        .build(
            app,
            ui,
            ui::icon_button(&icons::ELLIPSIS, copy::MORE).build(&ui.kit),
        );
    PageHeader::new(&archductor.name)
        .detail(&detail)
        .action(status)
        .action(choose)
        .action(pause)
        .action(more)
        .build(ui)
}

/// What it watches, as chips, with a way to change it.
fn watching(app: &AppState, ui: &Ui, archductor: &Archductor) -> El {
    let theme = &ui.theme;
    let id = archductor.id;
    let mut strip = row()
        .w_full()
        .flex_wrap()
        .items_center()
        .gap(space::MD)
        .role("list")
        .label(copy::WATCHING)
        .child(label(copy::WATCHING, typography::OVERLINE, theme.text.faint).a11y_hidden());
    if archductor.targets.is_empty() {
        strip = strip.child(
            label(copy::WATCHING_NOTHING, typography::SMALL, theme.text.label)
                .role("listitem")
                .key("watching-nothing"),
        );
    }
    for target in &archductor.targets {
        strip = strip.child(Chip::of(app, target).build(ui));
    }
    let add = Button::new(copy::ADD)
        .variant(ButtonVariant::Ghost)
        .leading_with(|color| icon(&icons::PLUS, size::ICON_SM).color(color))
        .help(copy::CHOOSE)
        .on_press(send(move || Msg::OpenWatch {
            archductor: id,
            opener: Some(ADD_KEY.to_owned()),
        }))
        .build(&ui.kit)
        .key(ADD_KEY);
    strip = strip.child(add);
    if archductor.watch_paused {
        strip = strip.child(
            ui::status_pill_with(ui, StatusTone::Warning, &icons::SQUARE, copy::PAUSED)
                .key("watching-paused"),
        );
    }
    strip.key("archductor-watching")
}

fn chat(app: &AppState, ui: &mut Ui, archductor: &Archductor) -> El {
    let thread_id = archductor.thread_id;
    let new = app
        .screens
        .workspace
        .chat
        .chat(thread_id)
        .is_some_and(|chat| {
            chat.load == ChatLoad::Ready && chat.is_empty() && !chat.has_pending_plan()
        });
    let body = if new {
        ui::empty_state(ui, &icons::RADAR, &archductor.name, copy::INTRO).key("archductor-intro")
    } else {
        timeline::view(app, ui, thread_id)
    };
    col()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .child(body.grow(1.0).min_h(0.0))
}
