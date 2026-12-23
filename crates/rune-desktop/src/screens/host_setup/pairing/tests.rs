//! The pairing card in each state, the pairing window, and the proof that
//! the access token never becomes text anywhere a person, a screen reader,
//! a tree dump or the log could show it.

use std::path::Path;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::Key;

use super::super::Section;
use super::super::tests::{MODES, daemon, open};
use super::{CodeWindow, WINDOW_KEY};
use crate::daemon::DaemonId;
use crate::strings::host_setup as words;
use crate::strings::host_setup::pairing as copy;
use crate::testing::{FakeDaemon, Harness};
use crate::update::Msg;

/// Not real tokens. Distinctive, so a leak is easy to search for.
const TOKEN: &str = "tok-SECRET-4f9a2c7e1b";
const NEW_TOKEN: &str = "tok-REPLACED-8d3e6b0a5c";
const EVERY_ADDRESS: &str = "0.0.0.0:7420";

fn access(listen: Option<&str>, token: &str) -> ArchcarResponse {
    ArchcarResponse::RemoteAccess {
        listen: listen.map(str::to_owned),
        token: token.to_owned(),
        token_path: "/Users/sam/.local/state/archductor/remote-token".to_owned(),
    }
}

/// A computer that is ready to pair.
pub fn respond(daemon: &FakeDaemon) {
    daemon.respond(|request| match request {
        ArchcarRequest::GetRemoteAccess => Some(access(Some(EVERY_ADDRESS), TOKEN)),
        ArchcarRequest::RotateRemoteToken => Some(access(Some(EVERY_ADDRESS), NEW_TOKEN)),
        _ => None,
    });
}

/// A way to build the daemon a case runs against.
type Scripted = fn() -> FakeDaemon;

fn listening(listen: Option<&'static str>, token: &'static str) -> FakeDaemon {
    let daemon = daemon();
    daemon.respond(move |request| {
        matches!(request, ArchcarRequest::GetRemoteAccess).then(|| access(listen, token))
    });
    daemon
}

fn card(daemon: FakeDaemon, dark: bool) -> Harness {
    let harness = open(daemon, dark, Section::Machine);
    harness
        .state()
        .os
        .host
        .answer("hostname", "", Ok("studio.local\n"));
    harness
}

fn replacements(harness: &Harness) -> usize {
    harness
        .daemon
        .requests()
        .iter()
        .filter(|request| matches!(request, ArchcarRequest::RotateRemoteToken))
        .count()
}

fn tree_text(harness: &mut Harness) -> String {
    rune::rune_json::to_string_pretty(&harness.runtime().accessibility_json())
        .expect("the tree is valid JSON")
}

#[test]
fn the_card_renders_every_state_dark_and_light() {
    let refused = || {
        let daemon = daemon();
        daemon.respond(|request| {
            matches!(request, ArchcarRequest::GetRemoteAccess).then(|| ArchcarResponse::Error {
                message: "the token file could not be read".to_owned(),
            })
        });
        daemon
    };
    let states: [(&str, Scripted); 6] = [
        ("ready", daemon),
        ("not-listening", || listening(None, TOKEN)),
        ("this-computer-only", || listening(Some("127.0.0.1:7420"), TOKEN)),
        ("no-token", || listening(Some(EVERY_ADDRESS), "")),
        ("unreadable", || listening(Some("somewhere"), TOKEN)),
        ("failed", refused),
    ];
    for (state, daemon) in states {
        for (dark, mode) in MODES {
            let mut harness = card(daemon(), dark);
            assert!(harness.has("pairing-card"), "{state}");
            harness.snapshot(&format!("host-setup-pairing-{state}-{mode}"));
            harness.assert_accessible();
        }
    }
}

