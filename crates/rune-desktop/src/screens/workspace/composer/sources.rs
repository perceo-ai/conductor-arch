//! What the composer reads from the daemon: commands, agents, a
//! workspace's paths, and how full a chat's context is.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use super::super::files::Files;
use super::state::{Agent, Mentionable};
use crate::domain::fuzzy::Memo;
use crate::expect_response;
use crate::state::AppState;

/// Read this machine's commands and skills.
pub fn load_skills(app: &mut AppState) {
    if !app.screens.workspace.composer.skills.begin() {
        return;
    }
    app.daemon.request(ArchcarRequest::ListSkills, |app, response| {
        let skills = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::Skills { skills } => skills)
        });
        if app.screens.workspace.composer.skills.finish(skills) {
            load_skills(app);
        }
    });
}

/// Read the agents this machine can start a chat with.
pub fn load_agents(app: &mut AppState) {
    if !app.screens.workspace.composer.agents.begin() {
        return;
    }
    app.daemon.request(ArchcarRequest::ListAgentProviders, |app, response| {
        let agents = response
            .and_then(|response| {
                expect_response!(response, ArchcarResponse::AgentProviders { providers } => providers)
            })
            .map(|providers| {
                providers
                    .into_iter()
                    .filter(|provider| provider.launchable)
                    .map(|provider| Agent {
                        kind: SessionKind::new(&provider.provider_key),
                        name: provider.display_name,
                    })
                    .collect()
            });
        if app.screens.workspace.composer.agents.finish(agents) {
            load_agents(app);
        }
    });
}

/// Read the paths of `workspace`, for file mentions.
pub fn load_files(app: &mut AppState, workspace: &str) {
    let files = &mut app.screens.workspace.composer.files;
    if !files.entry(workspace.to_owned()).or_default().begin() {
        return;
    }
    let request = ArchcarRequest::ListWorkspaceFiles {
        workspace: workspace.to_owned(),
    };
    let workspace = workspace.to_owned();
    app.daemon.request(request, move |app, response| {
        let paths = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceFiles { files, truncated, .. } => Mentionable {
                files: Files { paths: files, truncated },
                offered: Memo::default(),
            })
        });
        let files = &mut app.screens.workspace.composer.files;
        if files.entry(workspace.clone()).or_default().finish(paths) {
            load_files(app, &workspace);
        }
    });
}

/// Read how much of its context window chat `thread_id` has used: the
/// figure on its newest message that has one.
pub fn load_context_used(app: &mut AppState, thread_id: i64) {
    let composer = &mut app.screens.workspace.composer;
    if !composer.chat_mut(thread_id).context_used.begin() {
        return;
    }
    let request = ArchcarRequest::GetSessionMessages { thread_id };
    app.daemon.request(request, move |app, response| {
        let used = response
            .and_then(|response| {
                expect_response!(response, ArchcarResponse::SessionMessages { messages, .. } => messages)
            })
            .map(|messages| {
                let mut newest_first = messages.iter().rev();
                newest_first.find_map(|message| message.context_usage.as_ref()?.percent)
            });
        let composer = &mut app.screens.workspace.composer;
        if composer.chat_mut(thread_id).context_used.finish(used) {
            load_context_used(app, thread_id);
        }
    });
}
