//! Answering an ask. The only writer of [`State`](super::State), and the
//! only place an answer is sent from.

use archductor_core::archcar::harness_contract::ProviderInteractionResolution;
use archductor_core::archcar::protocol::ArchcarRequest;
use archductor_core::provider_interactions::ProviderInteractionRecord;
use rune::{LiveRegion, Tx};

use super::super::state::Chat;
use super::super::update::chats;
use super::super::keys;
use super::wizard::Wizard;
use crate::daemon::DaemonError;
use crate::domain::chat::ask;
use crate::domain::chat::tunables::PROMPT_KEY_GRACE;
use crate::domain::chat::AskKind;
use crate::screens::workspace::file_tab;
use crate::state::AppState;
use crate::strings::prompts as copy;

/// Something that happened to the ask of chat `thread_id`.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Send `resolution` as the answer to ask `interaction`.
    Resolve {
        thread_id: i64,
        interaction: String,
        resolution: ProviderInteractionResolution,
    },
    /// The daemon took the answer, or said why not.
    Resolved {
        thread_id: i64,
        interaction: String,
        result: Result<(), DaemonError>,
    },
    /// Pick an option of the question on show, or let go of it.
    PickOption { thread_id: i64, option: usize },
    /// Show the next question, or the one before.
    GoToQuestion { thread_id: i64, forward: bool },
    /// "Next" or "Submit": go on, and send once every question is answered.
    Advance { thread_id: i64 },
    /// Approve the plan that is waiting.
    ApprovePlan { thread_id: i64 },
    /// Send the plan back with what should change. The composer sends this
    /// when the reader replies while a plan is waiting.
    RevisePlan { thread_id: i64, feedback: String },
    /// Open the waiting plan's file beside the chat.
    OpenPlan { thread_id: i64 },
}

/// Apply `msg`.
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Resolve {
            thread_id,
            interaction,
            resolution,
        } => resolve(app, thread_id, interaction, resolution),
        Msg::Resolved {
            thread_id,
            interaction,
            result,
        } => resolved(app, thread_id, &interaction, result),
        Msg::PickOption { thread_id, option } => {
            with_questions(app, thread_id, |wizard, record| {
                wizard.toggle(&record.questions, option);
                None::<()>
            });
        }
        Msg::GoToQuestion { thread_id, forward } => {
            with_questions(app, thread_id, |wizard, record| {
                wizard.go(&record.questions, forward);
                None::<()>
            });
        }
        Msg::Advance { thread_id } => {
            let answer = with_questions(app, thread_id, |wizard, record| {
                let answers = wizard.advance(&record.questions)?;
                Some((record.id.clone(), answers))
            });
            if let Some((interaction, answers)) = answer {
                let resolution = ProviderInteractionResolution::Answer { answers };
                resolve(app, thread_id, interaction, resolution);
            }
        }
        Msg::ApprovePlan { thread_id } => {
            if let Some(interaction) = plan_id(app, thread_id) {
                resolve(app, thread_id, interaction, ProviderInteractionResolution::Approve);
            }
        }
        Msg::RevisePlan {
            thread_id,
            feedback,
        } => {
            let feedback = feedback.trim().to_owned();
            if let Some(interaction) = plan_id(app, thread_id).filter(|_| !feedback.is_empty()) {
                let resolution = ProviderInteractionResolution::Deny {
                    reason: Some(feedback),
                };
                resolve(app, thread_id, interaction, resolution);
            }
        }
        Msg::OpenPlan { thread_id } => open_plan(app, thread_id),
    }
}

/// Run `change` on the wizard of the question banner on show, if there is
/// one and its answer is not already on its way.
fn with_questions<T>(
    app: &mut AppState,
    thread_id: i64,
    change: impl FnOnce(&mut Wizard, &ProviderInteractionRecord) -> Option<T>,
) -> Option<T> {
    let chat = chats(app).chats.get_mut(&thread_id)?;
    let record = ask::banner(&chat.interactions)?;
    if AskKind::of(record) != AskKind::Questions || chat.prompt.sending.is_some() {
        return None;
    }
    change(&mut chat.prompt.wizard, record)
}