#[test]
fn the_pill_and_the_obstacle_say_what_is_in_the_way() {
    let cases: [(Scripted, &str, Option<&str>); 4] = [
        (daemon, words::READY, None),
        (|| listening(None, TOKEN), words::NOT_SET_UP, Some(copy::NOT_LISTENING)),
        (
            || listening(Some("127.0.0.1:7420"), TOKEN),
            words::NEEDS_ATTENTION,
            Some(copy::THIS_COMPUTER_ONLY),
        ),
        (
            || listening(Some(EVERY_ADDRESS), ""),
            words::NEEDS_ATTENTION,
            Some(copy::NO_TOKEN),
        ),
    ];
    for (daemon, pill, obstacle) in cases {
        let harness = card(daemon(), true);
        let tree = harness.tree();
        let card = tree.find("pairing-card").expect("the card");
        assert!(card.walk().any(|node| node.name.as_deref() == Some(pill)), "{pill}");
        let show = tree.find("pairing-show-code").expect("the show button");
        assert_eq!(show.has_state("disabled"), obstacle.is_some(), "{pill}");
        if let Some(obstacle) = obstacle {
            assert!(harness.has_text(obstacle), "{obstacle}");
        }
    }
}

#[test]
fn the_pairing_window_shows_the_code_and_closes_with_escape_or_its_button() {
    for (dark, mode) in MODES {
        let mut harness = card(daemon(), dark);
        harness.click("pairing-show-code");
        assert_eq!(harness.windows(), [WINDOW_KEY]);
        let tree = harness.window_tree(WINDOW_KEY);
        let image = tree.find("pairing-code-image").expect("the code");
        assert_eq!(image.role, "image");
        assert_eq!(image.name.as_deref(), Some(copy::CODE_LABEL));
        let address = tree.find("pairing-code-address").expect("the address line");
        assert_eq!(
            address.name.as_deref(),
            Some(copy::dials("studio.local:7420").as_str())
        );
        let close = tree.find("pairing-code-close").expect("the close button");
        assert_eq!(close.role, "button");
        let focus = harness.in_window(WINDOW_KEY, |window| {
            window.presented_focus_key().map(str::to_owned)
        });
        assert!(
            close.has_state("focused")
                || focus.as_deref().is_some_and(|key| key.ends_with("pairing-code-close")),
            "the window takes keyboard focus: focus {focus:?}, button {close:?}"
        );
        harness.snapshot_window(WINDOW_KEY, &format!("host-setup-pairing-window-{mode}"));

        harness.press_in_window(WINDOW_KEY, Key::Escape);
        assert!(harness.windows().is_empty(), "Escape closes the window");
        assert!(matches!(
            harness.state().screens.host_setup.pairing.window,
            CodeWindow::Closed
        ));

        harness.click("pairing-show-code");
        harness.click_in_window(WINDOW_KEY, "pairing-code-close");
        assert!(harness.windows().is_empty(), "the button closes the window");
    }
}

#[test]
fn the_window_says_so_when_no_address_can_be_worked_out() {
    // No `hostname` on this host, and a scripted host has no network.
    let mut harness = open(daemon(), true, Section::Machine);
    harness.click("pairing-show-code");
    let tree = harness.window_tree(WINDOW_KEY);
    let problem = tree.find("pairing-code-problem").expect("the reason");
    assert_eq!(problem.name.as_deref(), Some(copy::NO_ADDRESS));
    assert!(tree.find("pairing-code-image").is_none());
}

#[test]
fn replacing_the_token_asks_first() {
    let mut harness = card(daemon(), true);
    harness.click("pairing-token-button");
    assert_eq!(replacements(&harness), 0, "nothing is replaced before the answer");
    assert!(harness.has_text(copy::REPLACE_MESSAGE));
    harness.click("prompt-cancel");
    assert_eq!(replacements(&harness), 0, "cancelling replaces nothing");

    harness.click("pairing-token-button");
    harness.click("prompt-confirm");
    assert_eq!(replacements(&harness), 1);
    assert!(harness.has_text(copy::REPLACED));
}

