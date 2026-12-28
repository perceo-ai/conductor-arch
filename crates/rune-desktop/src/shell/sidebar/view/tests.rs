//! How the sidebar looks and what it exposes: the pictures in the pull
//! request, and the tree a screen reader walks.

use archductor_core::archcar::harness_contract::ProviderInteractionKind;
use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarWaiting};
use archductor_core::session_kind::SessionKind;
use archductor_core::session_state::AgentSessionState;
use rune::{Key, Mods};

use crate::daemon::fake::FakeInventory;
use crate::state::Route;
use crate::strings::sidebar_peeks as peek_copy;
use crate::strings::{shell as shell_copy, sidebar as copy};
use crate::testing::{FakeDaemon, Harness, fixtures};
use crate::theme::{sidebar as room, size, typography};
use crate::update::Msg;

/// Run `scene` in the dark and in the light, and keep a picture of each as
/// `sidebar-<name>-dark` and `sidebar-<name>-light`.
fn pictures(name: &str, daemon: impl Fn() -> FakeDaemon, scene: impl Fn(&mut Harness)) {
    tall_pictures(name, 800.0, daemon, scene);
}

/// Pictures in a window of this height, for a list longer than the usual one.
fn tall_pictures(
    name: &str,
    height: f32,
    daemon: impl Fn() -> FakeDaemon,
    scene: impl Fn(&mut Harness),
) {
    for (mode, light) in [("dark", false), ("light", true)] {
        let builder = Harness::builder().daemon(daemon()).size(1280.0, height);
        let mut harness = if light { builder.light() } else { builder }.start();
        scene(&mut harness);
        assert!(harness.snapshot(&format!("sidebar-{name}-{mode}")).exists());
        harness.assert_accessible();
    }
}

fn fixture() -> FakeDaemon {
    FakeDaemon::with_inventory(fixtures::inventory())
}

/// A window tall enough to show every row of [`every_status`].
const EVERY_ROW: f32 = 900.0;

/// One workspace in each state its glyph can show, some with marks.
fn every_status() -> FakeDaemon {
    let plain = |id, name: &str| fixtures::workspace(id, name, "conductor");
    let with_pr = |id, name: &str, state: &str, checks: &str| {
        fixtures::with_pull_request(plain(id, name), 100 + id, state, checks)
    };
    let mut no_pull_request = plain(2, "no-pull-request");
    no_pull_request.changed_files = 3;
    no_pull_request.diff_additions = 128;
    no_pull_request.diff_deletions = 17;
    let mut unpushed = plain(3, "unpushed");
    unpushed.branch_ahead = Some(2);
    let mut uncommitted = with_pr(4, "uncommitted", "open", "passing");
    uncommitted.changed_files = 1;
    uncommitted.diff_additions = 9;
    let mut behind = with_pr(8, "behind-base", "open", "passing");
    behind.branch_behind = Some(4);
    let mut waiting = with_pr(12, "needs-an-answer", "open", "pending");
    waiting.awaiting_input = true;
    waiting.active_sessions = 1;
    let asking = |id, name: &str, kind| {
        let mut asking = plain(id, name);
        asking.active_sessions = 1;
        asking.awaiting_input = true;
        asking.waiting = Some(ArchcarWaiting {
            thread_id: id,
            kind,
        });
        asking
    };
    let mut busy = plain(13, "agents-at-work");
    busy.active_sessions = 2;
    busy.run_running = true;
    FakeDaemon::with_inventory(FakeInventory {
        repositories: vec![fixtures::repository(1, "conductor")],
        workspaces: vec![
            plain(1, "no-changes"),
            no_pull_request,
            unpushed,
            uncommitted,
            with_pr(5, "checks-running", "open", "pending"),
            with_pr(6, "checks-failing", "open", "failing"),
            with_pr(7, "checks-unknown", "open", "none"),
            behind,
            with_pr(9, "checks-passed", "open", "passing"),
            with_pr(10, "merged", "merged", "passing"),
            with_pr(11, "closed", "closed", "passing"),
            waiting,
            asking(14, "has-a-question", ProviderInteractionKind::UserQuestion),
            asking(15, "has-a-plan", ProviderInteractionKind::PlanApproval),
            asking(16, "wants-permission", ProviderInteractionKind::Permission),
            busy,
        ],
        archductors: Vec::new(),
    })
}

#[test]
fn pictures_of_the_populated_sidebar() {
    pictures("populated", fixture, |_| {});
}

