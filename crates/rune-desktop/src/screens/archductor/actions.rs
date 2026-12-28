//! An Archductor's status on its page, and behind it what it did lately.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::archductor_actions::{ArchductorAction, ArchductorActionKind as Kind};
use archductor_core::archductors::Archductor;
use rune::{El, Icon, icon};
use rune_kit::{Button, ButtonVariant};

use super::chips::{Standing, chat_standing};
use crate::daemon::DaemonError;
use crate::domain::Stage;
use crate::expect_response;
use crate::screens::workspace::alerts;
use crate::state::{AppState, Route};
use crate::strings::archductor as copy;
use crate::strings::workspaces;
use crate::theme::size;
use crate::ui::menu::{Entry, Item, Menu};
use crate::ui::{self, Ui, icons};
use crate::update as shell;

const KEY: &str = "archductor-status";

/// What one Archductor did lately, as last read.
#[derive(Debug, Default)]
pub struct Latest {
    of: i64,
    /// `None` until the first answer.
    read: Option<Result<Vec<ArchductorAction>, DaemonError>>,
}

/// Where the Archductor stands, as a button that opens its latest actions.
pub fn status(app: &AppState, ui: &mut Ui, archductor: &Archductor) -> El {
    let id = archductor.id;
    let (word, color) = match chat_standing(app, archductor.thread_id) {
        Some(Standing::Stage(stage)) => {
            let word = match stage {
                Stage::NeedsYou => workspaces::NEEDS_YOU,
                _ => workspaces::RUNNING,
            };
            (word, ui::stage_color(&ui.theme, stage))
        }
        _ => (copy::IDLE, ui.theme.text.faint),
    };
    let button = Button::new(word)
        .variant(ButtonVariant::Ghost)
        .leading_with(move |_| icon(&icons::CIRCLE_DOT, size::ICON_SM).color(color.into()))
        .help(copy::ACTIONS)
        .build(&ui.kit)
        .label(copy::status(word));
    Menu::new(KEY, copy::ACTIONS)
        .on_open(move |app| load(app, id))
        .entry(Entry::Heading(copy::ACTIONS.to_owned()))
        .entries(entries(app, id))
        .build(app, ui, button)
}

fn entries(app: &AppState, id: i64) -> Vec<Entry> {
    let latest = &app.screens.archductor.latest;
    let note = |key: &str, text: &str| vec![Item::new(key, text, |_| {}).disabled(true).into()];
    match latest.read.as_ref().filter(|_| latest.of == id) {
        None => note("loading", copy::ACTIONS_LOADING),
        Some(Ok(actions)) if actions.is_empty() => note("none", copy::ACTIONS_NONE),
        Some(Ok(actions)) => actions.iter().map(|action| entry(app, action)).collect(),
        Some(Err(error)) => vec![
            Item::new("failed", copy::ACTIONS_FAILED, |_| {})
                .description(&error.to_string())
                .disabled(true)
                .into(),
        ],
    }
}

fn entry(app: &AppState, action: &ArchductorAction) -> Entry {
    let place: Vec<&str> = action
        .chat_title
        .as_deref()
        .into_iter()
        .chain(action.workspace.as_deref())
        .collect();
    let more = action.detail.as_deref().map(|detail| match action.kind {
        Kind::RenamedWorkspace | Kind::RenamedChat => copy::renamed_from(detail),
        _ => copy::quoted(detail),
    });
    let detail = copy::action_detail(&place, &ui::ago(&action.at), more.as_deref());
    let workspace = action
        .workspace
        .clone()
        .filter(|name| app.inventory.workspace(name).is_some());
    let thread_id = action.thread_id;
    let leads_nowhere = thread_id.is_none() && workspace.is_none();
    let item = Item::new(
        &action.id.to_string(),
        action.kind.words(),
        move |app| match (thread_id, &workspace) {
            (Some(thread_id), workspace) => {
                alerts::open_chat(app, thread_id, workspace.as_deref());
            }
            (None, Some(name)) => {
                let route = Route::Workspace { name: name.clone() };
                shell::update(app, shell::Msg::Navigate(route));
            }
            (None, None) => {}
        },
    );
    item.icon(glyph(action.kind))
        .description(&detail)
        .disabled(leads_nowhere)
        .into()
}

const fn glyph(kind: Kind) -> &'static Icon {
    match kind {
        Kind::SentMessage | Kind::AnsweredQuestion => &icons::MESSAGE_CIRCLE,
        Kind::OpenedChat | Kind::ReopenedChat | Kind::CreatedWorkspace => &icons::PLUS,
        Kind::RenamedWorkspace | Kind::RenamedChat => &icons::PENCIL,
        Kind::ArchivedWorkspace | Kind::ClosedChat | Kind::RestoredWorkspace => &icons::HISTORY,
        Kind::DeletedWorkspace => &icons::CIRCLE_X,
        Kind::StartedAgent => &icons::PLAY,
        Kind::StoppedAgent | Kind::InterruptedAgent | Kind::StoppedShipping => &icons::SQUARE,
        Kind::Other => &icons::CIRCLE_DOT,
    }
}

/// Read what `id` did lately. What was read before stays until the answer.
fn load(app: &mut AppState, id: i64) {
    let latest = &mut app.screens.archductor.latest;
    if latest.of != id {
        *latest = Latest { of: id, read: None };
    }
    let request = ArchcarRequest::ListArchductorActions { id, limit: None };
    app.daemon.request(request, move |app, response| {
        let read = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::ArchductorActions { actions, .. } => actions)
        });
        let latest = &mut app.screens.archductor.latest;
        // Another Archductor's menu was opened since.
        if latest.of == id && !matches!(read, Err(DaemonError::Superseded)) {
            latest.read = Some(read);
        }
    });
}
