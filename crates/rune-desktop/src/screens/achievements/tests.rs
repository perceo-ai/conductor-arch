//! The achievements page against a fake daemon.

use std::collections::BTreeMap;

use archductor_core::achievements::{
    AchievementKind, AchievementProgress, AchievementsSummary, DiscoveredName, DiscoverySummary,
    TIER_NAMES,
};
use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::model::FRESH_FOR;
use crate::daemon::fake::FakeDaemon;
use crate::state::Route;
use crate::strings::achievements as copy;
use crate::testing::{Harness, fixtures};
use crate::update::Msg as ShellMsg;

const LADDER: [i64; 5] = [10, 50, 100, 500, 1000];

/// One evaluated achievement with `tier` tiers earned.
pub fn entry(
    id: &str,
    name: &str,
    tier: Option<u8>,
    value: i64,
    thresholds: &[i64],
) -> AchievementProgress {
    let earned = usize::from(tier.unwrap_or(0));
    AchievementProgress {
        id: id.to_owned(),
        name: name.to_owned(),
        description: format!("{name}, over and over."),
        category: "Shipping".to_owned(),
        counts: format!("Every time {id} happens on this machine."),
        metric: id.to_owned(),
        kind: AchievementKind::Lifetime,
        value,
        tier,
        tier_name: earned
            .checked_sub(1)
            .and_then(|rung| TIER_NAMES.get(rung))
            .map(|name| (*name).to_owned()),
        next_threshold: thresholds.get(earned).copied(),
        tier_thresholds: thresholds.to_vec(),
        secret: false,
        revealed: true,
    }
}

/// Earned cards in every tier, locked ones, one secret found and two not.
pub fn summary() -> AchievementsSummary {
    let in_category = |category: &str, entry: AchievementProgress| AchievementProgress {
        category: category.to_owned(),
        ..entry
    };
    let secret = |entry: AchievementProgress| AchievementProgress {
        secret: true,
        revealed: entry.tier.is_some(),
        ..in_category("Mishaps", entry)
    };
    let achievements = vec![
        entry("merges", "Ship it", Some(1), 24, &LADDER),
        entry("pull-requests", "Paper trail", Some(3), 300, &LADDER),
        entry("reviews", "Second pair of eyes", None, 4, &LADDER),
        in_category("Agents", entry("turns", "Small talk", Some(2), 62, &LADDER)),
        in_category(
            "Agents",
            entry("parallel", "Many hands", Some(4), 12_480, &[2, 4, 8, 16, 32_000]),
        ),
        in_category("Agents", entry("archductors", "Middle management", None, 0, &LADDER)),
        secret(entry("denied", "Permission denied any%", Some(5), 4200, &LADDER)),
        secret(entry("conflicts", "Merge conflict", None, 0, &LADDER)),
        secret(entry("crashes", "Unplanned exit", None, 0, &LADDER)),
    ];
    let names = [
        ("arch", true),
        ("debian", true),
        ("elementary", false),
        ("fedora", true),
        ("gentoo", false),
        ("nixos", true),
        ("slackware", false),
        ("void", false),
    ];
    AchievementsSummary {
        unlocked: achievements.iter().filter(|entry| entry.unlocked()).count(),
        tiers_earned: achievements
            .iter()
            .map(|entry| usize::from(entry.tier.unwrap_or(0)))
            .sum(),
        total: achievements.len(),
        achievements,
        discovery: DiscoverySummary {
            total: names.len(),
            discovered: names.iter().filter(|(_, discovered)| *discovered).count(),
            names: names
                .into_iter()
                .map(|(name, discovered)| DiscoveredName {
                    name: name.to_owned(),
                    discovered,
                })
                .collect(),
        },
        metrics: BTreeMap::new(),
    }
}

fn daemon() -> FakeDaemon {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::GetAchievements => Some(ArchcarResponse::Achievements {
            summary: summary(),
        }),
        _ => None,
    });
    daemon
}

