//! What the composer of one chat shows, worked out from state.

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::agent_tools::login_command;
use archductor_core::session_kind::SessionKind;
use archductor_core::turn_stop::TurnStopCause;

use super::limits::MENU_ROWS;
use super::mention::{self, Choice, Kind, Mentionable};
use super::state::{Agent, DraftKey};
use crate::domain::chat::{Effort, Generation, SessionFacts};
use crate::domain::models;
use crate::domain::{ChatId, WorkspaceId};
use crate::screens::workspace::chat::{Limit, Phase};
use crate::screens::workspace::ChatSummary;
use crate::screens::workspace::chat_tabs::stopped;
use crate::state::AppState;

/// The chat a composer writes to, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub thread_id: i64,
    /// The open workspace the chat belongs to. `None` for the chat of an
    /// Archductor, whose home is a workspace no pane can show.
    pub workspace_id: Option<WorkspaceId>,
    /// The name every request about the chat is given.
    pub workspace: String,
    pub agent: SessionKind,
    /// The live agent session, when there is one.
    pub session: Option<SessionFacts>,
    pub model: Option<String>,
    pub effort: Effort,
    pub fast: bool,
}

/// Where chat `thread_id` lives: among the chats of the open panes, or
/// else as the chat of an Archductor.
fn home(app: &AppState, thread_id: i64) -> Option<(Option<WorkspaceId>, String, ChatSummary)> {
    let lists = &app.screens.workspace.chats;
    let open = lists.iter().find_map(|(workspace, chats)| {
        let mut threads = chats.threads.iter();
        Some((*workspace, threads.find(|thread| thread.id == ChatId(thread_id))?))
    });
    if let Some((workspace_id, summary)) = open {
        let mut listed = app.inventory.workspaces().iter();
        let workspace = listed.find(|facts| facts.id == workspace_id)?.name.clone();
        return Some((Some(workspace_id), workspace, summary.clone()));
    }
    let (workspace, summary) = crate::screens::archductor::chat_home(app, thread_id)?;
    Some((None, workspace, summary))
}

/// Find chat `thread_id` among the chats of the open panes and the
/// Archductors.
#[must_use]
pub fn target(app: &AppState, thread_id: i64) -> Option<Target> {
    let (workspace_id, workspace, summary) = home(app, thread_id)?;
    let chat = app.screens.workspace.chat.chat(thread_id);
    let owed = app.screens.workspace.composer.chat(thread_id).map(|chat| &chat.owed);
    let agent = summary.agent;
    let model = owed
        .and_then(|owed| owed.model.clone())
        .or(summary.model)
        .or_else(|| models::default_model(agent.as_str()).map(|model| model.id.clone()));
    Some(Target {
        thread_id,
        workspace_id,
        workspace,
        agent,
        session: chat.and_then(|chat| chat.session),
        model,
        effort: owed
            .and_then(|owed| owed.effort)
            .or(summary.effort)
            .unwrap_or_default(),
        fast: owed.and_then(|owed| owed.fast).unwrap_or(summary.fast),
    })
}

/// What is in the input of chat `thread_id` on the machine in use: its draft,
/// or the queued message being edited.
#[must_use]
pub fn draft_key(app: &AppState, thread_id: i64) -> DraftKey {
    let editing = app.screens.workspace.composer.editing(thread_id);
    (app.daemon.identity(), thread_id, editing.map(|editing| editing.queue_id))
}

/// Whether there is anything in the input of chat `thread_id` to send.
#[must_use]
pub fn can_send(app: &AppState, thread_id: i64) -> bool {
    let composer = &app.screens.workspace.composer;
    !composer.draft(&draft_key(app, thread_id)).is_blank()
}

/// Whether a turn is running in chat `thread_id` that could be stopped.
#[must_use]
pub fn can_stop(app: &AppState, thread_id: i64) -> bool {
    let chat = app.screens.workspace.chat.chat(thread_id);
    chat.is_some_and(|chat| chat.session.is_some() && chat.generation() == Generation::Generating)
}

/// Whether the composer's one button is Stop: a turn is running and there
/// is nothing typed to send. In every other case it is Send, or Save for a
/// queued message.
#[must_use]
pub fn shows_stop(app: &AppState, thread_id: i64) -> bool {
    let editing = app.screens.workspace.composer.editing(thread_id).is_some();
    can_stop(app, thread_id) && !can_send(app, thread_id) && !editing
}

/// The plan waiting for approval, by the id of its request. While there is
/// one, what is typed next is what to change in it.
#[must_use]
pub fn pending_plan(app: &AppState, thread_id: i64) -> Option<String> {
    let chat = app.screens.workspace.chat.chat(thread_id)?;
    let mut waiting = chat.interactions.iter();
    waiting
        .find(|interaction| interaction.kind == ProviderInteractionKind::PlanApproval)
        .map(|interaction| interaction.id.clone())
}

/// How the agent session failed, if it did.
#[must_use]
pub fn session_failure(app: &AppState, thread_id: i64) -> Option<&str> {
    match &app.screens.workspace.chat.chat(thread_id)?.phase {
        Phase::Failed(message) | Phase::Limited(message) => Some(message),
        Phase::Ready | Phase::Launching => None,
    }
}

/// The usage limit that stops the chat, which has a card of its own.
#[must_use]
pub fn limit(app: &AppState, thread_id: i64) -> Option<&Limit> {
    app.screens.workspace.chat.chat(thread_id)?.usage_limit.as_ref()
}