#[test]
fn creating_the_first_token_does_not_ask() {
    let mut harness = card(listening(Some(EVERY_ADDRESS), ""), true);
    let tree = harness.tree();
    let create = tree.find("pairing-token-button").expect("the create button");
    assert_eq!(create.name.as_deref(), Some(copy::CREATE));
    harness.click("pairing-token-button");
    assert_eq!(replacements(&harness), 1, "there was nothing to break");
}

#[test]
fn copying_the_token_marks_it_secret_on_the_clipboard() {
    let mut harness = card(daemon(), true);
    harness.click("pairing-copy-token");
    let copied = harness
        .runtime()
        .take_copy_request()
        .expect("something was copied");
    assert!(copied.is_secret(), "clipboard histories must skip the token");
    assert!(harness.has_text(copy::COPIED));
}

#[test]
fn a_code_on_show_is_drawn_again_when_the_token_is_replaced() {
    let mut harness = card(daemon(), true);
    harness.click("pairing-show-code");
    harness.click("pairing-token-button");
    harness.click("prompt-confirm");
    assert!(matches!(
        harness.state().screens.host_setup.pairing.window,
        CodeWindow::Showing { .. }
    ));
    assert_eq!(harness.windows(), [WINDOW_KEY]);
}

#[test]
fn a_machine_switch_leaves_no_stale_code_in_the_window() {
    let mut harness = card(daemon(), true);
    harness.click("pairing-show-code");
    harness.dispatch(Msg::MachineChanged {
        daemon: DaemonId::Saved("studio.local:7420".to_owned()),
        label: "studio".to_owned(),
    });
    let tree = harness.window_tree(WINDOW_KEY);
    assert!(tree.find("pairing-code-image").is_none());
    assert!(tree.find("pairing-code-gone").is_some());
}

#[test]
fn on_another_machine_the_card_says_it_is_about_this_computer() {
    let daemon = daemon();
    daemon.set_identity(DaemonId::Saved("studio.local:7420".to_owned()));
    let harness = card(daemon, true);
    let label = harness.state().daemon.label();
    assert!(harness.has_text(&copy::about_this_computer(&label)));
}

/// The security boundary: after every action that touches the token, it is
/// in no element tree, no visible text, no tree dump, no debug print of the
/// state, and no log line.
#[test]
fn the_token_never_reaches_a_tree_a_dump_a_debug_print_or_the_log() {
    let mut harness = card(daemon(), true);
    harness.click("pairing-show-code");
    harness.click("pairing-copy-token");
    let mut seen = vec![
        tree_text(&mut harness),
        harness.window_tree_text(WINDOW_KEY),
        harness.texts().join("\n"),
    ];
    harness.dump_tree("host-setup-pairing-ready");
    harness.click("pairing-token-button");
    harness.click("prompt-confirm");
    seen.push(tree_text(&mut harness));
    seen.push(harness.window_tree_text(WINDOW_KEY));
    seen.push(harness.texts().join("\n"));
    seen.push(harness.in_window(WINDOW_KEY, |window| {
        window
            .elements()
            .into_iter()
            .filter_map(|element| element.text)
            .collect::<Vec<_>>()
            .join("\n")
    }));
    seen.push(format!("{:?}", harness.state().screens.host_setup.pairing));
    let dump = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/rune-snapshots/host-setup-pairing-ready.tree.json");
    seen.push(std::fs::read_to_string(dump).expect("the tree dump was written"));

    assert!(seen.iter().all(|text| !text.is_empty()), "every place was read");
    // The log may well be empty, so it is searched after that check.
    seen.push(harness.state().os.log.entries().join("\n"));
    for (place, text) in seen.iter().enumerate() {
        for token in [TOKEN, NEW_TOKEN] {
            assert!(!text.contains(token), "place {place} shows the token");
        }
    }
    // The control: the same search does find the address, which is not a
    // secret and is on show.
    assert!(seen.iter().any(|text| text.contains("studio.local:7420")));
}
