//! The MCP registration card: each state rendered, and the register and
//! remove flows against a fake daemon.

use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{
    AgentProviderSummary, ArchcarRequest, ArchcarResponse, McpClientRegistration,
};
use rune::{Key, Mods};

use super::super::Section;
use super::super::tests::{MODES, daemon, open};
use super::Standing;
use crate::strings::host_setup as shared;
use crate::strings::host_setup::mcp as copy;
use crate::testing::{FakeDaemon, Harness};

fn client(key: &str, installed: bool, registered: bool) -> McpClientRegistration {
    McpClientRegistration {
        client: key.to_owned(),
        installed,
        registered,
        detail: String::new(),
    }
}

fn provider(key: &str, name: &str) -> AgentProviderSummary {
    AgentProviderSummary {
        provider_key: key.to_owned(),
        display_name: name.to_owned(),
        default_command: key.to_owned(),
        launchable: true,
        managed: true,
        tier: "supported".to_owned(),
        auth_guidance: String::new(),
    }
}

/// A daemon that keeps the registrations and changes them when asked, the
/// way the real one does.
fn stateful(daemon: &FakeDaemon, clients: Vec<McpClientRegistration>) {
    let clients = Arc::new(Mutex::new(clients));
    daemon.respond(move |request| {
        let mut clients = clients.lock().unwrap();
        match request {
            ArchcarRequest::GetMcpRegistration => {}
            ArchcarRequest::SetMcpRegistration {
                register,
                clients: targets,
                ..
            } => {
                for client in clients.iter_mut().filter(|client| client.installed) {
                    if targets.is_empty() || targets.contains(&client.client) {
                        client.registered = *register;
                    }
                }
            }
            _ => return None,
        }
        Some(ArchcarResponse::McpRegistration {
            clients: clients.clone(),
        })
    });
}

/// Healthy answers: Claude registered, Codex installed but not yet, and
/// the names both go by.
pub fn respond(daemon: &FakeDaemon) {
    daemon.respond(|request| match request {
        ArchcarRequest::ListAgentProviders => Some(ArchcarResponse::AgentProviders {
            providers: vec![provider("claude", "Claude"), provider("codex", "Codex")],
        }),
        _ => None,
    });
    stateful(
        daemon,
        vec![client("claude", true, true), client("codex", true, false)],
    );
}

fn with(clients: Vec<McpClientRegistration>, dark: bool) -> Harness {
    let daemon = daemon();
    stateful(&daemon, clients);
    open(daemon, dark, Section::Agents)
}

