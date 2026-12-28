//! One watched thing as a chip: a workspace (all its chats) or one chat,
//! and where it stands.
//!
//! Electron gave chips their own four states ("needs input", "working",
//! "idle", "not open") shown by a coloured dot alone. Here a chip says the
//! workspace's stage, in the stage's words, beside the stage's dot.

use archductor_core::archductors::ArchductorTarget;
use rune::{El, Icon, icon, row};

use super::catalog::Catalog;
use super::selection::Selection;
use crate::domain::Stage;
use crate::domain::chat::Generation;
use crate::state::AppState;
use crate::strings::archductor as copy;
use crate::strings::workspaces;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons, label};

/// Where a watched thing stands, as far as this window knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Stage(Stage),
    /// The workspace is not in the inventory: deleted, or on its way out.
    NotFound,
}

impl Standing {
    const fn words(self) -> &'static str {
        match self {
            Self::Stage(stage) => workspaces::stage(stage),
            Self::NotFound => copy::NOT_FOUND,
        }
    }
}

/// A chip, before it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    key: String,
    kind: Kind,
    name: String,
    /// For a chat: the workspace it is in.
    scope: Option<String>,
    pub standing: Option<Standing>,
    /// What a screen reader says for the whole chip.
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Workspace,
    Chat,
}

impl Chip {
    fn workspace(name: &str, standing: Option<Standing>) -> Self {
        Self {
            key: format!("watching-workspace-{name}"),
            kind: Kind::Workspace,
            name: name.to_owned(),
            scope: None,
            standing,
            label: copy::workspace_chip(name, standing.map(Standing::words)),
        }
    }

    fn chat(workspace: &str, thread_id: i64, title: Option<&str>, standing: Option<Standing>) -> Self {
        let name = title.map_or_else(|| copy::chat_number(thread_id), str::to_owned);
        Self {
            key: format!("watching-chat-{thread_id}"),
            kind: Kind::Chat,
            label: copy::chat_chip(&name, workspace, standing.map(Standing::words)),
            name,
            scope: Some(workspace.to_owned()),
            standing,
        }
    }

    /// What an Archductor watches, with where it stands.
    #[must_use]
    pub fn of(app: &AppState, target: &ArchductorTarget) -> Self {
        match target {
            ArchductorTarget::Workspace { workspace } => {
                let standing = app
                    .inventory
                    .workspace(workspace)
                    .and_then(Stage::of)
                    .map_or(Standing::NotFound, Standing::Stage);
                Self::workspace(workspace, Some(standing))
            }
            ArchductorTarget::Chat {
                workspace,
                thread_id,
                title,
            } => Self::chat(
                workspace,
                *thread_id,
                title.as_deref().filter(|title| !title.is_empty()),
                chat_standing(app, *thread_id),
            ),
        }
    }

    /// What is picked in a form, before anything is saved: no state yet.
    #[must_use]
    pub fn picked(selection: &Selection, catalog: &Catalog) -> Vec<Self> {
        let workspaces = selection
            .workspaces()
            .map(|workspace| Self::workspace(workspace, None));
        let chats = selection.chats().map(|(thread_id, workspace)| {
            Self::chat(workspace, thread_id, catalog.title(workspace, thread_id), None)
        });
        workspaces.chain(chats).collect()
    }

    #[must_use]
    pub fn build(&self, ui: &Ui) -> El {
        let theme = &ui.theme;
        let glyph: &'static Icon = match self.kind {
            Kind::Chat => &icons::MESSAGE_CIRCLE,
            Kind::Workspace => &icons::GIT_BRANCH,
        };
        let mut chip = row()
            .items_center()
            .gap(space::SM)
            .px(space::MD)
            .py(space::XS)
            .radius(radius::PILL)
            .border(size::BORDER, theme.border.hairline.into())
            .role("listitem")
            .label(&self.label)
            .child(icon(glyph, size::ICON_SM).color(theme.text.label.into()).a11y_hidden())
            .child(label(&self.name, typography::SMALL_STRONG, theme.text.heading).a11y_hidden());
        if let Some(scope) = &self.scope {
            chip = chip.child(label(scope, typography::SMALL, theme.text.faint).a11y_hidden());
        }
        if let Some(standing) = self.standing {
            if let Standing::Stage(stage) = standing {
                chip = chip.child(ui::stage_dot(ui, stage).a11y_hidden());
            }
            chip = chip.child(
                label(standing.words(), typography::CAPTION, theme.text.label).a11y_hidden(),
            );
        }
        chip.key(&self.key)
    }
}

/// A chat's state is only known for a chat this window has open. Anything
/// else is left unsaid rather than guessed.
pub(super) fn chat_standing(app: &AppState, thread_id: i64) -> Option<Standing> {
    let chat = app.screens.workspace.chat.chat(thread_id)?;
    if !chat.interactions.is_empty() {
        return Some(Standing::Stage(Stage::NeedsYou));
    }
    match chat.generation() {
        Generation::Idle => None,
        Generation::Starting | Generation::Generating => Some(Standing::Stage(Stage::Running)),
    }
}
