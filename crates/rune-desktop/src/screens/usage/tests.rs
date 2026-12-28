//! The usage page against a fake daemon, with made-up figures.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::chat_usage::UsageTokens;
use archductor_core::usage_prices::PriceList;
use archductor_core::usage_summary::{UsageGroup, UsageRow, UsageSum, UsageSummary};

use super::state::{Period, READS};
use super::update::{Msg, update};
use crate::daemon::DaemonError;
use crate::daemon::fake::FakeDaemon;
use crate::screens::host_setup;
use crate::state::Route;
use crate::strings::usage as copy;
use crate::testing::Harness;

const SOURCE: &str = "https://example.com/docs/pricing";

/// `scale` in thousands of tokens, and a cost in cents.
fn sum(scale: i64, cents: Option<i64>, complete: bool) -> UsageSum {
    UsageSum {
        tokens: UsageTokens {
            input: scale * 1_000,
            cache_read: scale * 42_300,
            cache_write: Some(scale * 2_100),
            output: scale * 640,
            thinking: None,
        },
        estimated_cost_micros: cents.map(|cents| cents * 10_000),
        cost_complete: complete,
        ..UsageSum::default()
    }
}

fn row(name: Option<&str>, parent: Option<&str>, sum: UsageSum) -> UsageRow {
    UsageRow {
        name: name.map(str::to_owned),
        parent: parent.map(str::to_owned),
        thread_id: None,
        deleted: name.is_none(),
        sum,
    }
}

/// The thirty days that end on 2026-12-27.
fn date(day: i64) -> String {
    match day {
        0..=2 => format!("2026-11-{:02}", day + 28),
        _ => format!("2026-12-{:02}", day - 2),
    }
}

fn rows(by: UsageGroup) -> Vec<UsageRow> {
    match by {
        UsageGroup::Day => (0..30)
            .map(|day| {
                let mut used = match day {
                    // A weekend, and a day on a model without a price.
                    8 | 9 => UsageSum::default(),
                    12 => sum(2, None, false),
                    _ => sum(4, Some(40 + (day * 37) % 230), true),
                };
                used.tokens.thinking = None;
                row(Some(&date(day)), None, used)
            })
            .collect(),
        UsageGroup::Agent => {
            // An older Codex, which does not mention cache writes.
            let mut codex = sum(31, Some(615), false);
            codex.tokens.cache_write = None;
            vec![
                row(Some("claude"), None, sum(90, Some(4_210), true)),
                row(Some("codex"), None, codex),
            ]
        }
        UsageGroup::Model => vec![
            row(Some("claude-opus-5-5"), None, sum(90, Some(4_210), true)),
            row(Some("gpt-6.2-sol"), None, sum(30, Some(615), true)),
            row(None, None, sum(1, None, false)),
        ],
        UsageGroup::Workspace => vec![
            row(Some("payments-retry"), Some("conductor"), sum(100, Some(4_600), false)),
            UsageRow {
                deleted: true,
                ..row(Some("shelved-idea"), Some("storefront"), sum(21, Some(225), true))
            },
        ],
        UsageGroup::Chat => vec![
            row(Some("Fix the retry loop"), Some("payments-retry"), sum(100, Some(4_600), false)),
            row(None, None, sum(21, Some(225), true)),
        ],
    }
}

fn summary(days: u32, by: UsageGroup) -> UsageSummary {
    UsageSummary {
        days,
        by,
        since: "2026-11-28".to_owned(),
        counted_since: Some("2026-11-20".to_owned()),
        total: UsageSum {
            tokens_complete: false,
            cache_write_complete: false,
            ..sum(121, Some(4_825), false)
        },
        rows: rows(by),
        rows_left_out: if by == UsageGroup::Chat { 12 } else { 0 },
        not_reported: vec!["devin".to_owned()],
        prices: PriceList {
            source: SOURCE.to_owned(),
            checked_on: "2026-12-27".to_owned(),
            agents: vec!["codex".to_owned()],
        },
    }
}

