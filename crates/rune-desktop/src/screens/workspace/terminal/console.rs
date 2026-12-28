//! Changes to the Setup and Run consoles: reading the prompt, the scripts
//! and the log, starting and stopping, and adding a prompt to a chat.

use archductor_core::archcar::protocol::{
    ArchcarInputKind, ArchcarRequest, ArchcarResponse, ArchcarRunScript,
};
use archductor_core::settings::repository_settings_from_toml;
use rune_kit::AnsiLog;

use super::super::chats;
use super::limits::RUN_LOG_LINES;
use super::scripts::{Pending, RunScript, ScriptKind};
use super::seams::Notice;
use super::state::Prompt;
use super::update::{docks, with_dock};
use crate::daemon::DaemonError;
use crate::expect_response;
use crate::state::AppState;
use crate::strings::terminal as copy;
use crate::update as shell;

pub enum Msg {
    /// Read everything the consoles show.
    Load {
        workspace: String,
    },
    PromptRead {
        workspace: String,
        kind: ScriptKind,
        result: Result<String, DaemonError>,
    },
    ScriptsRead {
        workspace: String,
        result: Result<Vec<ArchcarRunScript>, DaemonError>,
    },
    /// Read which scripts the repository's settings give. They change
    /// whenever the settings do, so this is asked again each time a console
    /// comes on show.
    ReadScripts {
        workspace: String,
    },
    /// The repository's effective settings, as TOML.
    SettingsRead {
        workspace: String,
        result: Result<String, DaemonError>,
    },
    ReadLog {
        workspace: String,
    },
    LogRead {
        workspace: String,
        result: Result<String, DaemonError>,
    },
    Start {
        workspace: String,
        kind: ScriptKind,
    },
    Started {
        workspace: String,
        kind: ScriptKind,
        result: Result<(), DaemonError>,
    },
    Stop {
        workspace: String,
    },
    Stopped {
        workspace: String,
        result: Result<(), DaemonError>,
    },
    AddPromptToChat {
        workspace: String,
        kind: ScriptKind,
    },
    PromptAdded {
        workspace: String,
        kind: ScriptKind,
        result: Result<(), DaemonError>,
    },
}

/// Whether the workspace's run script is running, as the daemon last said.
#[must_use]
pub fn run_is_live(app: &AppState, workspace: &str) -> bool {
    app.inventory
        .workspace(workspace)
        .and_then(|facts| facts.activity)
        .is_some_and(|activity| activity.run_script)
}

pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Load { workspace } => load(app, &workspace),
        Msg::PromptRead {
            workspace,
            kind,
            result,
        } => with_dock(app, &workspace, |dock| {
            dock.console_mut(kind).prompt = match result {
                Ok(prompt) => Prompt::Ready(prompt),
                Err(error) => Prompt::Unavailable(error.to_string()),
            };
        }),
        Msg::ScriptsRead { workspace, result } => with_dock(app, &workspace, |dock| {
            // A failed read keeps the list already shown.
            if let Ok(scripts) = result {
                dock.scripts = scripts.iter().map(RunScript::from_wire).collect();
            }
        }),
        Msg::ReadScripts { workspace } => read_scripts(app, &workspace),
        Msg::SettingsRead { workspace, result } => with_dock(app, &workspace, |dock| {
            // A failed or unreadable answer keeps what was last known. Core's
            // own parser reads it, the one the daemon runs the script from.
            if let Some(settings) = result
                .ok()
                .and_then(|toml| repository_settings_from_toml(&toml).ok())
            {
                dock.setup_configured = settings
                    .scripts
                    .setup
                    .is_some_and(|script| !script.trim().is_empty());
            }
        }),
        Msg::ReadLog { workspace } => read_log(app, workspace),
        Msg::LogRead { workspace, result } => with_dock(app, &workspace, |dock| {
            dock.log.in_flight = false;
            // A failed read keeps the output already shown; the next poll
            // retries.
            if let Ok(text) = result
                && text != dock.log.text
            {
                let mut parsed = AnsiLog::with_max_lines(RUN_LOG_LINES);
                parsed.push(&text);
                parsed.finish();
                dock.log.parsed = parsed;
                dock.log.text = text;
            }
        }),
        Msg::Start { workspace, kind } => start(app, workspace, kind),
        Msg::Started {
            workspace,
            kind,
            result,
        } => {
            let notice = match result {
                Ok(()) => Notice::info(copy::started(kind)),
                Err(error) => Notice::problem(copy::start_failed(kind, &error.to_string())),
            };
            settled(app, workspace, notice);
        }
        Msg::Stop { workspace } => stop(app, workspace),
        Msg::Stopped { workspace, result } => {
            let notice = match result {
                Ok(()) => Notice::info(copy::RUN_STOPPED),
                Err(error) => Notice::problem(copy::stop_failed(&error.to_string())),
            };
            settled(app, workspace, notice);
        }
        Msg::AddPromptToChat { workspace, kind } => add_prompt_to_chat(app, workspace, kind),
        Msg::PromptAdded {
            workspace,
            kind,
            result,
        } => with_dock(app, &workspace, |dock| {
            dock.notice = Some(match result {
                Ok(()) => Notice::info(copy::prompt_added(kind)),
                Err(error) => Notice::problem(copy::prompt_not_added(&error.to_string())),
            });
        }),
    }
}

