//! `archductor archductor …`: Archductors from the command line, the same
//! operations the desktop sidebar offers (create, rename, delete, assign
//! targets, pause) plus talking to one and reading its chat.

use anyhow::{Context, Result};
use archductor_core::archcar::client::ArchcarClient;
use archductor_core::archcar::protocol::{ArchcarInputKind, ArchcarRequest, ArchcarResponse};
use archductor_core::archductor_actions::{ArchductorAction, ArchductorActionKind};
use archductor_core::archductor_decisions::{ArchductorDecision, DecisionReply};
use archductor_core::archductors::{
    acting_archductor, resolve_archductor, targets_summary, Archductor, ArchductorTarget,
    ArchductorTargetSpec,
};
use archductor_core::chat_transcript::rfc3339_from_ms;
use archductor_core::paths::AppPaths;
use archductor_core::workspace::{SessionKind, Workspace, WorkspaceStore};
use clap::Subcommand;

use crate::observe;

#[derive(Debug, Subcommand)]
pub enum ArchductorCommand {
    /// Every Archductor, with what it watches.
    List {
        #[arg(long)]
        json: bool,
    },
    /// One Archductor: its chat, folder, targets and whether updates are paused.
    Show {
        /// Id or name.
        archductor: String,
        #[arg(long)]
        json: bool,
    },
    /// What an Archductor did lately, newest first.
    Actions {
        /// Id or name.
        archductor: String,
        #[arg(long, default_value_t = archductor_core::archductor_actions::SHOWN)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Create an Archductor: a manager chat that belongs to no workspace.
    Create {
        name: String,
        /// Agent provider (claude, codex, or any managed provider).
        #[arg(long)]
        provider: Option<String>,
        /// Model its chat starts on. Defaults to the provider's own choice.
        #[arg(long)]
        model: Option<String>,
        /// Watch every chat in this workspace. Repeatable.
        #[arg(long = "workspace", value_name = "WORKSPACE")]
        workspaces: Vec<String>,
        /// Watch this one chat, by thread id. Repeatable.
        #[arg(long = "chat", value_name = "THREAD_ID")]
        chats: Vec<i64>,
        /// First message to send it, which starts the agent.
        #[arg(long)]
        message: Option<String>,
    },
    Rename {
        archductor: String,
        name: String,
    },
    /// Close the Archductor's chat and drop its targets. Nothing it watched is
    /// touched.
    Delete {
        archductor: String,
    },
    /// Add targets.
    Watch {
        archductor: String,
        #[arg(long = "workspace", value_name = "WORKSPACE")]
        workspaces: Vec<String>,
        #[arg(long = "chat", value_name = "THREAD_ID")]
        chats: Vec<i64>,
    },
    /// Remove targets (`--all` clears them).
    Unwatch {
        archductor: String,
        #[arg(long = "workspace", value_name = "WORKSPACE")]
        workspaces: Vec<String>,
        #[arg(long = "chat", value_name = "THREAD_ID")]
        chats: Vec<i64>,
        #[arg(long, conflicts_with_all = ["workspaces", "chats"])]
        all: bool,
    },
    /// Stop watch updates; targets stay assigned.
    Pause {
        archductor: String,
    },
    /// Resume watch updates.
    Resume {
        archductor: String,
    },
    /// Send the Archductor a message (queued behind a busy turn).
    Send {
        archductor: String,
        #[arg(required = true, trailing_var_arg = true)]
        message: Vec<String>,
    },
    /// What Archductors wait for the person to decide.
    Decisions {
        /// Id or name. Every Archductor when left out.
        archductor: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Put a decision before the person, as an Archductor. The reply arrives
    /// in its chat.
    Ask {
        archductor: String,
        question: String,
        /// What the person needs to know to decide.
        #[arg(long)]
        detail: Option<String>,
        /// An answer to choose from. Repeatable.
        #[arg(long = "option", value_name = "ANSWER")]
        options: Vec<String>,
    },
    /// Answer a decision, with one of its options or in your own words.
    Answer {
        /// The number `decisions` shows.
        decision: i64,
        #[arg(required = true, trailing_var_arg = true)]
        answer: Vec<String>,
    },
    /// Say something about a decision. It stays open.
    Comment {
        decision: i64,
        #[arg(required = true, trailing_var_arg = true)]
        comment: Vec<String>,
    },
    /// Leave a decision aside. The Archductor is told not to wait for it.
    Ignore {
        decision: i64,
    },
    /// Take back a decision an Archductor asked for.
    Withdraw {
        archductor: String,
        decision: i64,
    },
    /// Read the Archductor's chat as turns, like `archductor chat`.
    Chat {
        archductor: String,
        #[arg(long, default_value_t = 2, value_name = "K")]
        tail: usize,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        full: bool,
    },
}

fn request(client: &ArchcarClient, request: ArchcarRequest) -> Result<ArchcarResponse> {
    match client.send(request)? {
        ArchcarResponse::Error { message } => anyhow::bail!(message),
        other => Ok(other),
    }
}

fn list(client: &ArchcarClient) -> Result<Vec<Archductor>> {
    match request(client, ArchcarRequest::ListArchductors {})? {
        ArchcarResponse::Archductors { archductors } => Ok(archductors),
        other => anyhow::bail!("unexpected archcar response: {other:?}"),
    }
}

fn resolve(client: &ArchcarClient, reference: &str) -> Result<Archductor> {
    resolve_archductor(&list(client)?, reference)
}

fn one(response: ArchcarResponse) -> Result<Archductor> {
    match response {
        ArchcarResponse::Archductor { archductor } => Ok(archductor),
        other => anyhow::bail!("unexpected archcar response: {other:?}"),
    }
}

fn specs(workspaces: Vec<String>, chats: Vec<i64>) -> Vec<ArchductorTargetSpec> {
    workspaces
        .into_iter()
        .map(|workspace| ArchductorTargetSpec::Workspace { workspace })
        .chain(
            chats
                .into_iter()
                .map(|thread_id| ArchductorTargetSpec::Chat { thread_id }),
        )
        .collect()
}

/// The current targets as specs, so an add or remove can send the whole list.
fn current_specs(archductor: &Archductor) -> Vec<ArchductorTargetSpec> {
    archductor
        .targets
        .iter()
        .map(|target| match target {
            ArchductorTarget::Workspace { workspace } => ArchductorTargetSpec::Workspace {
                workspace: workspace.clone(),
            },
            ArchductorTarget::Chat { thread_id, .. } => ArchductorTargetSpec::Chat {
                thread_id: *thread_id,
            },
        })
        .collect()
}

pub fn render_line(archductor: &Archductor) -> String {
    format!(
        "{id}\t{name}\t{provider}\tupdates={watch}\twatching: {targets}",
        id = archductor.id,
        name = archductor.name,
        provider = archductor.provider,
        watch = if archductor.watch_paused {
            "paused"
        } else {
            "on"
        },
        targets = targets_summary(&archductor.targets),
    )
}

fn render_detail(archductor: &Archductor) -> String {
    let mut out = format!(
        "{name} (id {id})\nprovider: {provider}\nchat: thread {thread} in {home}\nfolder: {dir}\nupdates: {watch}\n",
        name = archductor.name,
        id = archductor.id,
        provider = archductor.provider,
        thread = archductor.thread_id,
        home = archductor.workspace,
        dir = archductor.directory,
        watch = if archductor.watch_paused { "paused" } else { "on" },
    );
    if archductor.targets.is_empty() {
        out.push_str("targets: none\n");
    } else {
        out.push_str("targets:\n");
        for target in &archductor.targets {
            out.push_str(&format!("  - {}\n", target.label()));
        }
    }
    if !archductor.decisions.is_empty() {
        out.push_str("decisions for you:\n");
        for decision in &archductor.decisions {
            out.push_str(&render_decision(decision));
        }
    }
    out
}

/// `  4  Merge now?`, then its detail and its options, each indented.
fn render_decision(decision: &ArchductorDecision) -> String {
    let mut out = format!("  {}\t{}\n", decision.id, decision.question);
    for line in decision.detail.iter().flat_map(|detail| detail.lines()) {
        out.push_str(&format!("\t{line}\n"));
    }
    for option in &decision.options {
        out.push_str(&format!("\t- {option}\n"));
    }
    out
}

/// `2026-12-28T10:00:00Z  Sent a message  berlin · Fix login (#4)  Please rebase`.
pub fn render_action(action: &ArchductorAction) -> String {
    let at = action
        .at
        .parse::<u64>()
        .map_or_else(|_| action.at.clone(), |at| rfc3339_from_ms(at * 1000));
    let chat = match (&action.chat_title, action.thread_id) {
        (Some(title), Some(id)) => Some(format!("{title} (#{id})")),
        (Some(title), None) => Some(title.clone()),
        (None, id) => id.map(|id| format!("#{id}")),
    };
    let place: Vec<String> = action.workspace.clone().into_iter().chain(chat).collect();
    let mut line = format!("{at}\t{}\t{}", action.kind.words(), place.join(" \u{b7} "));
    if let Some(detail) = &action.detail {
        line.push('\t');
        line.push_str(detail);
    }
    line
}

/// Note what an Archductor's own command did to a workspace. Commands that
/// go through the daemon are noted there; these change the store directly.
/// Failing to note it never fails the command.
pub fn note_workspace_action(
    store: &WorkspaceStore,
    kind: ArchductorActionKind,
    workspace: &Workspace,
    detail: Option<&str>,
) {
    let Some(id) = acting_archductor() else {
        return;
    };
    let noted = store.note_archductor_action(id, kind, workspace.id, &workspace.name, detail);
    if let Err(err) = noted {
        eprintln!("warning: could not note this action: {err:#}");
    }
}

fn print_one(archductor: &Archductor, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(archductor)?);
    } else {
        print!("{}", render_detail(archductor));
    }
    Ok(())
}

