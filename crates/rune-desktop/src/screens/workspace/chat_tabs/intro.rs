//! The screen a new chat opens on: which branch it works on, and what it
//! can start with.

use rune::{El, ScrollSpec, col, row};

use super::super::Fetch;
use super::super::model::Pane;
use super::context::{self, Source, Sources};
use crate::domain::{ChatId, WorkspaceId};
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, label};

pub fn view(app: &AppState, ui: &Ui, pane: &Pane<'_>, chat: ChatId) -> El {
    let theme = &ui.theme;
    let workspace = pane.facts.id;
    let blank = Sources::default();
    let sources = app.screens.workspace.chat_tabs.context.sources(workspace);
    let sources = sources.unwrap_or(&blank);
    let pick = Picker {
        app,
        ui,
        workspace,
        chat,
    };
    let chats = pick.section(
        "chats",
        copy::ADD_CHATS,
        copy::NO_PAST_CHATS,
        &sources.chats,
        |past| {
            // A new chat has nothing to hand itself.
            (past.id != chat.0).then(|| Chip {
                key: format!("intro-chat-{}", past.id),
                name: past.title.clone(),
                detail: copy::messages(past.messages),
                help: copy::chat_chip_help(past.agent.display_name(), &ui::ago(&past.updated_at)),
                source: Source::Chat(past.clone()),
            })
        },
    );
    let plans = pick.section("plans", copy::ADD_PLANS, copy::NO_PLANS, &sources.plans, |plan| {
        Some(Chip {
            key: format!("intro-plan-{}", plan.path),
            name: plan.title.clone(),
            detail: String::new(),
            help: plan.path.clone(),
            source: Source::Plan(plan.clone()),
        })
    });
    let summaries = pick.section(
        "summaries",
        copy::ADD_SUMMARIES,
        copy::NO_SUMMARIES,
        &sources.summaries,
        |note| {
            Some(Chip {
                key: format!("intro-summary-{}", note.id),
                name: note.label.clone(),
                detail: ui::ago(&note.updated_at),
                help: String::new(),
                source: Source::Summary(note.clone()),
            })
        },
    );
    let column = col()
        .w_full()
        .max_w(size::CHAT_MEASURE)
        .gap(space::XL)
        .px(space::PAGE)
        .py(space::XXL)
        .child(
            col()
                .gap(space::SM)
                .child(
                    label(
                        &copy::intro_title(&pane.facts.branch),
                        typography::TITLE,
                        theme.text.heading,
                    )
                    .wrap()
                    .role("heading"),
                )
                .child(label(copy::INTRO_HINT, typography::SMALL, theme.text.label).wrap()),
        )
        .child(chats)
        .child(plans)
        .child(summaries);
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .items_center()
        .scroll(ScrollSpec { stick_bottom: false })
        .child(column)
        .key(format!("chat-intro-{}", chat.0))
}

/// One thing that can be added.
struct Chip {
    key: String,
    name: String,
    detail: String,
    help: String,
    source: Source,
}

struct Picker<'a> {
    app: &'a AppState,
    ui: &'a Ui,
    workspace: WorkspaceId,
    chat: ChatId,
}

impl Picker<'_> {
    /// A heading, then the chips, or a line saying why there are none.
    fn section<T>(
        &self,
        key: &str,
        heading: &str,
        none: &str,
        items: &Fetch<Vec<T>>,
        chip: impl Fn(&T) -> Option<Chip>,
    ) -> El {
        let theme = &self.ui.theme;
        let quiet = |text: &str| label(text, typography::SMALL, theme.text.faint).wrap();
        let body = match items {
            Fetch::Loading => quiet(copy::SOURCES_LOADING).role("status"),
            Fetch::Failed(reason) => quiet(reason).role("alert"),
            Fetch::Ready(items) => {
                let chips: Vec<El> = items
                    .iter()
                    .filter_map(chip)
                    .map(|chip| self.chip(chip))
                    .collect();
                if chips.is_empty() {
                    quiet(none)
                } else {
                    row().w_full().gap(space::SM).flex_wrap().children(chips)
                }
            }
        };
        col()
            .w_full()
            .gap(space::MD)
            .child(label(heading, typography::OVERLINE, theme.text.label))
            .child(body)
            .role("group")
            .label(heading)
            .key(format!("intro-{key}-{}", self.chat.0))
    }

    /// A chip stays pressed while its source is attached.
    fn chip(&self, chip: Chip) -> El {
        let (workspace, chat) = (self.workspace, self.chat);
        let context = &self.app.screens.workspace.chat_tabs.context;
        let on = context.is_picked(chat, &chip.source.id());
        let words = copy::chip_label(&chip.name, &chip.detail);
        let source = chip.source;
        let button = ui::toggle_button(self.ui, &words, on, move |app: &mut AppState| {
            context::toggle(app, workspace, chat, source.clone());
        });
        let button = if chip.help.is_empty() {
            button
        } else {
            button.help(chip.help)
        };
        button.key(chip.key)
    }
}
