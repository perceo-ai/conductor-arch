//! Repository pictures, through the harness: a scripted host serves them.

use std::sync::atomic::{AtomicUsize, Ordering};

use archductor_core::archcar::protocol::ArchcarEvent;

use crate::os::host::HostCall;
use crate::testing::{Harness, fixtures};

const ADDRESS: &str = "https://github.com/perceo-ai.png?size=64";
/// Counts the pictures [`png`] has drawn, so each gets a file of its own.
static MADE: AtomicUsize = AtomicUsize::new(0);

/// A small picture as PNG bytes.
fn png() -> Vec<u8> {
    let (width, height) = (8_u32, 8_u32);
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|_| [200, 120, 40, 255])
        .collect();
    // A file for each call: tests drawing pictures run side by side.
    let path = std::env::temp_dir().join(format!(
        "archductor-avatar-{}-{}.png",
        std::process::id(),
        MADE.fetch_add(1, Ordering::Relaxed)
    ));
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

/// Give `name` a remote and read the inventory again.
fn give_a_remote_to(harness: &mut Harness, name: &str, remote: &str) {
    let (name, remote) = (name.to_owned(), remote.to_owned());
    harness.daemon.update_inventory(move |inventory| {
        let repository = inventory
            .repositories
            .iter_mut()
            .find(|repository| repository.name == name)
            .expect("the repository");
        repository.remote_url = Some(remote);
    });
    harness.emit(repositories_changed());
}

#[test]
fn an_owners_picture_is_downloaded_once_across_inventory_reads() {
    let mut harness = Harness::new();
    harness.state().os.host.serve(ADDRESS, &png());
    give_a_remote(&mut harness, "git@github.com:perceo-ai/conductor.git");
    wait_for_pictures(&mut harness);
    assert_eq!(downloads(&harness), [ADDRESS]);

    // A later read brings a second repository of the same owner.
    give_a_remote_to(
        &mut harness,
        "storefront",
        "git@github.com:perceo-ai/storefront.git",
    );
    wait_for_pictures(&mut harness);

    assert_eq!(
        downloads(&harness),
        [ADDRESS],
        "the owner's picture was downloaded again"
    );
    let heading = "repository-storefront-heading";
    assert!(harness.rect_in(heading, "avatar-picture").is_some());
    assert!(harness.rect_in(heading, "avatar-monogram").is_none());
}

#[test]
fn a_repository_that_shows_up_later_uses_the_picture_already_here() {
    let mut harness = Harness::new();
    harness.state().os.host.serve(ADDRESS, &png());
    give_a_remote(&mut harness, "git@github.com:perceo-ai/conductor.git");
    wait_for_pictures(&mut harness);
    // Nothing usable can be fetched from now on: asked again, the address
    // gives what is not a picture, and the heading would keep its letter.
    harness.state().os.host.serve(ADDRESS, b"not a picture");

    give_a_remote_to(
        &mut harness,
        "storefront",
        "https://github.com/perceo-ai/storefront",
    );
    wait_for_pictures(&mut harness);

    assert_eq!(downloads(&harness).len(), 1, "nothing more was asked for");
    let heading = "repository-storefront-heading";
    assert!(
        harness.rect_in(heading, "avatar-picture").is_some(),
        "the picture already here is not shown"
    );
    assert!(harness.rect_in(heading, "avatar-monogram").is_none());
}

#[test]
fn repositories_of_one_owner_found_in_one_read_share_one_download() {
    let mut harness = Harness::new();
    harness.state().os.host.serve(ADDRESS, &png());
    harness.daemon.update_inventory(|inventory| {
        for repository in &mut inventory.repositories {
            repository.remote_url =
                Some(format!("git@github.com:perceo-ai/{}.git", repository.name));
        }
    });
    harness.emit(repositories_changed());
    wait_for_pictures(&mut harness);

    assert_eq!(downloads(&harness), [ADDRESS]);
    for heading in [
        "repository-conductor-heading",
        "repository-storefront-heading",
    ] {
        assert!(
            harness.rect_in(heading, "avatar-picture").is_some(),
            "{heading} has no picture"
        );
    }
}

/// An account's own photo: GitHub sends those as JPEG whatever the address
/// ends in. A white disc on blue, made for this test.
const PHOTO: &[u8] = include_bytes!("account.jpg");

/// Every cause of a letter where a picture was due, side by side.
#[test]
fn a_nickname_a_photo_and_a_renamed_account_all_show_a_picture() {
    let mut harness = Harness::new();
    let host = &harness.state().os.host;
    host.serve("https://github.com/ada.png?size=64", PHOTO);
    // The renamed account has nothing at its old address.
    host.answer(
        "gh",
        "api",
        Ok("https://avatars.githubusercontent.com/u/1?v=4\n"),
    );
    host.serve(
        "https://avatars.githubusercontent.com/u/1?v=4&size=64",
        &png(),
    );
    harness.daemon.update_inventory(|inventory| {
        let mut local = fixtures::repository(90, "no-remote");
        local.remote_url = None;
        inventory.repositories.push(local);
        for repository in &mut inventory.repositories {
            let (remote, github) = match repository.name.as_str() {
                "conductor" => ("git@github-work:ada/conductor.git", "ada/conductor"),
                "storefront" => (
                    "https://github.com/old-name/storefront.git",
                    "old-name/storefront",
                ),
                _ => continue,
            };
            repository.remote_url = Some(remote.to_owned());
            repository.github_repository = Some(github.to_owned());
        }
    });
    harness.emit(repositories_changed());
    wait_for_pictures(&mut harness);

    for heading in [
        "repository-conductor-heading",
        "repository-storefront-heading",
    ] {
        assert!(
            harness.rect_in(heading, "avatar-picture").is_some(),
            "{heading} has no picture"
        );
    }
    // Nothing to show for this one: a letter on a tile, never a gap.
    assert!(
        harness
            .rect_in("repository-no-remote-heading", "avatar-monogram")
            .is_some()
    );
    harness.snapshot("sidebar-avatars-causes-dark");
    harness.assert_accessible();
}

#[test]
fn a_picture_is_asked_for_once_the_daemon_can_say_whose_it_is() {
    let mut harness = Harness::new();
    harness.state().os.host.serve(ADDRESS, &png());
    // A daemon from before it followed nicknames.
    give_a_remote(&mut harness, "git@github-work:perceo-ai/conductor.git");
    wait_for_pictures(&mut harness);
    assert_eq!(downloads(&harness), [] as [String; 0]);

    harness.daemon.update_inventory(|inventory| {
        let repository = inventory.repositories.first_mut().expect("a repository");
        repository.github_repository = Some("perceo-ai/conductor".to_owned());
    });
    harness.emit(repositories_changed());
    wait_for_pictures(&mut harness);
    assert_eq!(downloads(&harness), [ADDRESS]);
    assert!(
        harness
            .rect_in("repository-conductor-heading", "avatar-picture")
            .is_some()
    );
}