pub fn run(paths: &AppPaths, command: ArchductorCommand) -> Result<()> {
    let client = ArchcarClient::from_paths(paths);
    match command {
        ArchductorCommand::List { json } => {
            let all = list(&client)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&all)?);
            } else if all.is_empty() {
                println!(
                    "No Archductors yet. Create one with `archductor archductor create <name>`."
                );
            } else {
                for archductor in &all {
                    println!("{}", render_line(archductor));
                }
            }
        }
        ArchductorCommand::Show { archductor, json } => {
            print_one(&resolve(&client, &archductor)?, json)?;
        }
        ArchductorCommand::Actions {
            archductor,
            limit,
            json,
        } => {
            let id = resolve(&client, &archductor)?.id;
            let limit = Some(limit);
            let actions =
                match request(&client, ArchcarRequest::ListArchductorActions { id, limit })? {
                    ArchcarResponse::ArchductorActions { actions, .. } => actions,
                    other => anyhow::bail!("unexpected archcar response: {other:?}"),
                };
            if json {
                println!("{}", serde_json::to_string_pretty(&actions)?);
            } else if actions.is_empty() {
                println!("It has done nothing yet.");
            } else {
                for action in &actions {
                    println!("{}", render_action(action));
                }
            }
        }
        ArchductorCommand::Create {
            name,
            provider,
            model,
            workspaces,
            chats,
            message,
        } => {
            let created = one(request(
                &client,
                ArchcarRequest::CreateArchductor {
                    name,
                    provider,
                    model,
                    targets: specs(workspaces, chats),
                    message,
                },
            )?)?;
            println!("created {}", render_line(&created));
        }
        ArchductorCommand::Rename { archductor, name } => {
            let id = resolve(&client, &archductor)?.id;
            let renamed = one(request(
                &client,
                ArchcarRequest::RenameArchductor { id, name },
            )?)?;
            println!("renamed {}", render_line(&renamed));
        }
        ArchductorCommand::Delete { archductor } => {
            let id = resolve(&client, &archductor)?.id;
            let deleted = one(request(&client, ArchcarRequest::DeleteArchductor { id })?)?;
            println!(
                "deleted {} (its chat is closed; the workspaces and chats it watched are unchanged)",
                deleted.name
            );
        }
        ArchductorCommand::Watch {
            archductor,
            workspaces,
            chats,
        } => {
            let found = resolve(&client, &archductor)?;
            anyhow::ensure!(
                !workspaces.is_empty() || !chats.is_empty(),
                "name at least one --workspace or --chat to watch"
            );
            let mut targets = current_specs(&found);
            for spec in specs(workspaces, chats) {
                if !targets.contains(&spec) {
                    targets.push(spec);
                }
            }
            let updated = one(request(
                &client,
                ArchcarRequest::SetArchductorTargets {
                    id: found.id,
                    targets,
                },
            )?)?;
            println!("{}", render_line(&updated));
        }
        ArchductorCommand::Unwatch {
            archductor,
            workspaces,
            chats,
            all,
        } => {
            let found = resolve(&client, &archductor)?;
            anyhow::ensure!(
                all || !workspaces.is_empty() || !chats.is_empty(),
                "name a --workspace or --chat to stop watching, or pass --all"
            );
            let remove = specs(workspaces, chats);
            let targets = if all {
                Vec::new()
            } else {
                current_specs(&found)
                    .into_iter()
                    .filter(|spec| !remove.contains(spec))
                    .collect()
            };
            let updated = one(request(
                &client,
                ArchcarRequest::SetArchductorTargets {
                    id: found.id,
                    targets,
                },
            )?)?;
            println!("{}", render_line(&updated));
        }
        ArchductorCommand::Pause { archductor } => {
            set_paused(&client, &archductor, true)?;
        }
        ArchductorCommand::Resume { archductor } => {
            set_paused(&client, &archductor, false)?;
        }
        ArchductorCommand::Send {
            archductor,
            message,
        } => {
            let found = resolve(&client, &archductor)?;
            let input = message.join(" ");
            anyhow::ensure!(!input.trim().is_empty(), "the message is empty");
            request(
                &client,
                ArchcarRequest::QueueChatInput {
                    thread_id: found.thread_id,
                    input,
                    visible_input: None,
                    kind: ArchcarInputKind::User,
                    session_kind: SessionKind::new(&found.provider),
                    verbatim: true,
                    from_agent: crate::sent_by_agent(),
                },
            )
            .with_context(|| format!("send to {}", found.name))?;
            println!(
                "sent to {} (read the reply with `archductor archductor chat {}`)",
                found.name, found.id
            );
        }
        ArchductorCommand::Decisions { archductor, json } => {
            let all = match archductor {
                Some(reference) => vec![resolve(&client, &reference)?],
                None => list(&client)?,
            };
            let waiting: Vec<&Archductor> = all
                .iter()
                .filter(|archductor| !archductor.decisions.is_empty())
                .collect();
            if json {
                let decisions: Vec<serde_json::Value> = waiting
                    .iter()
                    .map(|archductor| {
                        serde_json::json!({
                            "archductor_id": archductor.id,
                            "archductor": archductor.name,
                            "decisions": archductor.decisions,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&decisions)?);
            } else if waiting.is_empty() {
                println!("Nothing to decide.");
            } else {
                for archductor in waiting {
                    println!("{} (id {})", archductor.name, archductor.id);
                    for decision in &archductor.decisions {
                        print!("{}", render_decision(decision));
                    }
                }
            }
        }
        ArchductorCommand::Ask {
            archductor,
            question,
            detail,
            options,
        } => {
            let asked = one(request(
                &client,
                ArchcarRequest::AskDecision {
                    archductor_id: resolve(&client, &archductor)?.id,
                    question,
                    detail,
                    options,
                },
            )?)?;
            if let Some(decision) = asked.decisions.last() {
                print!("asked\n{}", render_decision(decision));
            }
        }
        ArchductorCommand::Answer { decision, answer } => {
            let text = answer.join(" ");
            let name = reply(&client, decision, DecisionReply::Answer { text })?;
            println!("{name} has your answer");
        }
        ArchductorCommand::Comment { decision, comment } => {
            let text = comment.join(" ");
            let name = reply(&client, decision, DecisionReply::Comment { text })?;
            println!("{name} has your comment; decision {decision} stays open");
        }
        ArchductorCommand::Ignore { decision } => {
            let name = reply(&client, decision, DecisionReply::Ignore {})?;
            println!("{name} will not wait for decision {decision}");
        }
        ArchductorCommand::Withdraw {
            archductor,
            decision,
        } => {
            one(request(
                &client,
                ArchcarRequest::WithdrawDecision {
                    archductor_id: resolve(&client, &archductor)?.id,
                    decision_id: decision,
                },
            )?)?;
            println!("withdrew decision {decision}");
        }
        ArchductorCommand::Chat {
            archductor,
            tail,
            json,
            full,
        } => {
            let found = resolve(&client, &archductor)?;
            let store = WorkspaceStore::open_app_with_logs(&paths.database_path, &paths.logs_dir)?;
            print!(
                "{}",
                observe::run_chat(
                    paths,
                    &store,
                    observe::ChatArgs {
                        workspace: found.workspace,
                        session: None,
                        thread: Some(found.thread_id),
                        tail,
                        steps: archductor_core::chat_transcript::DEFAULT_MAX_TURN_ENTRIES,
                        since: None,
                        json,
                        no_thinking: false,
                        full,
                    },
                )?
            );
        }
    }
    Ok(())
}

