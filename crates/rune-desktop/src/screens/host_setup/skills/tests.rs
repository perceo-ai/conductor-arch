//! The skills card and the sync dialog: each state rendered, and the sync
//! flow against a fake daemon, down to the exact selection it is sent.

use std::collections::BTreeMap;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::skill_sync::{SyncAction, SyncPlan, SyncSelection};
use archductor_core::skills::Skill;

use super::super::Section;
use super::super::tests::{MODES, daemon, open};
use super::sync::{Kind, Write};
use crate::strings::host_setup as shared;
use crate::strings::host_setup::skills as copy;
use crate::testing::{FakeDaemon, Harness};

fn names(values: &[&str]) -> Vec<String> {
    values.iter().map(|&value| value.to_owned()).collect()
}

fn skill(name: &str, description: &str, providers: &[&str], plugin: bool) -> Skill {
    Skill {
        name: name.to_owned(),
        description: description.to_owned(),
        providers: names(providers),
        plugin,
    }
}

fn skills() -> Vec<Skill> {
    vec![
        skill("review", "Review the current diff for bugs.", &["claude", "codex"], false),
        skill("ship", "Open a pull request and watch its checks.", &["claude"], false),
        skill("brainstorm", "", &["claude"], true),
    ]
}

fn action(kind: &str, item: &str, provider: &str, overwrite: bool) -> SyncAction {
    SyncAction {
        kind: kind.to_owned(),
        item: item.to_owned(),
        provider: provider.to_owned(),
        target: format!("/home/dev/.{provider}/{kind}/{item}"),
        overwrite,
    }
}

/// What the machine has: `ship` only in Claude, `linear` only in Codex.
fn inventory() -> SyncPlan {
    SyncPlan {
        providers: names(&["claude", "codex", "cursor"]),
        skill_providers: names(&["claude", "codex"]),
        mcp_providers: names(&["claude", "codex", "cursor"]),
        skills: BTreeMap::from([
            ("review".to_owned(), names(&["claude", "codex"])),
            ("ship".to_owned(), names(&["claude"])),
        ]),
        mcp_servers: BTreeMap::from([("linear".to_owned(), names(&["codex", "cursor"]))]),
        actions: Vec::new(),
    }
}

/// The plan a daemon would make for `selection`: the writes that bring the
/// chosen agents up to the union, as the real planner narrows them.
fn plan_for(selection: &SyncSelection) -> SyncPlan {
    let wants = |list: &Vec<String>, name: &str| list.is_empty() || list.iter().any(|have| have == name);
    let all = [
        action("skill", "ship", "codex", false),
        action("mcp", "linear", "claude", true),
    ];
    SyncPlan {
        actions: all
            .into_iter()
            .filter(|action| wants(&selection.providers, &action.provider))
            .filter(|action| match action.kind.as_str() {
                "skill" => wants(&selection.skills, &action.item),
                _ => wants(&selection.mcp_servers, &action.item),
            })
            .collect(),
        ..inventory()
    }
}

fn out_of_sync(daemon: &FakeDaemon) {
    daemon.respond(|request| match request {
        ArchcarRequest::GetSyncPlan { selection } => Some(ArchcarResponse::SyncPlan {
            plan: plan_for(selection),
        }),
        ArchcarRequest::ApplySync { selection } => Some(ArchcarResponse::SyncApplied {
            applied: plan_for(selection).actions,
        }),
        _ => None,
    });
}

/// Healthy answers: three skills, and agents that already agree.
pub fn respond(daemon: &FakeDaemon) {
    daemon.respond(|request| match request {
        ArchcarRequest::ListSkills => Some(ArchcarResponse::Skills { skills: skills() }),
        ArchcarRequest::GetSyncPlan { .. } => Some(ArchcarResponse::SyncPlan { plan: inventory() }),
        ArchcarRequest::ApplySync { .. } => {
            Some(ArchcarResponse::SyncApplied { applied: Vec::new() })
        }
        _ => None,
    });
}

fn drifted(dark: bool) -> Harness {
    let daemon = daemon();
    out_of_sync(&daemon);
    open(daemon, dark, Section::Agents)
}