fn load(app: &mut AppState, workspace: &str) {
    docks(app).dock_mut(workspace);
    for kind in [ScriptKind::Setup, ScriptKind::Run] {
        let request = ArchcarRequest::GetWorkspaceScriptPrompt {
            workspace: workspace.to_owned(),
            kind: kind.wire().to_owned(),
        };
        let workspace = workspace.to_owned();
        app.daemon.request(request, move |app, response| {
            let result = response.and_then(|response| {
                expect_response!(
                    response,
                    ArchcarResponse::WorkspaceScriptPrompt { prompt, .. } => prompt
                )
            });
            update(
                app,
                Msg::PromptRead {
                    workspace,
                    kind,
                    result,
                },
            );
        });
    }
    read_scripts(app, workspace);
    read_log(app, workspace.to_owned());
}

fn read_scripts(app: &mut AppState, workspace: &str) {
    docks(app).dock_mut(workspace);
    // The setup script has no request of its own: it is in the effective
    // settings of the workspace's repository.
    if let Some(repository) = app
        .inventory
        .workspace(workspace)
        .map(|facts| facts.repository.clone())
    {
        let request = ArchcarRequest::GetSettings {
            repository: Some(repository),
        };
        let owner = workspace.to_owned();
        app.daemon.request(request, move |app, response| {
            let result = response.and_then(|response| {
                expect_response!(response, ArchcarResponse::Settings { toml, .. } => toml)
            });
            update(
                app,
                Msg::SettingsRead {
                    workspace: owner,
                    result,
                },
            );
        });
    }
    let request = ArchcarRequest::GetWorkspaceRunScripts {
        workspace: workspace.to_owned(),
    };
    let owner = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(
                response,
                ArchcarResponse::WorkspaceRunScripts { scripts, .. } => scripts
            )
        });
        update(
            app,
            Msg::ScriptsRead {
                workspace: owner,
                result,
            },
        );
    });
}

fn read_log(app: &mut AppState, workspace: String) {
    let dock = docks(app).dock_mut(&workspace);
    if dock.log.in_flight {
        return;
    }
    dock.log.in_flight = true;
    let request = ArchcarRequest::GetRunLog {
        workspace: workspace.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let result = response
            .and_then(|response| expect_response!(response, ArchcarResponse::RunLog { log, .. } => log));
        update(app, Msg::LogRead { workspace, result });
    });
}

fn start(app: &mut AppState, workspace: String, kind: ScriptKind) {
    let dock = docks(app).dock_mut(&workspace);
    if dock.pending.is_some() {
        return;
    }
    dock.pending = Some(Pending::Starting(kind));
    let request = match kind {
        ScriptKind::Setup => ArchcarRequest::StartWorkspaceSetup {
            workspace: workspace.clone(),
        },
        ScriptKind::Run => ArchcarRequest::StartWorkspaceRun {
            workspace: workspace.clone(),
        },
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceProcessStarted { .. } => ())
        });
        update(
            app,
            Msg::Started {
                workspace,
                kind,
                result,
            },
        );
    });
}

fn stop(app: &mut AppState, workspace: String) {
    let dock = docks(app).dock_mut(&workspace);
    if dock.pending.is_some() {
        return;
    }
    dock.pending = Some(Pending::Stopping);
    let request = ArchcarRequest::StopWorkspaceRun {
        workspace: workspace.clone(),
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceProcessStopped { .. } => ())
        });
        update(app, Msg::Stopped { workspace, result });
    });
}

/// A start or stop was answered. Whether the script is live is the daemon's
/// to say, so ask; and read the log, which a stop may have just finished.
fn settled(app: &mut AppState, workspace: String, notice: Notice) {
    with_dock(app, &workspace, |dock| {
        dock.pending = None;
        dock.notice = Some(notice);
    });
    shell::update(app, shell::Msg::Refresh);
    read_log(app, workspace);
}

fn add_prompt_to_chat(app: &mut AppState, workspace: String, kind: ScriptKind) {
    // The chat the workspace's pane has on show, and the agent it talks to.
    let chat = app.inventory.workspace(&workspace).map(|facts| facts.id).and_then(|id| {
        let chats = app.screens.workspace.chats.get(&id)?;
        chats::selected(app, chats, id).map(|chat| (chat.id.0, chat.agent))
    });
    let dock = docks(app).dock_mut(&workspace);
    let prompt = dock.console(kind).prompt.text().trim().to_owned();
    if prompt.is_empty() {
        return;
    }
    let Some((thread_id, agent)) = chat else {
        dock.notice = Some(Notice::info(copy::OPEN_A_CHAT_FIRST));
        return;
    };
    let request = ArchcarRequest::QueueChatInput {
        thread_id,
        visible_input: Some(prompt.clone()),
        input: prompt,
        kind: ArchcarInputKind::User,
        session_kind: agent,
        verbatim: false,
        from_agent: false,
    };
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::QueuedChatInput { .. } => ())
        });
        update(
            app,
            Msg::PromptAdded {
                workspace,
                kind,
                result,
            },
        );
    });
}
