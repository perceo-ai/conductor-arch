//! The file tab among the chat tabs, as the Electron centre panel had it
//! (`docs/rune/parity/04-panels.md`, section 2): it comes first, it comes to
//! the front when a file is opened, its own button closes it, and a chat
//! behind it is not on screen.

use archductor_core::archcar::protocol::ArchcarRequest;

use super::super::strip;
use super::{TALKED, WORKSPACE, open, sent, shown, tab, thread};
use crate::screens::workspace::{alerts, file_tab};
use crate::testing::{Harness, fixtures};

const RETRY: &str = "crates/payments/src/retry.rs";
const README: &str = "README.md";

fn two() -> Vec<archductor_core::archcar::protocol::ArchcarChatThread> {
    vec![thread(TALKED, "Retry queue"), thread(8, "Flaky sync test")]
}

fn open_file(harness: &mut Harness, path: &str) {
    let workspace = fixtures::FIRST_WORKSPACE.to_owned();
    let path = path.to_owned();
    harness.change(|state| file_tab::update(state, file_tab::Msg::Open { workspace, path }));
}

fn open_path(harness: &Harness) -> Option<String> {
    let tab = harness.state().screens.workspace.file_tab.tab(fixtures::FIRST_WORKSPACE);
    tab.open.as_ref().map(|file| file.path.clone())
}

fn is_selected(harness: &Harness, key: &str) -> bool {
    let tree = harness.tree();
    tree.find(key).is_some_and(|node| node.has_state("selected"))
}

#[test]
fn the_file_tab_comes_before_every_chat_tab() {
    let (mut harness, _) = open(two());
    open_file(&mut harness, RETRY);
    let tree = harness.tree();
    let list = tree.find("chat-tabs-1").expect("the tab list");
    let tabs: Vec<&str> = list
        .walk()
        .filter(|node| node.role == "tab")
        .filter_map(|node| node.key.as_deref())
        .collect();
    let file = strip::file_tab_key(WORKSPACE);
    assert_eq!(tabs, [file, tab(TALKED), tab(8)]);
}

#[test]
fn the_file_tabs_own_button_closes_the_file_and_shows_the_chat_again() {
    let (mut harness, _) = open(two());
    let chat = shown(&harness).expect("a chat is showing");
    open_file(&mut harness, RETRY);
    let file = strip::file_tab_key(WORKSPACE);
    assert!(harness.has("file-tab"), "have {:?}", harness.keys());

    harness.click("chat-tab-file-close-1");
    assert!(!harness.has(&file));
    assert!(!harness.has("file-tab"));
    assert_eq!(open_path(&harness), None);
    assert!(is_selected(&harness, &tab(chat)), "the chat is in front again");
    assert_eq!(shown(&harness), Some(chat));
    let closed = sent(&harness, |request| {
        matches!(request, ArchcarRequest::CloseChatThread { .. })
    });
    assert_eq!(closed, 0, "no chat was closed");
}

#[test]
fn opening_a_file_brings_the_file_tab_in_front_of_the_chat() {
    let (mut harness, _) = open(two());
    open_file(&mut harness, RETRY);
    let file = strip::file_tab_key(WORKSPACE);
    harness.click(&tab(8));
    assert!(!harness.has("file-tab"), "the chat covers the file");

    // Another file takes the tab and comes to the front.
    open_file(&mut harness, README);
    assert!(is_selected(&harness, &file));
    assert!(harness.has("file-tab"));
    assert_eq!(open_path(&harness).as_deref(), Some(README));
    assert_eq!(shown(&harness), Some(8), "the chat keeps its place behind");

    // So does the same file opened again from behind a chat.
    harness.click(&tab(8));
    open_file(&mut harness, README);
    assert!(is_selected(&harness, &file));
    assert!(harness.has("file-tab"));
}

#[test]
fn a_chat_behind_an_open_file_is_not_on_screen() {
    let (mut harness, _) = open(two());
    let chat = shown(&harness).expect("a chat is showing");
    assert!(alerts::on_screen(harness.state(), chat));
    open_file(&mut harness, RETRY);
    assert!(harness.has("file-tab"));
    assert!(
        !alerts::on_screen(harness.state(), chat),
        "the file covers the chat, so finishing there is news"
    );

    harness.click(&tab(chat));
    assert!(alerts::on_screen(harness.state(), chat));
}
