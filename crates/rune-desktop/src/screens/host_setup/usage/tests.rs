//! The usage card in each state, its meters' text values, and the wording
//! of headlines and reset times.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::provider_usage::{ProviderUsageReport, UsageMeter};

use super::super::Section;
use super::super::tests::{MODES, daemon, open};
use super::{Provider, Severity, Status, reset_text};
use crate::strings::host_setup as words;
use crate::strings::host_setup::usage as copy;
use crate::testing::{FakeDaemon, Harness};

/// The moment the fixtures are seen from.
const NOW: i64 = 1_800_000_000;

fn meter(label: &str, percent: i64, severity: &str, resets_in: Option<i64>) -> UsageMeter {
    UsageMeter {
        label: label.to_owned(),
        percent_used: percent,
        detail: None,
        resets_at: resets_in.map(|seconds| NOW + seconds),
        severity: severity.to_owned(),
    }
}

fn provider(key: &str, name: &str, status: &str) -> ProviderUsageReport {
    ProviderUsageReport {
        provider_key: key.to_owned(),
        display_name: name.to_owned(),
        status: status.to_owned(),
        plan: None,
        account: None,
        message: None,
        meters: Vec::new(),
        manage_url: None,
        checked_at: NOW,
    }
}

fn claude() -> ProviderUsageReport {
    ProviderUsageReport {
        plan: Some("Max".to_owned()),
        account: Some("ada@example.com".to_owned()),
        meters: vec![
            meter("Session", 42, "normal", Some(4 * 3600 + 12 * 60)),
            UsageMeter {
                detail: Some("All models".to_owned()),
                ..meter("Week", 86, "warning", Some(3 * 86_400 + 2 * 3600))
            },
        ],
        ..provider("claude", "Claude", "ok")
    }
}

fn mixed() -> Vec<ProviderUsageReport> {
    vec![
        claude(),
        ProviderUsageReport {
            meters: vec![meter("Session", 100, "critical", Some(30))],
            ..provider("codex", "Codex", "ok")
        },
        ProviderUsageReport {
            message: Some("Sign in to see usage.".to_owned()),
            manage_url: Some("https://example.com/usage".to_owned()),
            ..provider("opencode", "OpenCode", "unauthenticated")
        },
        ProviderUsageReport {
            message: Some("This sign-in is billed per request and has no plan limits.".to_owned()),
            ..provider("amp", "Amp", "unsupported")
        },
        ProviderUsageReport {
            message: Some("The usage service did not answer.".to_owned()),
            ..provider("pi", "Pi", "error")
        },
    ]
}

/// Make `daemon` answer the usage request with `providers` from now on.
pub fn answer(daemon: &FakeDaemon, providers: Vec<ProviderUsageReport>) {
    daemon.respond(move |request| {
        matches!(request, ArchcarRequest::GetProviderUsage { .. }).then(|| {
            ArchcarResponse::ProviderUsage {
                providers: providers.clone(),
                collected_at: NOW,
            }
        })
    });
}

/// One agent with room to spare.
pub fn respond(daemon: &FakeDaemon) {
    answer(daemon, vec![claude()]);
}

fn showing(providers: Vec<ProviderUsageReport>, dark: bool) -> Harness {
    let daemon = daemon();
    answer(&daemon, providers);
    let mut harness = open(daemon, dark, Section::Usage);
    // Reset times are worded from when the answer arrived; pin that.
    harness.change(|app| app.screens.host_setup.usage.now = NOW);
    harness
}

fn decoded(report: ProviderUsageReport) -> Provider {
    Provider::decode(report)
}

#[test]
fn usage_is_typed_where_it_arrives() {
    let claude = decoded(claude());
    assert_eq!(claude.status, Status::Ok);
    assert_eq!(claude.meters[1].severity, Severity::Warning);
    assert_eq!(claude.meters[0].resets_at, Some(NOW + 15_120));
    let odd = decoded(ProviderUsageReport {
        meters: vec![meter("Session", 140, "purple", None), meter("Week", -5, "normal", None)],
        ..provider("new", "New", "rate_limited")
    });
    assert_eq!(odd.status, Status::Unknown);
    assert_eq!(odd.meters[0].severity, Severity::Unknown);
    assert_eq!(odd.meters[0].percent_used, 100, "a bar never overflows");
    assert_eq!(odd.meters[1].percent_used, 0);
}

#[test]
fn the_headline_answers_whether_there_is_room() {
    assert_eq!(decoded(claude()).headline(), "14% left on week.");
    let roomy = ProviderUsageReport {
        meters: vec![meter("Session", 42, "normal", None)],
        ..provider("claude", "Claude", "ok")
    };
    assert_eq!(decoded(roomy).headline(), "On track. 58% left on session.");
    let full = ProviderUsageReport {
        meters: vec![meter("Session", 100, "critical", None)],
        ..provider("codex", "Codex", "ok")
    };
    assert_eq!(decoded(full).headline(), "Out of room on session.");
    assert_eq!(decoded(provider("codex", "Codex", "ok")).headline(), copy::NO_WINDOW);
    assert_eq!(decoded(provider("codex", "Codex", "error")).headline(), copy::NO_USAGE);
    let said = ProviderUsageReport {
        message: Some("Sign in first.".to_owned()),
        ..provider("codex", "Codex", "unauthenticated")
    };
    assert_eq!(decoded(said).headline(), "Sign in first.");
}