fn applied(harness: &Harness) -> Vec<SyncSelection> {
    harness
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::ApplySync { selection } => Some(selection),
            _ => None,
        })
        .collect()
}

#[test]
fn the_card_renders_each_state_dark_and_light() {
    for (dark, mode) in MODES {
        let mut harness = open(daemon(), dark, Section::Agents);
        assert!(harness.has("skills-card"));
        assert!(harness.has_text(&copy::count(3)));
        assert!(harness.has_text(copy::IN_SYNC));
        harness.snapshot(&format!("host-setup-skills-in-sync-{mode}"));
        harness.assert_accessible();

        let mut harness = drifted(dark);
        assert!(harness.has_text(&copy::pending(2)));
        harness.snapshot(&format!("host-setup-skills-drifted-{mode}"));

        let empty = daemon();
        empty.respond(|request| match request {
            ArchcarRequest::ListSkills => Some(ArchcarResponse::Skills { skills: Vec::new() }),
            _ => None,
        });
        let mut harness = open(empty, dark, Section::Agents);
        assert!(harness.has("skills-empty"));
        assert!(harness.has_text(copy::EMPTY_TITLE));
        harness.snapshot(&format!("host-setup-skills-empty-{mode}"));
        harness.assert_accessible();

        let failed = daemon();
        failed.respond(|request| match request {
            ArchcarRequest::ListSkills => Some(ArchcarResponse::Error {
                message: "the skills folder could not be read".to_owned(),
            }),
            _ => None,
        });
        let mut harness = open(failed, dark, Section::Agents);
        assert!(harness.has("skills-problem"));
        harness.snapshot(&format!("host-setup-skills-failed-{mode}"));
    }
}

#[test]
fn skills_name_their_agents_and_mark_plugins() {
    let mut harness = open(daemon(), true, Section::Agents);
    harness.dump_tree("host-setup-skills");
    assert!(harness.has("skill-review"));
    assert!(harness.has_text(&copy::available_to("Claude, Codex")));
    assert!(harness.has_text(copy::PLUGIN));
    let tree = harness.tree();
    let refresh = tree.find("skills-refresh").expect("the refresh button");
    assert_eq!(refresh.name.as_deref(), Some(shared::REFRESH));
    let before = harness.daemon.requests().len();
    harness.click("skills-refresh");
    let asked = harness.daemon.requests().split_off(before);
    assert!(
        asked.iter().any(|request| matches!(request, ArchcarRequest::ListSkills)),
        "{asked:?}"
    );
}

#[test]
fn the_sync_dialog_renders_each_state_dark_and_light() {
    for (dark, mode) in MODES {
        let mut harness = drifted(dark);
        harness.click("skills-sync");
        assert!(harness.has_text(copy::SYNC_TITLE));
        assert!(harness.has_text(&copy::write_line("ship", "Codex")));
        assert!(harness.has_text(copy::OVERWRITE));
        harness.snapshot(&format!("host-setup-sync-plan-{mode}"));
        harness.assert_accessible();

        harness.click("sync-agent-claude");
        harness.click("sync-agent-codex");
        harness.click("sync-agent-cursor");
        assert!(harness.has("sync-none-chosen"));
        harness.snapshot(&format!("host-setup-sync-none-chosen-{mode}"));

        let mut harness = open(daemon(), dark, Section::Agents);
        harness.click("skills-sync");
        assert!(harness.has("sync-in-sync"));
        harness.snapshot(&format!("host-setup-sync-in-sync-{mode}"));

        let empty = daemon();
        empty.respond(|request| match request {
            ArchcarRequest::GetSyncPlan { .. } => Some(ArchcarResponse::SyncPlan {
                plan: SyncPlan::default(),
            }),
            _ => None,
        });
        let mut harness = open(empty, dark, Section::Agents);
        harness.click("skills-sync");
        assert!(harness.has("sync-nothing"));
        harness.snapshot(&format!("host-setup-sync-empty-{mode}"));

        let failing = daemon();
        out_of_sync(&failing);
        failing.respond(|request| match request {
            ArchcarRequest::ApplySync { .. } => Some(ArchcarResponse::Error {
                message: "config.toml is read-only".to_owned(),
            }),
            _ => None,
        });
        let mut harness = open(failing, dark, Section::Agents);
        harness.click("skills-sync");
        harness.click("sync-apply");
        assert!(harness.state().overlays.is_open(super::sync::DIALOG), "a failure stays in the dialog");
        assert!(harness.has_text(&copy::sync_failed("config.toml is read-only")));
        harness.snapshot(&format!("host-setup-sync-apply-failed-{mode}"));
    }
}