/// Reply to a decision as the person, and say which Archductor gets it.
fn reply(client: &ArchcarClient, decision_id: i64, reply: DecisionReply) -> Result<String> {
    anyhow::ensure!(
        !crate::sent_by_agent(),
        "a decision is the person's to answer, not an agent's"
    );
    let replied = one(request(
        client,
        ArchcarRequest::ReplyToDecision { decision_id, reply },
    )?)?;
    Ok(replied.name)
}

fn set_paused(client: &ArchcarClient, reference: &str, paused: bool) -> Result<()> {
    let id = resolve(client, reference)?.id;
    let updated = one(request(
        client,
        ArchcarRequest::SetArchductorWatchPaused { id, paused },
    )?)?;
    println!("{}", render_line(&updated));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(targets: Vec<ArchductorTarget>, paused: bool) -> Archductor {
        Archductor {
            id: 3,
            thread_id: 40,
            name: "Captain".into(),
            provider: "claude".into(),
            workspace: "@archductors".into(),
            targets,
            watch_paused: paused,
            running: None,
            decisions: Vec::new(),
            directory: "/data/archductors/3".into(),
            created_at: "0".into(),
            updated_at: "0".into(),
        }
    }

    #[test]
    fn list_line_names_targets_and_watch_state() {
        let line = render_line(&sample(
            vec![
                ArchductorTarget::Workspace {
                    workspace: "berlin".into(),
                },
                ArchductorTarget::Chat {
                    workspace: "paris".into(),
                    thread_id: 7,
                    title: Some("Fix login".into()),
                },
            ],
            true,
        ));
        assert_eq!(
            line,
            "3\tCaptain\tclaude\tupdates=paused\twatching: berlin, \"Fix login\" #7 (paris)"
        );
    }

    #[test]
    fn current_targets_round_trip_to_specs() {
        let archductor = sample(
            vec![
                ArchductorTarget::Workspace {
                    workspace: "berlin".into(),
                },
                ArchductorTarget::Chat {
                    workspace: "paris".into(),
                    thread_id: 7,
                    title: None,
                },
            ],
            false,
        );
        assert_eq!(
            current_specs(&archductor),
            specs(vec!["berlin".into()], vec![7])
        );
    }

    #[test]
    fn detail_lists_what_waits_for_the_person() {
        let mut archductor = sample(Vec::new(), false);
        assert!(!render_detail(&archductor).contains("decisions"));
        archductor.decisions.push(ArchductorDecision {
            id: 4,
            question: "Merge now?".into(),
            detail: Some("Checks are slow.\nTwo left.".into()),
            options: vec!["Yes".into(), "Wait".into()],
            created_at: "0".into(),
        });
        assert!(render_detail(&archductor).ends_with(
            "decisions for you:\n  4\tMerge now?\n\tChecks are slow.\n\tTwo left.\n\t- Yes\n\t- Wait\n"
        ));
    }

    #[test]
    fn detail_says_when_nothing_is_watched() {
        let detail = render_detail(&sample(Vec::new(), false));
        assert!(detail.contains("targets: none"));
        assert!(detail.contains("updates: on"));
        assert!(detail.contains("folder: /data/archductors/3"));
    }
}