/// What the banner says about the agent session. The failure of a turn that
/// a usage limit refused is left to the card about the limit, if there is one.
/// Any other failure shows beside that card.
#[must_use]
pub fn shown_failure(app: &AppState, thread_id: i64) -> Option<&str> {
    let phase = &app.screens.workspace.chat.chat(thread_id)?.phase;
    if matches!(phase, Phase::Limited(_)) && limit(app, thread_id).is_some() {
        return None;
    }
    session_failure(app, thread_id)
}

/// The command that signs in to the chat's agent, when the chat stopped
/// because that is needed and its workspace has a terminal to run it in.
#[must_use]
pub fn sign_in(app: &AppState, target: &Target) -> Option<&'static str> {
    target.workspace_id?;
    let cause = stopped::cause(app, ChatId(target.thread_id))?;
    (cause == TurnStopCause::SignIn).then(|| login_command(target.agent.as_str()))?
}

/// An open mention menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    pub kind: Kind,
    pub choices: Vec<Choice>,
    /// The highlighted row, which Return picks. `None` when what is typed
    /// is a whole number no row has: Return sends the message then.
    pub cursor: Option<usize>,
    /// The mention the pick replaces, as bytes of the draft's text.
    pub range: std::ops::Range<usize>,
    /// How many files were searched, when the workspace has more.
    pub files_cut: Option<usize>,
}

/// The mention menu of `target`'s composer, when it has anything to offer.
#[must_use]
pub fn menu(app: &AppState, target: &Target) -> Option<Menu> {
    let composer = &app.screens.workspace.composer;
    let state = composer.chat(target.thread_id);
    if state.is_some_and(|state| state.menu_dismissed) {
        return None;
    }
    let trigger = composer.draft(&draft_key(app, target.thread_id)).trigger()?;
    let mut files_cut = None;
    let mut only_guesses = false;
    let choices = match trigger.kind {
        Kind::File => {
            let open = app.screens.workspace.terminal.outputs(&target.workspace);
            let mut choices = mention::terminals(&open, &trigger.query);
            let files = composer.files.get(&target.workspace);
            if let Some(known) = files.and_then(|files| files.value()) {
                let paths = &known.files.paths;
                files_cut = known.files.truncated.then_some(paths.len());
                choices.extend(
                    known
                        .offered
                        .get(&trigger.query, || mention::files(paths, &trigger.query)),
                );
            }
            choices.truncate(MENU_ROWS);
            choices
        }
        Kind::PullRequest => {
            let known = mentionable(app, &target.workspace);
            only_guesses = mention::is_unknown_number(&known, &trigger.query);
            mention::pull_requests(&known, &trigger.query)
        }
        Kind::Command => mention::commands(
            composer.skills.value()?,
            target.agent.as_str(),
            &trigger.query,
        ),
    };
    if choices.is_empty() {
        return None;
    }
    let cursor = state
        .and_then(|state| state.menu_cursor)
        .or((!only_guesses).then_some(0))
        .map(|cursor| cursor.min(choices.len() - 1));
    Some(Menu {
        kind: trigger.kind,
        choices,
        cursor,
        range: trigger.range,
        files_cut,
    })
}

/// Every pull request of a workspace, as a chat in `workspace` sees them.
fn mentionable<'a>(app: &'a AppState, workspace: &str) -> Vec<Mentionable<'a>> {
    let inventory = &app.inventory;
    let own = inventory.workspace_summary(workspace).map(|home| &home.repository_name);
    let known = inventory.workspaces().iter().filter_map(|facts| {
        let summary = inventory.workspace_summary(&facts.name)?;
        Some(Mentionable {
            pull_request: facts.pull_request.as_ref()?,
            url: summary.pull_request_url.as_deref()?,
            workspace: &facts.name,
            is_own: own == Some(&summary.repository_name),
        })
    });
    known.collect()
}

/// One row of the agent and model list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOption {
    pub agent: SessionKind,
    /// `None` for an agent that offers no choice of model.
    pub model: Option<String>,
    pub agent_name: String,
    pub model_name: Option<String>,
}

/// Every agent and model a chat could run: the daemon's agents, each with
/// the models the catalogue lists for it. Until the daemon has answered,
/// the chat's own agent.
#[must_use]
pub fn model_options(app: &AppState, target: &Target) -> Vec<ModelOption> {
    let own = [Agent {
        kind: target.agent,
        name: target.agent.display_name().to_owned(),
    }];
    let listed = app.screens.workspace.composer.agents.value();
    let agents = listed.map_or(&own[..], Vec::as_slice);
    let mut options = Vec::new();
    for agent in agents {
        let offered = models::models(agent.kind.as_str());
        if offered.is_empty() {
            options.push(ModelOption {
                agent: agent.kind,
                model: None,
                agent_name: agent.name.clone(),
                model_name: None,
            });
        }
        options.extend(offered.iter().map(|model| ModelOption {
            agent: agent.kind,
            model: Some(model.id.clone()),
            agent_name: agent.name.clone(),
            model_name: Some(model.label.clone()),
        }));
    }
    options
}

/// Whether `agent` can be told to ask before each tool. The daemon's
/// registry does not say, so this is the one agent known to
/// (`docs/rune/CLEANUP.md`, "Composer").
#[must_use]
pub fn can_ask_first(agent: SessionKind) -> bool {
    agent == SessionKind::CLAUDE
}