#[test]
fn pictures_of_the_empty_sidebar() {
    pictures("empty", FakeDaemon::new, |harness| {
        assert!(harness.has_text(copy::NO_REPOSITORIES));
        assert!(harness.has_text(copy::NO_ARCHDUCTORS));
    });
}

#[test]
fn pictures_of_the_search_opened_from_the_sidebar() {
    pictures("search", fixture, |harness| {
        harness.click("sidebar-search");
        harness.press(Key::Text("pay".into()), Mods::NONE);
        assert!(harness.state().shell.palette.open);
    });
}

#[test]
fn pictures_of_the_collapsed_sidebar() {
    pictures("collapsed", fixture, |harness| {
        harness.dispatch(Msg::ToggleSidebar);
        assert!(!harness.state().shell.sidebar.is_open());
        let tree = harness.tree();
        assert!(
            tree.find_role("button", shell_copy::SHOW_SIDEBAR).is_some(),
            "the button that brings it back says so: {:?}",
            tree.names()
        );
    });
    pictures("groups-folded", fixture, |harness| {
        harness.dispatch(Msg::ToggleSection("archductors".into()));
        harness.dispatch(Msg::ToggleSection("repository-conductor".into()));
    });
}

#[test]
fn pictures_of_a_row_in_each_status() {
    tall_pictures("statuses", EVERY_ROW, every_status, |harness| {
        harness.dispatch(Msg::TogglePin("checks-failing".into()));
        let tree = harness.tree();
        for (row, says) in [
            ("no-changes", "No changes"),
            ("no-pull-request", "No pull request yet"),
            ("unpushed", "Unpushed commits"),
            ("uncommitted", "Uncommitted changes"),
            ("checks-running", "Checks running"),
            ("checks-failing", "Checks failing"),
            ("checks-unknown", "Checks inconclusive"),
            ("behind-base", "Behind base"),
            ("checks-passed", "Checks passed"),
            ("merged", "Pull request #110 merged"),
            ("closed", "Pull request #111 closed"),
        ] {
            let node = tree.find(&format!("workspace-{row}")).unwrap();
            let description = node.description.as_deref().unwrap_or_default();
            assert!(
                description.starts_with(says),
                "{row} should say {says:?}, says {description:?}"
            );
        }
        for (row, says) in [
            ("needs-an-answer", copy::AWAITING_INPUT),
            ("has-a-question", copy::HAS_A_QUESTION),
            ("has-a-plan", copy::HAS_A_PLAN),
            ("wants-permission", copy::WANTS_PERMISSION),
        ] {
            let node = tree.find(&format!("workspace-{row}")).unwrap();
            let description = node.description.as_deref().unwrap_or_default();
            assert!(description.contains(says), "{row}: {description:?}");
        }
    });
}

#[test]
fn pictures_of_an_open_peek_card() {
    pictures("peek", fixture, |harness| {
        harness.hover("workspace-daemon-logs");
        harness.advance(1.0);
        assert!(harness.has_text(peek_copy::PULL_REQUEST));
        assert!(harness.has_text("work/daemon-logs"));
    });
    pictures("peek-repository", fixture, |harness| {
        harness.hover("repository-storefront-heading");
        harness.advance(1.0);
        assert!(harness.has_text(peek_copy::DEFAULT_BRANCH));
    });
}

#[test]
fn pictures_of_an_open_context_menu() {
    pictures("context-menu", fixture, |harness| {
        harness.secondary_click("workspace-daemon-logs");
        assert!(harness.has("context-menu-archive"));
    });
}

#[test]
fn the_list_is_a_list_with_its_selection_and_page_exposed() {
    let mut harness = Harness::builder()
        .route(Route::Workspace {
            name: "daemon-logs".into(),
        })
        .start();
    let tree = harness.dump_tree("sidebar-wp-06");
    let list = tree
        .walk()
        .find(|node| node.role == "list")
        .expect("the sidebar's rows are a list");
    assert!(list.find("workspace-daemon-logs").is_some());
    let row = tree.find("workspace-daemon-logs").unwrap();
    assert_eq!(row.role, "list-item");
    assert!(row.has_state("selected"));
    assert!(!tree.find("page-dashboard").unwrap().has_state("selected"));

    harness.dispatch(Msg::Navigate(Route::History));
    let tree = harness.tree();
    assert!(tree.find("page-history").unwrap().has_state("selected"));
    assert!(
        !tree
            .find("workspace-daemon-logs")
            .unwrap()
            .has_state("selected")
    );
}