fn plan_id(app: &mut AppState, thread_id: i64) -> Option<String> {
    let chat = chats(app).chats.get(&thread_id)?;
    ask::plan(&chat.interactions).map(|record| record.id.clone())
}

fn resolve(
    app: &mut AppState,
    thread_id: i64,
    interaction: String,
    resolution: ProviderInteractionResolution,
) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    let pending = chat.interactions.iter().any(|record| record.id == interaction);
    // One answer at a time: a second press while the first is on its way
    // must not answer the ask behind it.
    if !pending || chat.prompt.sending.is_some() {
        return;
    }
    chat.prompt.sending = Some(interaction.clone());
    chat.prompt.error = None;
    let request = ArchcarRequest::ResolveProviderInteraction {
        interaction_id: interaction.clone(),
        resolution,
    };
    app.daemon.request(request, move |app, response| {
        let result = response.map(|_| ());
        update(
            app,
            Msg::Resolved {
                thread_id,
                interaction,
                result,
            },
        );
    });
}

fn resolved(app: &mut AppState, thread_id: i64, interaction: &str, result: Result<(), DaemonError>) {
    let Some(chat) = chats(app).chats.get_mut(&thread_id) else {
        return;
    };
    match result {
        // The ask leaves the screen when the next read no longer lists it.
        Ok(()) => chat.sync.flush(),
        Err(error) => {
            if chat.prompt.is_sending(interaction) {
                chat.prompt.sending = None;
            }
            // An answer from the machine the app has left: nothing happened.
            if error != DaemonError::Superseded {
                chat.prompt.error = Some(copy::failed(&error.to_string()));
            }
        }
    }
}

fn open_plan(app: &mut AppState, thread_id: i64) {
    let Some(chat) = chats(app).chats.get(&thread_id) else {
        return;
    };
    let Some(record) = ask::plan(&chat.interactions) else {
        return;
    };
    let Some(path) = record.plan_path.clone() else {
        return;
    };
    let workspace = record.workspace.clone();
    file_tab::update(app, file_tab::Msg::Open { workspace, path });
}

/// A read of the chat landed: bring the state in line with the asks it
/// lists.
pub fn read(chat: &mut Chat) {
    let state = &mut chat.prompt;
    let listed = |id: &String| chat.interactions.iter().any(|record| record.id == *id);
    if state.sending.as_ref().is_some_and(|id| !listed(id)) {
        state.sending = None;
    }
    let banner = ask::banner(&chat.interactions);
    let id = banner.map(|record| record.id.as_str());
    if state.wizard_for.as_deref() != id {
        state.wizard = Wizard::new(banner.map_or(0, |record| record.questions.len()));
        state.wizard_for = id.map(str::to_owned);
        state.error = None;
    }
}

/// Once per frame, per chat: hand the keyboard to an ask that has just
/// appeared, and say it aloud. True when something a view reads changed.
pub fn on_tick(chat: &mut Chat, on_screen: bool, clock: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    if chat.prompt.arming.poll(clock, tx) {
        chat.prompt.armed = true;
        changed = true;
    }
    if !on_screen {
        return changed;
    }
    let banner = ask::banner(&chat.interactions);
    let id = banner.map(|record| record.id.as_str());
    if chat.prompt.focused_for.as_deref() != id {
        chat.prompt.focused_for = id.map(str::to_owned);
        if let Some(record) = banner {
            tx.focus(keys::prompt(chat.thread_id), true);
            tx.announce(
                copy::announce(AskKind::of(record), &record.title),
                LiveRegion::Assertive,
            );
            chat.prompt.armed = false;
            chat.prompt.arming.set(PROMPT_KEY_GRACE);
            changed = true;
        }
    }
    let plan = ask::plan(&chat.interactions).map(|record| record.id.as_str());
    if chat.prompt.announced_plan.as_deref() != plan {
        chat.prompt.announced_plan = plan.map(str::to_owned);
        if plan.is_some() {
            tx.announce(copy::announce(AskKind::Plan, ""), LiveRegion::Polite);
        }
    }
    changed
}

/// Whether the banner's shortcut keys may answer it yet.
#[must_use]
pub const fn armed(chat: &Chat) -> bool {
    chat.prompt.armed
}