fn open(daemon: FakeDaemon, dark: bool) -> Harness {
    let builder = Harness::builder()
        .daemon(daemon)
        .size(1280.0, 980.0)
        .route(Route::Achievements);
    if dark {
        builder.start()
    } else {
        builder.light().start()
    }
}

fn reads(app: &Harness) -> usize {
    app.daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::GetAchievements))
        .count()
}

#[test]
fn renders_every_tier_and_the_names_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut app = open(daemon(), dark);
        for key in [
            "achievement-merges-copper",
            "achievement-turns-silver",
            "achievement-pull-requests-gold",
            "achievement-parallel-diamond",
            "achievement-denied-olympian",
            "achievement-reviews-locked",
            "achievement-archductors-locked",
        ] {
            assert!(app.has(key), "{key}: {:?}", app.keys());
        }
        app.click("achievement-pull-requests-counts-trigger");
        app.snapshot(&format!("achievements-{mode}"));
        app.assert_accessible();

        app.click("achievements-tabs-1");
        assert!(app.has("achievements-names"));
        app.snapshot(&format!("achievements-discovery-{mode}"));
        app.assert_accessible();
    }
}

#[test]
fn the_tree_has_a_heading_per_category_and_says_each_tier_in_words() {
    let app = open(daemon(), true);
    let tree = app.dump_tree("achievements");

    let page = tree.find("achievements").unwrap();
    let headings: Vec<&str> = page
        .walk()
        .filter(|node| node.role == "heading")
        .filter_map(|node| node.name.as_deref())
        .collect();
    assert_eq!(headings, [copy::TITLE, "Shipping", "Agents", "Mishaps"]);

    for (key, tier) in [
        ("achievement-merges-tier", "Copper"),
        ("achievement-turns-tier", "Silver"),
        ("achievement-pull-requests-tier", "Gold"),
        ("achievement-parallel-tier", "Diamond"),
        ("achievement-denied-tier", "Olympian"),
        ("achievement-reviews-tier", copy::LOCKED),
    ] {
        let node = tree.find(key).unwrap_or_else(|| panic!("no {key}"));
        assert!(
            node.walk().any(|node| node.name.as_deref() == Some(tier)),
            "{key} does not say {tier}: {node:#?}"
        );
    }

    let bar = tree.find("achievement-parallel-progress").unwrap();
    assert_eq!(bar.role, "progress-indicator");
    assert_eq!(bar.name.as_deref(), Some("Many hands progress"));
    assert_eq!(bar.value.as_deref(), Some("12,480 / 32,000"));
    assert!(app.has_text("4,200 · maxed"));

    let score = tree.find("achievements-score").unwrap();
    assert_eq!(score.name.as_deref(), Some(copy::SCORE));
    assert!(app.has_text("5/9"));
    assert!(app.has_text("15"));
    assert!(app.has_text("4/8"));

    // Secrets not yet found are counted, never named.
    assert!(app.has_text(&copy::secrets_hidden(2)));
    assert!(!app.has_text("Merge conflict"));
    app.assert_accessible();
}

#[test]
fn what_counts_opens_and_says_so() {
    let mut app = open(daemon(), true);
    let trigger = "achievement-merges-counts-trigger";
    let closed = app.tree();
    let node = closed.find(trigger).unwrap();
    assert_eq!(node.name.as_deref(), Some(copy::WHAT_COUNTS));
    assert!(!node.states.iter().any(|state| state == "expanded"));
    assert!(!app.has_text("Every time merges happens on this machine."));

    app.click(trigger);
    let open = app.tree();
    let node = open.find(trigger).unwrap();
    assert!(
        node.states.iter().any(|state| state == "expanded"),
        "{:?}",
        node.states
    );
    assert!(app.has_text("Every time merges happens on this machine."));
    assert!(
        open.walk()
            .any(|node| node.name.as_deref() == Some("Copper 10, earned")),
        "an earned rung says so in words"
    );
    assert!(app.has_text("Silver 50"));
    // Only the one that was pressed.
    assert!(!app.has_text("Every time turns happens on this machine."));

    app.click(trigger);
    assert!(!app.has_text("Every time merges happens on this machine."));
}

