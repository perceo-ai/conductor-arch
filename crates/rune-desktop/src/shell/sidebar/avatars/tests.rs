//! Repository pictures, through the harness: a scripted host serves them.

use archductor_core::archcar::protocol::ArchcarEvent;

use crate::os::host::HostCall;
use crate::testing::{Harness, fixtures};

const ADDRESS: &str = "https://github.com/perceo-ai.png?size=64";

/// A small picture as PNG bytes.
fn png() -> Vec<u8> {
    let (width, height) = (8_u32, 8_u32);
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|_| [200, 120, 40, 255])
        .collect();
    let path = std::env::temp_dir().join(format!("archductor-avatar-{}.png", std::process::id()));
    rune::render::write_png(&path, width, height, &pixels).expect("a png");
    let bytes = std::fs::read(&path).expect("the png back");
    let _ = std::fs::remove_file(&path);
    bytes
}

/// The repositories changed, as the daemon announces it.
fn repositories_changed() -> ArchcarEvent {
    ArchcarEvent::InventoryChanged {
        scope: "repositories".to_owned(),
        workspace: None,
        repository: None,
    }
}

/// Give the first repository a remote and read the inventory again.
fn give_a_remote(harness: &mut Harness, remote: &str) {
    let remote = remote.to_owned();
    harness.daemon.update_inventory(move |inventory| {
        let repository = inventory.repositories.first_mut().expect("a repository");
        assert_eq!(repository.name, "conductor");
        repository.remote_url = Some(remote);
    });
    harness.emit(repositories_changed());
}

fn wait_for_pictures(harness: &mut Harness) {
    for _ in 0..200 {
        harness.advance(0.06);
        if !harness.state().shell.avatars.pending() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn downloads(harness: &Harness) -> Vec<String> {
    harness
        .state()
        .os
        .host
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            HostCall::Download(url) => Some(url),
            _ => None,
        })
        .collect()
}

#[test]
fn a_repository_with_no_picture_shows_its_first_letter() {
    let harness = Harness::new();
    for heading in [
        "repository-conductor-heading",
        "repository-storefront-heading",
    ] {
        assert!(
            harness.rect_in(heading, "avatar-monogram").is_some(),
            "{heading} has no letter"
        );
        assert!(harness.rect_in(heading, "avatar-picture").is_none());
    }
    assert!(
        harness.has_text("C") && harness.has_text("S"),
        "{:?}",
        harness.texts()
    );
    assert!(
        downloads(&harness).is_empty(),
        "nothing on GitHub, nothing fetched"
    );
    harness.assert_accessible();
}

#[test]
fn a_repository_on_github_shows_its_owners_picture() {
    let mut harness = Harness::new();
    harness.state().os.host.serve(ADDRESS, &png());
    give_a_remote(&mut harness, "git@github.com:perceo-ai/conductor.git");
    wait_for_pictures(&mut harness);

    assert_eq!(downloads(&harness), [ADDRESS]);
    let heading = "repository-conductor-heading";
    let picture = harness
        .rect_in(heading, "avatar-picture")
        .expect("the picture");
    assert!(harness.rect_in(heading, "avatar-monogram").is_none());
    // It stands where the workspace rows' glyphs do, and is as large.
    let glyph = harness
        .rect_in(
            &format!("workspace-{}", fixtures::FIRST_WORKSPACE),
            "avatar",
        )
        .expect("a row's glyph slot");
    assert!(
        (picture[0] - glyph[0]).abs() < 0.01 && (picture[2] - glyph[2]).abs() < 0.01,
        "the picture is at {picture:?}, a row's glyph at {glyph:?}"
    );
    // The other repository has no remote: it keeps its letter.
    assert!(
        harness
            .rect_in("repository-storefront-heading", "avatar-monogram")
            .is_some()
    );
    harness.snapshot("sidebar-avatars-dark");
    harness.assert_accessible();

    // Reading the inventory again asks for nothing new.
    harness.emit(repositories_changed());
    assert_eq!(downloads(&harness).len(), 1);
}

#[test]
fn a_picture_that_cannot_be_fetched_leaves_the_letter() {
    let mut harness = Harness::new();
    give_a_remote(&mut harness, "https://github.com/perceo-ai/conductor");
    wait_for_pictures(&mut harness);
    assert_eq!(downloads(&harness), [ADDRESS], "it was asked for");
    assert!(
        harness
            .rect_in("repository-conductor-heading", "avatar-monogram")
            .is_some()
    );
    // And it is not asked for on every read.
    harness.emit(repositories_changed());
    assert_eq!(downloads(&harness).len(), 1);
}

#[test]
fn a_repository_off_github_is_never_fetched() {
    let mut harness = Harness::new();
    give_a_remote(&mut harness, "https://gitlab.com/perceo-ai/conductor");
    wait_for_pictures(&mut harness);
    assert_eq!(downloads(&harness), Vec::<String>::new());
    assert!(
        harness
            .rect_in("repository-conductor-heading", "avatar-monogram")
            .is_some()
    );
}
