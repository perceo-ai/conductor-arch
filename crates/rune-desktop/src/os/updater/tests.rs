//! The update prompt and the Settings row against a scripted updater:
//! when the prompt goes up, what its buttons do, what a refused update
//! looks like, and pictures of each.

use archductor_core::archcar::protocol::ArchcarWorkspaceSummary;

use super::Call;
use crate::daemon::fake::FakeInventory;
use crate::domain::updates::{Delivery, Failure, FailureKind, Progress, Ready, Status, Version};
use crate::screens::settings::Section;
use crate::settings::ReleaseVersion;
use crate::state::Route;
use crate::strings::updates as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

const NEXT: &str = "9.9.9";

fn version(text: &str) -> Version {
    Version::parse(text).expect("a version")
}

fn ready(delivery: Delivery) -> Status {
    Status::Ready(Ready {
        version: version(NEXT),
        delivery,
    })
}

fn refused(kind: FailureKind) -> Status {
    Status::Failed(Failure {
        kind,
        detail: "signature did not verify".to_owned(),
    })
}

/// Two workspaces, the first with `agents` agents working.
fn inventory(agents: usize) -> FakeInventory {
    FakeInventory {
        repositories: vec![fixtures::repository(1, "conductor")],
        workspaces: vec![
            ArchcarWorkspaceSummary {
                active_sessions: agents,
                ..fixtures::workspace(1, "sidebar-polish", "conductor")
            },
            fixtures::workspace(2, "daemon-logs", "conductor"),
        ],
        archductors: Vec::new(),
    }
}

fn app(dark: bool, agents: usize) -> Harness {
    let builder = Harness::builder().daemon(FakeDaemon::with_inventory(inventory(agents)));
    let builder = if dark { builder } else { builder.light() };
    builder.start()
}

/// Put the scripted updater in `status` and let the app see it.
fn script(harness: &mut Harness, status: Status) {
    harness.state().os.updater.script(status);
    harness.advance(0.1);
}

fn messages(harness: &Harness) -> Vec<String> {
    let toasts = &harness.state().overlays.toasts;
    toasts.messages().into_iter().map(str::to_owned).collect()
}

/// The key of the one toast button ending in `suffix`.
fn toast_button(harness: &Harness, suffix: &str) -> String {
    harness
        .keys()
        .into_iter()
        .find(|key| key.starts_with("toast-") && key.ends_with(suffix))
        .expect("a toast button")
}

#[test]
fn a_ready_update_is_offered_once_nothing_is_running() {
    for (dark, mode) in [(true, "dark"), (false, "light")] {
        let mut harness = app(dark, 0);
        assert_eq!(messages(&harness), Vec::<String>::new());
        script(&mut harness, ready(Delivery::Restart));
        assert_eq!(messages(&harness), [copy::ready(NEXT)]);
        assert!(harness.has_text(copy::RESTART));
        assert!(harness.snapshot(&format!("update-ready-{mode}")).exists());
        if dark {
            harness.dump_tree("update-ready");
        }
        harness.assert_accessible();
        // It waits for an answer, and is not raised a second time.
        harness.advance(60.0);
        assert_eq!(messages(&harness).len(), 1);
    }
}

#[test]
fn the_prompt_waits_while_an_agent_is_working() {
    let mut harness = app(true, 1);
    script(&mut harness, ready(Delivery::Restart));
    assert_eq!(
        messages(&harness),
        Vec::<String>::new(),
        "an agent is working"
    );
    // The agent finishes: the next reading of the workspaces offers it.
    harness.daemon.set_inventory(inventory(0));
    harness.dispatch(crate::update::Msg::Refresh);
    harness.advance(0.1);
    assert_eq!(messages(&harness), [copy::ready(NEXT)]);
}

#[test]
fn restart_to_update_installs_and_closing_is_not_now_for_that_version() {
    let mut harness = app(true, 0);
    script(&mut harness, ready(Delivery::Restart));
    let action = toast_button(&harness, "-action");
    harness.click(&action);
    assert_eq!(harness.state().os.updater.calls(), [Call::Install]);

    let mut harness = app(true, 0);
    script(&mut harness, ready(Delivery::Restart));
    let close = toast_button(&harness, "-close");
    harness.click(&close);
    assert_eq!(messages(&harness), Vec::<String>::new());
    assert_eq!(harness.state().os.updater.calls(), Vec::<Call>::new());
    let dismissed = harness.state().prefs.updates.dismissed_version.clone();
    assert_eq!(dismissed, Some(ReleaseVersion(NEXT.to_owned())));

    // A later run, with that answer remembered, does not ask again about
    // that version, and does about a newer one.
    let mut harness = app(true, 0);
    harness.change(|state| state.prefs.updates.dismissed_version = dismissed);
    script(&mut harness, ready(Delivery::Restart));
    assert_eq!(messages(&harness), Vec::<String>::new());
    let newer = Status::Ready(Ready {
        version: version("10.0.0"),
        delivery: Delivery::Restart,
    });
    script(&mut harness, newer);
    assert_eq!(messages(&harness), [copy::ready("10.0.0")]);
}