#[test]
fn hiding_locked_cards_keeps_the_earned_ones() {
    let mut app = open(daemon(), true);
    let switch = app.tree();
    let switch = switch.find("achievements-show-locked").unwrap();
    assert_eq!(switch.role, "switch");
    assert_eq!(switch.name.as_deref(), Some(copy::SHOW_LOCKED));

    app.click("achievements-show-locked");
    assert!(!app.has("achievement-reviews-locked"));
    assert!(app.has("achievement-merges-copper"));
    assert!(app.has_text(&copy::secrets_hidden(2)));
    app.click("achievements-show-locked");
    assert!(app.has("achievement-reviews-locked"));
}

#[test]
fn names_not_met_yet_are_never_spelled_out() {
    let mut app = open(daemon(), true);
    app.click("achievements-tabs-1");
    let tree = app.tree();
    let names = tree.find("achievements-names").unwrap();
    assert_eq!(names.role, "list");
    assert_eq!(names.name.as_deref(), Some(copy::NAMES));
    assert_eq!(names.children.len(), 8);
    assert!(app.has_text("debian"));
    assert!(!app.has_text("gentoo"));
    assert!(app.has_text("??????"));
    let unmet = tree.find("achievements-name-4").unwrap();
    assert!(
        unmet
            .walk()
            .any(|node| node.name.as_deref() == Some(copy::NOT_DISCOVERED)),
        "{unmet:#?}"
    );
    // The score stays on show on both tabs.
    assert!(app.has("achievements-score"));
}

#[test]
fn reopening_inside_a_minute_reads_nothing_and_rescan_always_reads() {
    let mut app = open(daemon(), true);
    assert_eq!(reads(&app), 1);

    app.dispatch(ShellMsg::Navigate(Route::Dashboard));
    app.advance(f64::from(FRESH_FOR) / 2.0);
    app.dispatch(ShellMsg::Navigate(Route::Achievements));
    assert_eq!(reads(&app), 1, "still fresh");

    app.click("achievements-rescan");
    assert_eq!(reads(&app), 2, "rescan reads whatever is cached");

    app.dispatch(ShellMsg::Navigate(Route::Dashboard));
    app.advance(f64::from(FRESH_FOR) + 1.0);
    app.dispatch(ShellMsg::Navigate(Route::Achievements));
    assert_eq!(reads(&app), 3, "stale after a minute");
}

#[test]
fn a_failed_rescan_keeps_the_summary_under_a_banner() {
    let mut app = open(daemon(), true);
    app.daemon.set_unreachable(Some("connection refused"));
    app.click("achievements-rescan");
    let tree = app.tree();
    let banner = tree.find("achievements-error").unwrap();
    assert_eq!(banner.role, "alert");
    assert_eq!(banner.name.as_deref(), Some(copy::LOAD_FAILED));
    assert!(app.has("achievement-merges-copper"), "the summary stays");
    app.snapshot("achievements-stale-dark");

    app.daemon.set_unreachable(None);
    app.click("achievements-retry");
    assert!(!app.has("achievements-error"));
}

#[test]
fn nothing_read_yet_is_an_error_or_a_wait_never_an_empty_page() {
    let down = FakeDaemon::with_inventory(fixtures::inventory());
    down.respond(|request| match request {
        ArchcarRequest::GetAchievements => Some(ArchcarResponse::Workspaces {
            workspaces: Vec::new(),
        }),
        _ => None,
    });
    let app = open(down, true);
    assert!(app.has("achievements-error"));
    assert!(app.has_text(crate::strings::connection::NOT_UNDERSTOOD));
    assert!(!app.has("achievements-reading"));
    assert!(!app.has("achievements-score"));
}
