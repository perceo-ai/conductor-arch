//! Host setup's cards where a person finds them: under Machines, Agents
//! and Usage. Each card's own states and flows are tested beside the card
//! (`screens/host_setup/<card>/tests.rs`); what is here is that the
//! settings screen shows them, reads them when their section opens, and
//! that they work from there. Also the Advanced section's update check and
//! what General remembers across a restart.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::fake::{Files, click, daemon, settings};
use crate::screens::host_setup;
use crate::screens::settings::{Section, search};
use crate::settings::PrefsStore;
use crate::state::Route;
use crate::strings::host_setup as cards;
use crate::strings::settings as copy;
use crate::testing::Harness;
use crate::update::{Msg as Shell, flush_prefs};

/// How many requests so far satisfy `wanted`.
fn asked(harness: &Harness, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
    harness
        .daemon
        .requests()
        .iter()
        .filter(|request| wanted(request))
        .count()
}

const SECTIONS: [(Section, &str, &[&str]); 3] = [
    (
        Section::Machines,
        "machines",
        &["service-card", "pairing-card"],
    ),
    (
        Section::Agents,
        "agents",
        &["readiness-card", "mcp-card", "skills-card"],
    ),
    (Section::Usage, "usage", &["usage-card"]),
];

#[test]
fn every_host_card_is_in_its_settings_section_dark_and_light() {
    for (section, name, keys) in SECTIONS {
        for (dark, mode) in [(true, "dark"), (false, "light")] {
            let mut harness = settings(dark, &Files::default());
            harness.resize(1100.0, 1700.0);
            harness.click(section.key());
            let host = section.host().expect("the section shows cards");
            assert!(harness.has(host.key()), "{section:?} draws its cards");
            for key in keys {
                assert!(harness.has(key), "{key} is under {section:?}");
            }
            for (title, _) in host.topics() {
                assert!(harness.has_text(title), "{title:?} is on the page");
            }
            assert!(
                harness
                    .snapshot(&format!("settings-{name}-cards-{mode}"))
                    .exists()
            );
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_machines_update_card_is_under_advanced_and_works_from_there() {
    let mut harness = settings(true, &Files::default());
    let reads = |harness: &Harness| {
        asked(harness, |request| matches!(request, ArchcarRequest::GetUpdateStatus))
    };
    harness.click(Section::Machines.key());
    assert!(!harness.has("update-card"), "not under Machines");

    let before = reads(&harness);
    harness.click(Section::Advanced.key());
    assert!(harness.has("update-card"));
    assert!(reads(&harness) > before, "opening Advanced reads the machine's version");
    assert!(harness.has("app-updates-button"), "beside the app's own check");
    let (title, _) = host_setup::Section::UPDATE_TOPIC;
    assert!(harness.has_text(title));
    assert!(
        search::find(title).iter().any(|entry| entry.section == Section::Advanced),
        "search leads to Advanced"
    );

    click(&mut harness, "update-auto");
    assert_eq!(
        asked(&harness, |request| {
            matches!(request, ArchcarRequest::SetAutoUpdate { enabled: false })
        }),
        1,
        "the switch works from here"
    );
    harness.snapshot("settings-advanced-machine-update-dark");
    harness.assert_accessible();
}

#[test]
fn a_section_reads_its_cards_when_it_opens_and_not_before() {
    let mut harness = settings(true, &Files::default());
    let usage = |harness: &Harness, fresh: bool| {
        asked(harness, |request| {
            matches!(request, ArchcarRequest::GetProviderUsage { refresh } if *refresh == fresh)
        })
    };
    let service = |harness: &Harness| {
        asked(harness, |request| matches!(request, ArchcarRequest::GetServiceStatus))
    };
    assert_eq!(usage(&harness, false), 0, "General asks no agent for its usage");
    assert_eq!(service(&harness), 0);

    harness.click(Section::Usage.key());
    assert_eq!(usage(&harness, false), 1);
    assert!(harness.has("usage-claude"), "the answer is drawn");
    assert_eq!(service(&harness), 0, "Usage does not read the Machines cards");

    click(&mut harness, "usage-card-refresh");
    assert_eq!(usage(&harness, true), 1, "the card works from here");

    harness.click(Section::Machines.key());
    assert_eq!(service(&harness), 1);
}

#[test]
fn the_cards_act_from_settings_and_destructive_ones_ask_first() {
    let mut harness = settings(true, &Files::default());
    let removals = |harness: &Harness| {
        asked(harness, |request| matches!(request, ArchcarRequest::UninstallService))
    };
    harness.click(Section::Machines.key());
    click(&mut harness, "service-remove-button");
    assert_eq!(removals(&harness), 0, "nothing is removed before the answer");
    harness.click("prompt-cancel");
    assert_eq!(removals(&harness), 0);
    click(&mut harness, "service-remove-button");
    harness.click("prompt-confirm");
    assert_eq!(removals(&harness), 1);

    harness.click(Section::Agents.key());
    click(&mut harness, "skills-sync");
    assert!(harness.state().overlays.is_open(host_setup::skills::sync::DIALOG));
    harness.click("sync-cancel");
    assert!(!harness.state().overlays.is_open(host_setup::skills::sync::DIALOG));
    assert_eq!(
        asked(&harness, |request| matches!(request, ArchcarRequest::ApplySync { .. })),
        0
    );
}

#[test]
fn search_finds_a_card_by_what_it_is_for_and_opens_its_section() {
    let mut harness = settings(true, &Files::default());
    harness.type_into("settings-search", "phone");
    let found = search::find("phone");
    let index = found
        .iter()
        .position(|entry| entry.title == cards::pairing::TITLE)
        .expect("pairing a phone is found");
    assert_eq!(found[index].section, Section::Machines);
    harness.click(&search::result_key(index));
    assert_eq!(harness.state().screens.settings.section, Section::Machines);
    assert!(harness.has("pairing-card"));
    assert_eq!(
        asked(&harness, |request| matches!(request, ArchcarRequest::GetServiceStatus)),
        1,
        "a section opened from search reads its cards too"
    );

    for (words, section) in [
        ("plan used", Section::Usage),
        ("background service", Section::Machines),
        ("skills", Section::Agents),
        ("tools for agents", Section::Agents),
    ] {
        assert!(
            search::find(words).iter().any(|entry| entry.section == section),
            "{words:?} leads to {section:?}"
        );
    }
}

#[test]
fn the_open_sections_cards_are_read_again_after_a_gap_and_on_coming_back() {
    let mut harness = settings(true, &Files::default());
    let reads = |harness: &Harness| {
        asked(harness, |request| matches!(request, ArchcarRequest::GetMcpRegistration))
    };
    harness.click(Section::Agents.key());
    assert_eq!(reads(&harness), 1);
    harness.dispatch(Shell::Resync);
    assert_eq!(reads(&harness), 2, "a gap in the event stream reads the cards again");

    harness.dispatch(Shell::Navigate(Route::Dashboard));
    harness.dispatch(Shell::Navigate(Route::Settings));
    assert_eq!(harness.state().screens.settings.section, Section::Agents);
    assert_eq!(reads(&harness), 3, "so does coming back to the screen");
}

#[test]
fn the_update_check_says_up_to_date_behind_or_why_it_could_not_tell() {
    let this = env!("CARGO_PKG_VERSION");
    let check = |latest: Option<&str>| {
        let daemon = daemon(&Files::default());
        let mut status = host_setup::tests::update_status(this, latest.unwrap_or(this));
        if latest.is_none() {
            status.latest_version = None;
        }
        daemon.respond(move |request| {
            matches!(request, ArchcarRequest::GetUpdateStatus).then(|| {
                ArchcarResponse::UpdateStatus {
                    status: status.clone(),
                }
            })
        });
        let mut harness = Harness::builder().route(Route::Settings).daemon(daemon).start();
        harness.click(Section::Advanced.key());
        harness.click("app-updates-button");
        harness
    };

    let harness = check(Some(&format!("v{this}")));
    assert!(harness.has_text(copy::advanced::UP_TO_DATE));

    let mut harness = check(Some("v999.0.0"));
    assert!(harness.has_text(&copy::advanced::available("v999.0.0")));
    harness.snapshot("settings-advanced-update-available-dark");

    let harness = check(None);
    assert!(harness.has_text(copy::advanced::NEVER_CHECKED));

    let mut harness = settings(true, &Files::default());
    harness.click(Section::Advanced.key());
    harness.daemon.set_unreachable(Some("down"));
    harness.click("app-updates-button");
    assert!(
        harness
            .texts()
            .iter()
            .any(|text| text.starts_with(copy::advanced::CHECK_FAILED)),
        "{:?}",
        harness.texts()
    );
    harness.daemon.set_unreachable(None);
    harness.click("app-updates-button");
    assert!(
        !harness
            .texts()
            .iter()
            .any(|text| text.starts_with(copy::advanced::CHECK_FAILED)),
        "trying again clears the failure"
    );
}

#[test]
fn what_general_sets_is_kept_on_this_device_across_a_restart() {
    let folder = std::env::temp_dir().join(format!(
        "archductor-rune-settings-general-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("prefs.json");
    let files = Files::default();
    let start = || {
        Harness::builder()
            .route(Route::Settings)
            .daemon(daemon(&files))
            .prefs(PrefsStore::file_without_timer(path.clone()))
            .start()
    };

    let mut harness = start();
    assert!(harness.state().prefs.sounds.turn_finished, "the sound starts on");
    assert!(!harness.state().prefs.sounds.quiet_when_viewing);
    let claude_default =
        crate::domain::models::default_model("claude").map(|model| model.id.clone());
    harness.click("default-agent-trigger");
    harness.click(&format!(
        "default-agent-option-{}",
        crate::ui::agent_model_choice_id("claude", claude_default.as_deref())
    ));
    harness.click("switch-quiet");
    harness.change(flush_prefs);
    drop(harness);

    let mut harness = start();
    let prefs = &harness.state().prefs;
    assert_eq!(
        prefs.chat.default_model.as_ref().map(|choice| choice.agent.as_str()),
        Some("claude")
    );
    assert!(prefs.sounds.quiet_when_viewing);
    assert!(prefs.sounds.turn_finished);
    let quiet = harness.tree();
    let quiet = quiet.find("switch-quiet").expect("the quiet switch");
    assert_eq!(quiet.role, "switch");
    assert!(quiet.has_state("checked"), "{quiet:?}");

    // Turning the sound off takes the second switch with it, and that is
    // remembered too.
    harness.click("switch-turn-sound");
    assert!(!harness.has("switch-quiet"));
    harness.change(flush_prefs);
    drop(harness);
    assert!(!start().state().prefs.sounds.turn_finished);
}