fn sets(harness: &Harness) -> Vec<(bool, Vec<String>)> {
    harness
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::SetMcpRegistration {
                register, clients, ..
            } => Some((register, clients)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_state_renders_dark_and_light() {
    let states: [(&str, Vec<McpClientRegistration>); 4] = [
        ("mixed", vec![client("claude", true, true), client("codex", true, false)]),
        ("ready", vec![client("claude", true, true), client("codex", true, true)]),
        ("one-missing", vec![client("claude", true, false), client("codex", false, false)]),
        ("no-agents", vec![client("claude", false, false), client("codex", false, false)]),
    ];
    for (name, clients) in states {
        for (dark, mode) in MODES {
            let mut harness = with(clients.clone(), dark);
            assert!(harness.has("mcp-card"));
            harness.snapshot(&format!("host-setup-mcp-{name}-{mode}"));
            harness.assert_accessible();
        }
    }
    for (dark, mode) in MODES {
        let daemon = daemon();
        daemon.respond(|request| match request {
            ArchcarRequest::GetMcpRegistration => Some(ArchcarResponse::Error {
                message: "the agent list could not be read".to_owned(),
            }),
            _ => None,
        });
        let mut harness = open(daemon, dark, Section::Agents);
        assert!(harness.has("mcp-problem"));
        assert!(harness.has("mcp-retry"));
        harness.snapshot(&format!("host-setup-mcp-failed-{mode}"));
    }
}

#[test]
fn rows_are_named_for_the_agent_and_say_where_it_stands() {
    let harness = with(
        vec![client("claude", true, true), client("codex", false, false)],
        true,
    );
    let tree = harness.dump_tree("host-setup-mcp");
    assert!(tree.find_role("group", "Claude").is_some(), "{:?}", tree.names());
    assert!(tree.find_role("group", "Codex").is_some());
    assert!(!harness.has_text("claude"), "a key is never shown");
    let button = tree.find("mcp-claude-button").expect("the remove button");
    assert_eq!(button.role, "button");
    assert_eq!(button.name.as_deref(), Some(copy::REMOVE));
    assert!(tree.find("mcp-codex-button").is_none(), "nothing to register with");
    assert!(harness.has_text(copy::NOT_INSTALLED));
    assert!(harness.has_text(shared::UNAVAILABLE));
}

#[test]
fn registering_one_agent_asks_the_daemon_for_that_agent_only() {
    let mut harness = with(
        vec![client("claude", true, true), client("codex", true, false)],
        true,
    );
    harness.click("mcp-codex-button");
    assert_eq!(sets(&harness), vec![(true, vec!["codex".to_owned()])]);
    assert!(harness.has_text(&copy::registered("Codex")));
    let clients = harness.state().screens.host_setup.mcp.clients.value();
    assert!(
        clients.is_some_and(|clients| clients
            .iter()
            .all(|client| client.standing == Standing::Registered)),
        "{clients:?}"
    );
    let tree = harness.tree();
    let button = tree.find("mcp-codex-button").expect("now a remove button");
    assert_eq!(button.name.as_deref(), Some(copy::REMOVE));
}

#[test]
fn removing_asks_first_and_cancelling_sends_nothing() {
    let mut harness = with(vec![client("claude", true, true)], true);
    harness.click("mcp-claude-button");
    assert!(harness.has_text(copy::CONFIRM_REMOVE_TITLE));
    assert!(harness.has_text(&copy::confirm_remove("Claude")));
    harness.snapshot("host-setup-mcp-confirm-remove-dark");
    harness.click("prompt-cancel");
    assert!(sets(&harness).is_empty(), "cancel sends nothing");

    harness.click("mcp-claude-button");
    harness.press(Key::Escape, Mods::default());
    assert!(sets(&harness).is_empty(), "escape sends nothing");

    harness.click("mcp-claude-button");
    harness.click("prompt-confirm");
    assert_eq!(sets(&harness), vec![(false, vec!["claude".to_owned()])]);
    assert!(harness.has_text(&copy::removed("Claude")));
}

#[test]
fn the_all_actions_send_an_empty_list_and_remove_all_asks_first() {
    let mut harness = with(
        vec![client("claude", true, true), client("codex", true, false)],
        true,
    );
    harness.click("mcp-all-button");
    assert_eq!(sets(&harness), vec![(true, Vec::new())]);
    assert!(harness.has_text(copy::DONE_REGISTER_ALL));
    harness.click("mcp-remove-all-button");
    assert!(harness.has_text(copy::CONFIRM_REMOVE_ALL));
    assert_eq!(sets(&harness).len(), 1, "nothing sent before the answer");
    harness.click("prompt-confirm");
    assert_eq!(sets(&harness).last(), Some(&(false, Vec::new())));
    assert!(!harness.has("mcp-remove-all-button"), "nothing left to remove");
}

#[test]
fn an_agent_that_refuses_is_named_with_what_it_said() {
    let daemon = daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::GetMcpRegistration => Some(ArchcarResponse::McpRegistration {
            clients: vec![client("codex", true, false)],
        }),
        ArchcarRequest::SetMcpRegistration { .. } => Some(ArchcarResponse::McpRegistration {
            clients: vec![McpClientRegistration {
                detail: "config.toml is read-only".to_owned(),
                ..client("codex", true, false)
            }],
        }),
        _ => None,
    });
    let mut harness = open(daemon, true, Section::Agents);
    harness.click("mcp-codex-button");
    assert!(harness.has_text(&copy::did_not_take("Codex", "config.toml is read-only")));
    harness.snapshot("host-setup-mcp-refused-dark");
}

#[test]
fn a_machine_with_no_agent_installed_says_so_and_offers_nothing_to_register() {
    let harness = with(
        vec![client("claude", false, false), client("codex", false, false)],
        true,
    );
    assert!(harness.has("mcp-none"));
    assert!(harness.has_text(copy::NO_AGENTS));
    assert!(!harness.has("mcp-all-button"), "nothing to register with");
    assert!(!harness.has("mcp-claude-button"));
    assert_eq!(sets(&harness), Vec::new(), "nothing is sent");
}