fn daemon() -> FakeDaemon {
    let daemon = host_setup::tests::daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::GetUsageSummary { days, by } => Some(ArchcarResponse::UsageSummary {
            summary: summary(*days, *by),
        }),
        _ => None,
    });
    daemon
}

fn open(daemon: FakeDaemon, dark: bool) -> Harness {
    // Tall enough that the whole page is on screen at once.
    let builder = Harness::builder()
        .daemon(daemon)
        .size(1100.0, 2150.0)
        .route(Route::Usage);
    if dark {
        builder.start()
    } else {
        builder.light().start()
    }
}

/// The periods asked for, one per read of every table.
fn reads(app: &Harness) -> Vec<u32> {
    let asked: Vec<u32> = app
        .daemon
        .requests()
        .iter()
        .filter_map(|request| match request {
            ArchcarRequest::GetUsageSummary { days, .. } => Some(*days),
            _ => None,
        })
        .collect();
    asked.chunks(READS.len()).map(|read| read[0]).collect()
}

#[test]
fn shows_limits_totals_and_every_table_dark_and_light() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut app = open(daemon(), dark);
        for key in [
            "usage-card",
            "usage-claude",
            "usage-totals",
            "usage-by-day",
            "usage-by-agent",
            "usage-by-model",
            "usage-by-workspace",
            "usage-by-chat",
        ] {
            assert!(app.has(key), "{key}: {:?}", app.keys());
        }
        app.snapshot(&format!("usage-page-{mode}"));
        app.assert_accessible();
    }
}

#[test]
fn says_what_the_cost_is_and_where_prices_come_from() {
    let app = open(daemon(), true);
    for text in [
        copy::ESTIMATE,
        copy::INCOMPLETE,
        copy::OUTSIDE,
        copy::PARTIAL,
        copy::PARTIAL_CACHE_WRITE,
        "Counting began on 2026-11-20. What was used before is not known.",
        "121K+",
        "254K+",
        "The cost for Codex is worked out from the prices at example.com, checked on 2026-12-27.",
        "Not reported by: Devin.",
        "$48.25+",
        "And 12 more, which are in the total.",
    ] {
        assert!(app.has_text(text), "{text:?} is missing");
    }
    assert!(app.has("usage-prices-open"));
}

#[test]
fn rows_have_names_for_people_and_read_out_in_full() {
    let app = open(daemon(), true);
    let tree = app.dump_tree("usage-page");
    let spoken = |key: &str| {
        let node = tree.find(key).unwrap_or_else(|| panic!("no {key}"));
        assert_eq!(node.role, "list-item", "{key}");
        node.name.clone().unwrap_or_default()
    };
    assert_eq!(
        spoken("usage-by-agent-0"),
        "Claude: $42.10, 90,000 input, 3,807,000 cache read, 189,000 cache write, 57,600 output"
    );
    let codex = spoken("usage-by-agent-1");
    assert!(codex.contains("1,311,300 cache read, cache write not reported, "), "{codex}");
    assert!(app.has_text("Not reported"));
    assert!(spoken("usage-by-model-0").starts_with("Claude Opus 5.5: "));
    assert!(spoken("usage-by-model-2").starts_with("Model not stated: No price, "));
    assert!(spoken("usage-by-workspace-0").starts_with("payments-retry, conductor: "));
    let deleted = spoken("usage-by-workspace-1");
    assert!(deleted.starts_with("shelved-idea, storefront \u{b7} deleted: "), "{deleted}");
    assert!(spoken("usage-by-chat-1").starts_with("Deleted chats: "));
}

#[test]
fn a_period_is_read_once_when_it_is_chosen() {
    let mut app = open(daemon(), true);
    assert_eq!(reads(&app), [30]);
    app.click("usage-period-0");
    assert_eq!(app.state().screens.usage.period, Period::Week);
    app.click("usage-period-0");
    assert_eq!(reads(&app), [30, 7]);
    app.click("usage-refresh");
    assert_eq!(reads(&app), [30, 7, 7]);
    let limits = |fresh: bool| {
        app.daemon
            .requests()
            .iter()
            .filter(|request| {
                matches!(request, ArchcarRequest::GetProviderUsage { refresh } if *refresh == fresh)
            })
            .count()
    };
    assert_eq!((limits(false), limits(true)), (1, 1), "Refresh asks for the limits afresh");
}