#[test]
fn restart_is_refused_when_an_agent_started_after_the_prompt() {
    let mut harness = app(true, 0);
    script(&mut harness, ready(Delivery::Restart));
    harness.daemon.set_inventory(inventory(1));
    harness.dispatch(crate::update::Msg::Refresh);
    let action = toast_button(&harness, "-action");
    harness.click(&action);
    assert_eq!(harness.state().os.updater.calls(), Vec::<Call>::new());
    assert!(messages(&harness).contains(&copy::AGENTS_WORKING.to_owned()));
}

#[test]
fn a_download_only_update_is_offered_even_while_agents_work_from_settings() {
    let mut harness = app(true, 1);
    script(&mut harness, ready(Delivery::Download));
    harness.dispatch(crate::update::Msg::Navigate(Route::Settings));
    harness.click(Section::Advanced.key());
    assert!(harness.has_text(&copy::available_status(NEXT)));
    harness.click("app-updates-button");
    assert_eq!(harness.state().os.updater.calls(), [Call::Install]);
}

#[test]
fn a_refused_update_says_so_once_and_offers_nothing() {
    for (kind, name) in [
        (FailureKind::NotTrusted, "not-trusted"),
        (FailureKind::Damaged, "damaged"),
        (FailureKind::Older, "older"),
    ] {
        let mut harness = app(true, 0);
        script(&mut harness, refused(kind));
        assert_eq!(messages(&harness), [copy::failure(kind)]);
        assert!(harness.has_text(copy::advice(kind)));
        assert!(!harness.has_text(copy::RESTART));
        assert!(
            harness
                .snapshot(&format!("update-refused-{name}-dark"))
                .exists()
        );
        harness.assert_accessible();
        harness.advance(60.0);
        assert_eq!(messages(&harness).len(), 1, "told once, and it stays");
    }
}

#[test]
fn a_check_that_could_not_reach_the_feed_is_quiet() {
    let mut harness = app(true, 0);
    script(&mut harness, refused(FailureKind::CheckFailed));
    assert_eq!(messages(&harness), Vec::<String>::new());
}

#[test]
fn settings_shows_where_the_update_stands() {
    let downloading = Status::Downloading {
        version: version(NEXT),
        progress: Some(Progress {
            received: 30,
            total: 120,
        }),
    };
    let states = [
        ("idle", Status::Idle),
        ("checking", Status::Checking),
        ("up-to-date", Status::UpToDate),
        ("downloading", downloading),
        ("ready", ready(Delivery::Restart)),
        ("download", ready(Delivery::Download)),
        ("refused", refused(FailureKind::NotTrusted)),
    ];
    for (name, status) in states {
        // An agent is working, so the prompt stays down and the row is
        // the whole picture.
        let mut harness = app(true, 1);
        harness.dispatch(crate::update::Msg::Navigate(Route::Settings));
        harness.click(Section::Advanced.key());
        script(&mut harness, status);
        assert!(
            harness
                .snapshot(&format!("settings-update-{name}-dark"))
                .exists()
        );
        harness.assert_accessible();
    }
}

#[test]
fn the_settings_row_checks_and_installs() {
    let mut harness = app(true, 0);
    harness.dispatch(crate::update::Msg::Navigate(Route::Settings));
    harness.click(Section::Advanced.key());
    script(&mut harness, Status::Idle);
    harness.click("app-updates-button");
    assert_eq!(harness.state().os.updater.calls(), [Call::Check]);
    script(&mut harness, Status::UpToDate);
    assert!(harness.has_text(copy::UP_TO_DATE));

    // "Not now" on the prompt leaves the row as the way back to it.
    script(&mut harness, ready(Delivery::Restart));
    let close = toast_button(&harness, "-close");
    harness.click(&close);
    assert!(harness.has_text(&copy::ready_status(NEXT)));
    harness.click("app-updates-button");
    assert_eq!(
        harness.state().os.updater.calls(),
        [Call::Check, Call::Install]
    );
}