#[test]
fn the_dialog_is_modal_and_its_checkboxes_have_names() {
    let mut harness = drifted(true);
    harness.click("skills-sync");
    let tree = harness.dump_tree("host-setup-sync-dialog");
    let dialog = tree
        .walk()
        .find(|node| node.role == "dialog")
        .expect("the dialog");
    assert_eq!(dialog.name.as_deref(), Some(copy::SYNC_TITLE));
    for name in ["Claude", "Codex", "Cursor", "review", "ship", "linear"] {
        let checkbox = tree
            .find_role("check-box", name)
            .unwrap_or_else(|| panic!("no checkbox named {name}: {:?}", tree.names()));
        assert!(checkbox.has_state("checked"), "{name} starts chosen: {checkbox:?}");
    }
    // Cursor has nowhere to put a skill, so it is never named as missing one.
    let ship = tree.find("sync-skill-ship").expect("the ship row");
    assert!(
        ship.walk().any(|node| {
            [&node.name, &node.description]
                .into_iter()
                .flatten()
                .any(|text| text.contains(&copy::item_state(copy::SKILL, "Codex")))
        }),
        "{ship:?}"
    );
    let apply = tree.find("sync-apply").expect("the apply button");
    assert_eq!(apply.name.as_deref(), Some(copy::sync_changes(2).as_str()));
}

#[test]
fn changing_the_selection_replans_and_apply_sends_exactly_that_selection() {
    let mut harness = drifted(true);
    harness.click("skills-sync");
    assert_eq!(harness.state().screens.host_setup.skills.sync.preview.value().map(Vec::len), Some(2));

    // Leave the MCP server out: only the skill is written.
    harness.click("sync-server-linear");
    let state = &harness.state().screens.host_setup.skills.sync;
    assert_eq!(
        state.preview.value(),
        Some(&vec![Write {
            kind: Kind::Skill,
            item: "ship".to_owned(),
            agent: "codex".to_owned(),
            target: "/home/dev/.codex/skill/ship".to_owned(),
            overwrite: false,
        }])
    );
    assert!(harness.has_text(&copy::sync_changes(1)));
    assert!(applied(&harness).is_empty(), "nothing is written by choosing");

    harness.click("sync-agent-cursor");
    harness.click("sync-apply");
    assert_eq!(
        applied(&harness),
        vec![SyncSelection {
            skills: names(&["review", "ship"]),
            // Every server is left out. An empty list would mean all of
            // them, so the list names something no server is called.
            mcp_servers: vec![String::new()],
            providers: names(&["claude", "codex"]),
        }]
    );
    assert!(!harness.state().overlays.is_open(super::sync::DIALOG));
    assert_eq!(
        harness.state().overlays.toasts.messages(),
        vec![copy::synced(1).as_str()]
    );
}

#[test]
fn cancel_writes_nothing_and_reopening_starts_with_everything_chosen() {
    let mut harness = drifted(true);
    harness.click("skills-sync");
    harness.click("sync-skill-ship");
    harness.click("sync-cancel");
    assert_eq!(applied(&harness).len(), 0, "cancel applies nothing");
    assert!(!harness.state().overlays.is_open(super::sync::DIALOG));
    harness.click("skills-sync");
    let state = &harness.state().screens.host_setup.skills.sync;
    assert!(state.left_out.is_empty() && state.agents_left_out.is_empty());
    assert_eq!(state.preview.value().map(Vec::len), Some(2));
}

#[test]
fn an_unknown_kind_from_a_newer_daemon_is_still_listed() {
    let write = Write::from(action("prompt", "tone", "claude", false));
    assert_eq!(write.kind, Kind::Unknown);
    assert_eq!(Write::from(action("mcp", "linear", "claude", true)).kind, Kind::Server);
}