#[test]
fn reset_times_are_worded_from_now() {
    assert_eq!(reset_text(NOW + 15_120, NOW), "Resets in 4h 12m");
    assert_eq!(reset_text(NOW + 3 * 86_400 + 7200, NOW), "Resets in 3d 2h");
    assert_eq!(reset_text(NOW + 600, NOW), "Resets in 10m");
    assert_eq!(reset_text(NOW + 30, NOW), "Resets in under a minute");
    assert_eq!(reset_text(NOW, NOW), copy::RESETTING_NOW);
    assert_eq!(reset_text(NOW - 60, NOW), copy::RESETTING_NOW);
}

#[test]
fn the_card_renders_each_state_dark_and_light() {
    for (dark, mode) in MODES {
        let mut harness = showing(vec![claude()], dark);
        harness.snapshot(&format!("host-setup-usage-ok-{mode}"));
        harness.assert_accessible();

        let mut harness = showing(mixed(), dark);
        harness.snapshot(&format!("host-setup-usage-mixed-{mode}"));
        if dark {
            harness.dump_tree("host-setup-usage-mixed");
        }
        harness.assert_accessible();

        let mut harness = showing(Vec::new(), dark);
        assert!(harness.has("usage-empty"));
        assert!(harness.has_text(copy::EMPTY_TITLE));
        harness.snapshot(&format!("host-setup-usage-empty-{mode}"));
        harness.assert_accessible();

        // No answer: the reason, and a way to ask again.
        let silent = FakeDaemon::with_inventory(crate::testing::fixtures::inventory());
        let mut harness = open(silent, dark, Section::Usage);
        assert!(harness.has("usage-card-retry"));
        harness.snapshot(&format!("host-setup-usage-failed-{mode}"));
        harness.assert_accessible();
    }
}

#[test]
fn meters_say_their_value_in_words() {
    let harness = showing(mixed(), true);
    let tree = harness.tree();
    let session = tree.find("usage-claude-meter-0").expect("the session meter");
    assert_eq!(session.role, "progress-indicator");
    assert_eq!(session.name.as_deref(), Some(copy::meter_label("Claude", "Session").as_str()));
    assert_eq!(session.value.as_deref(), Some(copy::percent_used(42).as_str()));
    let full = tree.find("usage-codex-meter-0").expect("the full meter");
    assert_eq!(full.value.as_deref(), Some(copy::percent_used(100).as_str()));
    assert!(harness.has_text("Resets in 4h 12m"));
    assert!(harness.has_text("All models"));
    assert!(harness.has_text("ada@example.com"));
}

#[test]
fn each_agent_says_where_it_stands_in_the_shared_words() {
    let harness = showing(mixed(), true);
    let tree = harness.tree();
    for (key, word) in [
        ("usage-claude-pill", words::NEEDS_ATTENTION),
        ("usage-codex-pill", words::NEEDS_ATTENTION),
        ("usage-opencode-pill", words::NOT_SET_UP),
        ("usage-amp-pill", words::UNAVAILABLE),
        ("usage-pi-pill", words::NEEDS_ATTENTION),
    ] {
        let pill = tree.find(key).unwrap_or_else(|| panic!("{key} missing"));
        assert!(pill.names().contains(&word), "{key}: {:?}", pill.names());
    }
    assert!(harness.has_text("Sign in to see usage."));
    assert!(!harness.has("usage-claude-manage"), "a working agent needs no way out");
}

#[test]
fn the_manage_link_opens_the_agents_own_usage_page() {
    let mut harness = showing(mixed(), true);
    harness.click("usage-opencode-manage");
    assert_eq!(harness.runtime().take_url_requests(), ["https://example.com/usage"]);
}

#[test]
fn refresh_asks_the_machine_to_look_again_and_keeps_the_old_answer_on_failure() {
    let mut harness = showing(vec![claude()], true);
    let asked = |harness: &Harness, fresh: bool| {
        harness
            .daemon
            .requests()
            .iter()
            .filter(|request| {
                matches!(request, ArchcarRequest::GetProviderUsage { refresh } if *refresh == fresh)
            })
            .count()
    };
    assert_eq!(asked(&harness, true), 0, "opening the page reads what is cached");
    harness.click("usage-card-refresh");
    assert_eq!(asked(&harness, true), 1);

    harness.daemon.set_unreachable(Some("down"));
    harness.click("usage-card-refresh");
    assert!(harness.has("usage-card-problem"));
    assert!(harness.has("usage-claude"), "the last answer stays on screen");
    harness.daemon.set_unreachable(None);
    harness.click("usage-card-retry");
    assert!(!harness.has("usage-card-problem"));
}