#[test]
fn arrow_keys_move_through_the_rows() {
    let mut harness = Harness::new();
    harness.click("workspace-payments-retry");
    assert_eq!(
        harness.focused().as_deref(),
        Some("workspace-payments-retry")
    );
    harness.press(Key::Down, Mods::NONE);
    assert_eq!(
        harness.focused().as_deref(),
        Some("workspace-sidebar-polish")
    );
    harness.press(Key::Up, Mods::NONE);
    assert_eq!(
        harness.focused().as_deref(),
        Some("workspace-payments-retry")
    );
}

#[test]
fn the_grip_is_named_and_the_width_stays_within_the_one_pair_of_limits() {
    let mut harness = Harness::new();
    let tree = harness.tree();
    let grip = tree.find("sidebar-grip").expect("the grip");
    assert_eq!(grip.name.as_deref(), Some(copy::RESIZE), "{grip:?}");
    harness.change(|state| state.shell.sidebar.set_width(9999.0));
    let widest = harness.state().shell.sidebar.width();
    assert!(
        (widest - size::SIDEBAR_MAX).abs() < f32::EPSILON,
        "the width stops at the limit: {widest}"
    );
    harness.change(|state| state.shell.sidebar.set_width(0.0));
    let narrowest = harness.state().shell.sidebar.width();
    assert!(
        (narrowest - size::SIDEBAR_MIN).abs() < f32::EPSILON,
        "and at the other: {narrowest}"
    );
}

#[test]
fn headings_stand_in_levels_a_section_over_a_repository_over_its_rows() {
    let harness = Harness::new();
    // Type: a section is set larger than a repository.
    let title = |heading: &str| {
        harness
            .rect_in(heading, "heading-title")
            .unwrap_or_else(|| panic!("{heading} has no title"))
    };
    let section = title("workspaces-heading");
    let repository = title("repository-conductor-heading");
    assert!(
        section[3] > repository[3],
        "a section's line is {} tall, a repository's {}",
        section[3],
        repository[3]
    );
    const { assert!(typography::SIDEBAR_SECTION.size > typography::SIDEBAR_REPOSITORY.size) };
    assert!(
        (title("archductors-heading")[3] - section[3]).abs() < 0.01,
        "both sections are set alike"
    );

    // Room: a section stands clear of what is above it and close to what
    // it heads.
    let bottom = |key: &str| {
        let [_, top, _, height] = harness.rect(key).unwrap();
        top + height
    };
    let top = |key: &str| harness.rect(key).unwrap()[1];
    let above = top("workspaces-heading") - bottom("archductors");
    let below = top("repository-conductor-heading") - bottom("workspaces-heading");
    assert!(
        (above - room::SECTION_ABOVE).abs() < 0.01,
        "{above} above a section"
    );
    assert!(above > below, "{above} above a section, {below} under it");
    // From the last row of one repository to the heading of the next.
    let [_, group_top, _, group_height] = harness.rect("repository-conductor").unwrap();
    let last_row = harness
        .keys()
        .iter()
        .filter(|key| key.starts_with("workspace-"))
        .filter_map(|key| harness.rect(key))
        .map(|[_, top, _, height]| top + height)
        .filter(|bottom| *bottom > group_top && *bottom <= group_top + group_height + 0.01)
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(last_row.is_finite(), "the repository has rows");
    let between = top("repository-storefront-heading") - last_row;
    // A repository stands apart from the rows of the one before it, by
    // more than it stands from its own heading's rows, and by less than a
    // section does.
    let apart = room::REPOSITORY_ABOVE + room::REPOSITORY_AFTER;
    assert!(
        (between - apart).abs() < 0.01 && between < above,
        "{between} between repositories, {above} above a section"
    );
}

#[test]
fn headings_carry_no_count() {
    let harness = Harness::new();
    assert!(!harness.has("count"), "{:?}", harness.keys());
    let tree = harness.tree();
    for key in [
        "archductors-heading",
        "workspaces-heading",
        "repository-conductor-heading",
        "repository-storefront-heading",
    ] {
        let heading = tree.find(key).unwrap_or_else(|| panic!("{key} missing"));
        assert!(
            heading
                .description
                .as_deref()
                .unwrap_or_default()
                .is_empty(),
            "{heading:?}"
        );
    }
}

/// How far a colour is from grey: the spread of its channels.
fn chroma(color: crate::theme::Rgba) -> u8 {
    let channels = [color.r, color.g, color.b];
    channels.iter().max().unwrap() - channels.iter().min().unwrap()
}