#[test]
fn a_late_answer_for_another_period_is_dropped() {
    let mut app = open(daemon(), true);
    app.change(|app| {
        let earlier = app.screens.usage.number;
        app.screens.usage.number += 1;
        app.screens.usage.reading = true;
        for by in READS {
            let outcome = Box::new(Ok(summary(90, by)));
            update(app, Msg::Arrived { number: earlier, outcome });
        }
    });
    let state = &app.state().screens.usage;
    assert!(state.reading && state.arrived.is_empty());
    assert_eq!(state.table(UsageGroup::Agent).unwrap().days, 30);
}

#[test]
fn a_failed_read_keeps_the_last_figures_and_says_so() {
    let mut app = open(daemon(), true);
    let fail = |app: &mut Harness| {
        app.change(|app| {
            app.screens.usage.reading = true;
            let number = app.screens.usage.number;
            let outcome = Box::new(Err(DaemonError::TimedOut));
            update(app, Msg::Arrived { number, outcome });
        });
    };
    fail(&mut app);
    assert!(app.has("usage-error"));
    assert!(app.has_text(copy::STILL_SHOWING));
    assert!(app.has("usage-by-agent"));
    app.assert_accessible();
    app.click("usage-retry");
    assert!(!app.has("usage-error"));

    // With nothing read before, there is nothing to keep.
    app.change(|app| app.screens.usage.shown.clear());
    fail(&mut app);
    assert!(app.has("usage-error"));
    assert!(!app.has_text(copy::STILL_SHOWING));
}

#[test]
fn nothing_used_is_said_once_and_not_as_empty_tables() {
    let daemon = daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::GetUsageSummary { days, by } => Some(ArchcarResponse::UsageSummary {
            summary: UsageSummary {
                total: UsageSum::default(),
                rows: Vec::new(),
                rows_left_out: 0,
                ..summary(*days, *by)
            },
        }),
        _ => None,
    });
    let mut app = open(daemon, true);
    assert!(app.has("usage-nothing"));
    assert!(app.has("usage-card"), "the limits are still there");
    assert!(app.has("usage-not-reported"));
    assert!(!app.has("usage-by-agent"));
    app.snapshot("usage-page-empty");
    app.assert_accessible();
}

#[test]
fn a_bar_is_as_tall_as_its_day_cost_and_says_so() {
    let app = open(daemon(), true);
    let days = rows(UsageGroup::Day);
    let costs: Vec<i64> = days
        .iter()
        .map(|day| day.sum.estimated_cost_micros.unwrap_or(0))
        .collect();
    let highest = costs.iter().copied().max().unwrap();
    let most = costs.iter().rposition(|cost| *cost == highest).unwrap();
    let text = format!("The most in a day: {} on {}", copy::cost(&days[most].sum), days[most].name.as_deref().unwrap());
    assert!(app.has_text(&text), "{text}");
    let tree = app.dump_tree("usage-page");
    let spoken = |day: usize| {
        let node = tree.find(&format!("usage-day-{day}")).unwrap();
        node.name.clone().unwrap_or_default()
    };
    assert!(spoken(0).starts_with("2026-11-28: $0.40, 4,000 input, "), "{}", spoken(0));
    assert!(spoken(8).starts_with("2026-12-06: $0.00, "), "{}", spoken(8));
    assert!(spoken(12).starts_with("2026-12-10: No price, "), "{}", spoken(12));
    assert!(!app.has("usage-day-30"));
}

#[test]
fn without_any_price_there_is_no_chart() {
    let daemon = daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::GetUsageSummary { days, by: UsageGroup::Day } => {
            let mut summary = summary(*days, UsageGroup::Day);
            for day in &mut summary.rows {
                day.sum.estimated_cost_micros = None;
            }
            Some(ArchcarResponse::UsageSummary { summary })
        }
        _ => None,
    });
    let app = open(daemon, true);
    assert!(app.has("usage-by-agent"));
    assert!(!app.has("usage-by-day"));
}