#[test]
fn a_working_row_leads_with_the_spinner_in_the_working_colour() {
    let mut harness = Harness::builder()
        .daemon(every_status())
        .size(1280.0, EVERY_ROW)
        .start();
    let row = "workspace-agents-at-work";
    let slot = harness.rect_in(row, "avatar").expect("the lead slot");
    let spinner = harness
        .rect_in(row, "working")
        .expect("the spinner, in a working row");
    assert!(
        spinner[0] >= slot[0] && spinner[0] + spinner[2] <= slot[0] + slot[2],
        "the spinner at {spinner:?} is in the lead slot at {slot:?}"
    );
    assert!(
        harness.rect_in(row, "status").is_none(),
        "nothing is left at the end of a working row"
    );
    // The spinner's middle dot holds steady, so its colour can be read.
    // Read around it: the dot is a point or two across.
    let centre = (spinner[0] + spinner[2] / 2.0, spinner[1] + spinner[3] / 2.0);
    let steps = [-1.0, -0.5, 0.0, 0.5, 1.0];
    let middle = steps
        .iter()
        .flat_map(|dx| steps.iter().map(move |dy| (dx, dy)))
        .map(|(dx, dy)| harness.pixel(centre.0 + dx, centre.1 + dy))
        .max_by_key(|color| chroma(*color))
        .expect("a pixel");
    let theme = harness.state().appearance.theme(crate::theme::System {
        dark: true,
        reduced_motion: false,
    });
    assert_eq!(theme.workspace.working, theme.status.warning);
    assert!(
        chroma(middle) > chroma(theme.workspace.working) / 4,
        "the spinner is drawn {middle:?}, grey beside {:?}",
        theme.workspace.working
    );

    // A row with nothing at work keeps its branch glyph and has no spinner.
    for idle in ["workspace-no-changes", "workspace-checks-failing"] {
        assert!(harness.rect_in(idle, "working").is_none(), "{idle}");
        assert!(harness.rect_in(idle, "avatar").is_some(), "{idle}");
    }
    // An agent waiting for an answer is not at work: glyph, and the dot.
    let waiting = "workspace-needs-an-answer";
    assert!(harness.rect_in(waiting, "working").is_none());
    assert!(harness.rect_in(waiting, "status").is_some());
    harness.snapshot("sidebar-working-row");
}

/// An agent session of the first workspace, as the daemon announces one.
fn session(ready: bool, runtime: AgentSessionState) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: 7,
        thread_id: 70,
        workspace: fixtures::FIRST_WORKSPACE.to_owned(),
        kind: SessionKind::new("claude"),
        pid: 1,
        replayed: true,
        ready,
        runtime_state: Some(runtime),
    }
}

#[test]
fn a_row_spins_for_an_agent_at_work_not_for_one_alive_and_parked() {
    let mut harness = Harness::new();
    let row = format!("workspace-{}", fixtures::FIRST_WORKSPACE);
    // The daemon counts a session for as long as its process lives.
    harness.daemon.update_inventory(|inventory| {
        let workspace = inventory
            .workspaces
            .iter_mut()
            .find(|workspace| workspace.name == fixtures::FIRST_WORKSPACE)
            .expect("the first workspace");
        workspace.active_sessions = 1;
        workspace.run_running = false;
        workspace.awaiting_input = false;
    });
    // Parked after its turn, as a client that connects is told.
    harness.emit(session(true, AgentSessionState::WaitingForInput));
    harness.emit(ArchcarEvent::SessionReady {
        session_id: 7,
        thread_id: 70,
    });
    assert!(
        harness.rect_in(&row, "working").is_none(),
        "a parked agent is not at work"
    );
    assert!(harness.rect_in(&row, "avatar").is_some());

    // The same session mid-turn.
    harness.emit(session(false, AgentSessionState::Running));
    assert!(
        harness.rect_in(&row, "working").is_some(),
        "an agent mid-turn is at work"
    );

    // Its turn ends and it parks again.
    harness.emit(ArchcarEvent::SessionReady {
        session_id: 7,
        thread_id: 70,
    });
    assert!(harness.rect_in(&row, "working").is_none());

    // At work again, then gone.
    harness.emit(session(false, AgentSessionState::Streaming));
    assert!(harness.rect_in(&row, "working").is_some());
    harness.emit(ArchcarEvent::SessionExited {
        session_id: 7,
        exit_code: Some(0),
    });
    assert!(harness.rect_in(&row, "working").is_none());
}
