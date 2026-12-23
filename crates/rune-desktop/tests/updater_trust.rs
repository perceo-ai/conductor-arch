//! What the updater refuses, against Rune's real update engine.
//!
//! The unit tests beside `os/updater` script the updater's status. These
//! run the engine itself, with the app's own watchers in front of the feed
//! and the signature check exactly as `os/updater/platform.rs` wires them,
//! over a transport that answers from memory. Nothing here reaches the
//! network, and the key is made for each test.
//!
//! One test per row of the WP-29 checklist: a feed that is not signed by
//! the release key, a download that was changed, a feed or a version that
//! goes backwards, and "not now" for a version outliving a restart.

// Tests fail by panicking, and index what they just built.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashMap;
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use archductor_rune::domain::updates::{Delivery, FailureKind, Ready, Status, Version};
use archductor_rune::os::updater::identity;
use archductor_rune::os::updater::platform;
use archductor_rune::os::updater::verdict::{
    Evidence, Phase, WatchedFeed, WatchedVerifier, classify,
};
use archductor_rune::settings::PrefsStore;
use archductor_rune::strings::updates as copy;
use archductor_rune::testing::{FakeDaemon, FakeInventory, Harness, fixtures};
use archductor_rune::update::flush_prefs;
use rune_update::engine::UpdateEngine;
use rune_update::feed::static_json::StaticJsonFeed;
use rune_update::feed::{Feed, FeedOutcome};
use rune_update::model::{
    InstallKind, Payload, TargetArch, TargetOs, TargetPlatform, UpdateErrorKind,
};
use rune_update::packaging::manifest::{
    Ed25519Keypair, ManifestBuildInput, TargetArtifactInput, build_and_sign_manifest,
    generate_keypair, sha256_checksum,
};
use rune_update::store::{MemoryUpdateStore, StoreData, UpdateStore};
use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};
use rune_update::trust::Ed25519Verifier;

const FEED_URL: &str = "https://updates.test/feed.json";
const PAYLOAD_URL: &str = "https://updates.test/archductor.app.zip";
const INSTALLED: &str = "5.0.0";
const NEWER: &str = "5.1.0";

/// One system is enough: the rules under test are the same on all three.
const PLATFORM: TargetPlatform = TargetPlatform {
    os: TargetOs::Macos,
    arch: TargetArch::Aarch64,
    install: InstallKind::MacosApp,
};

/// A server that exists only in memory, and remembers what it was asked.
#[derive(Default)]
struct Served {
    files: Mutex<HashMap<String, Vec<u8>>>,
    asked: Mutex<Vec<String>>,
}

impl Served {
    fn put(&self, url: &str, bytes: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(url.to_owned(), bytes.to_vec());
    }

    fn asked_for(&self, url: &str) -> bool {
        self.asked.lock().unwrap().iter().any(|asked| asked == url)
    }
}

impl Transport for Served {
    fn get(&self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        self.asked.lock().unwrap().push(request.url.clone());
        let files = self.files.lock().unwrap();
        let (status, body) = match files.get(&request.url) {
            Some(bytes) => (200, bytes.clone()),
            None => (404, Vec::new()),
        };
        Ok(HttpResponse {
            status,
            headers: vec![("content-length".to_owned(), body.len().to_string())],
            body: Box::new(Cursor::new(body)),
        })
    }
}

fn public_key(pair: &Ed25519Keypair) -> [u8; 32] {
    let hex = pair.public_key_hex();
    let mut key = [0_u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).unwrap();
    }
    key
}

/// A feed offering `payload` as `version`, numbered `sequence`, signed with
/// `signer` or not signed at all.
fn feed(version: &str, sequence: u64, payload: &[u8], signer: Option<&Edkey>) -> String {
    let input = ManifestBuildInput {
        app: identity::APP_SLUG.to_owned(),
        artifact: identity::ARTIFACT.to_owned(),
        channel: identity::CHANNEL.to_owned(),
        sequence,
        version: version.to_owned(),
        rollout_percent: 100,
        required: false,
        notes: None,
        targets: vec![TargetArtifactInput {
            target_key: PLATFORM.target_key().to_owned(),
            url: PAYLOAD_URL.to_owned(),
            size: u64::try_from(payload.len()).unwrap(),
            checksum: sha256_checksum(payload),
            patches: Vec::new(),
        }],
    };
    build_and_sign_manifest(&input, signer.map(|pair| pair.0.secret_key())).unwrap()
}

/// A key pair, named so the helpers read as what they are for.
struct Edkey(Ed25519Keypair);

fn key() -> Edkey {
    Edkey(generate_keypair().unwrap())
}

/// The app's updater as `os/updater/platform.rs` builds it, except for
/// where it reads from, what it remembers in, and whose key it trusts.
struct Updater {
    engine: UpdateEngine,
    served: Arc<Served>,
    evidence: Arc<Evidence>,
}

impl Updater {
    fn trusting(release: &Edkey) -> Self {
        let mut config = platform::config().expect("the app's updater settings");
        config.trust.ed25519_public_keys = vec![public_key(&release.0)];
        INSTALLED.clone_into(&mut config.current_version);

        let served = Arc::new(Served::default());
        let evidence = Arc::new(Evidence::default());
        let store: Arc<dyn UpdateStore> = Arc::new(MemoryUpdateStore::new(StoreData::default()));
        let published: Arc<dyn Feed> =
            Arc::new(StaticJsonFeed::new(FEED_URL).with_expected_identity(
                identity::APP_SLUG,
                identity::ARTIFACT,
                identity::CHANNEL,
            ));
        let watched = WatchedFeed {
            inner: published,
            store: Arc::clone(&store),
            evidence: Arc::clone(&evidence),
            channel: config.feed_channel.clone(),
        };
        let transport: Arc<dyn Transport> = served.clone();
        let engine = UpdateEngine::new(config, Arc::new(watched), transport, store)
            .with_signature_verifier(Arc::new(WatchedVerifier {
                inner: Ed25519Verifier,
                evidence: Arc::clone(&evidence),
            }));
        Self {
            engine,
            served,
            evidence,
        }
    }

    /// Publish `feed` and what it points at, then look.
    fn look(&self, feed: &str, payload: &[u8]) -> Looked {
        self.served.put(FEED_URL, feed.as_bytes());
        self.served.put(PAYLOAD_URL, payload);
        let outcome = self.engine.check_feed(PLATFORM, &[]);
        let offered = match &outcome {
            Ok(FeedOutcome::Available(candidate)) => candidate.offer.payload.clone(),
            _ => None,
        };
        Looked {
            offered,
            error: outcome.err().map(|error| error.kind().clone()),
            verdict: classify(self.evidence.observed(Phase::Check, None)),
        }
    }
}

/// How one look at the feed went.
struct Looked {
    /// The download on offer, when the feed was accepted and is newer.
    offered: Option<Payload>,
    error: Option<UpdateErrorKind>,
    /// What the app would tell the person, had this been a failure.
    verdict: FailureKind,
}

fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "archductor-rune-updater-trust-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn a_feed_signed_with_the_release_key_is_offered_and_its_download_checks_out() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"the new version".repeat(64);
    let looked = updater.look(&feed(NEWER, 2, &payload, Some(&release)), &payload);
    assert!(looked.error.is_none(), "{:?}", looked.error);
    let offered = looked.offered.expect("the newer version is offered");

    let folder = scratch("good");
    let file = updater
        .engine
        .download_verified_payload(&offered, &folder, "update.zip", |_| {})
        .expect("a download that matches its feed is kept");
    assert_eq!(std::fs::read(file).unwrap(), payload);
}

#[test]
fn a_feed_signed_with_another_key_is_refused_as_not_trusted() {
    let (release, someone_else) = (key(), key());
    let updater = Updater::trusting(&release);
    let payload = b"not from us".repeat(64);
    let looked = updater.look(&feed(NEWER, 2, &payload, Some(&someone_else)), &payload);
    assert!(looked.offered.is_none());
    assert!(
        matches!(looked.error, Some(UpdateErrorKind::Verification(_))),
        "{:?}",
        looked.error
    );
    assert_eq!(looked.verdict, FailureKind::NotTrusted);
    assert!(looked.verdict.is_refusal(), "the person is told");
    assert!(
        !updater.served.asked_for(PAYLOAD_URL),
        "nothing is downloaded on the word of a feed that is not trusted"
    );
}

#[test]
fn a_feed_with_no_signature_is_refused_as_not_trusted() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"unsigned".repeat(64);
    let looked = updater.look(&feed(NEWER, 2, &payload, None), &payload);
    assert!(looked.offered.is_none());
    assert!(
        matches!(looked.error, Some(UpdateErrorKind::Verification(_))),
        "{:?}",
        looked.error
    );
    assert_eq!(looked.verdict, FailureKind::NotTrusted);
    assert!(!updater.served.asked_for(PAYLOAD_URL));
}

#[test]
fn a_feed_changed_after_signing_is_refused_as_not_trusted() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"signed as one version".repeat(64);
    // The signature covers the version: the same feed claiming another one
    // no longer matches it.
    let changed = feed(NEWER, 2, &payload, Some(&release)).replace(NEWER, "9.0.0");
    let looked = updater.look(&changed, &payload);
    assert!(looked.offered.is_none());
    assert_eq!(looked.verdict, FailureKind::NotTrusted);
}

#[test]
fn a_download_that_was_changed_is_refused_and_nothing_is_kept() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"what the feed was signed over".repeat(64);
    let looked = updater.look(&feed(NEWER, 2, &payload, Some(&release)), &payload);
    let offered = looked.offered.expect("the feed itself is good");

    // Same length, one byte different: only the digest can tell.
    let mut tampered = payload.clone();
    tampered[100] ^= 0x01;
    updater.served.put(PAYLOAD_URL, &tampered);
    let folder = scratch("tampered");
    let outcome = updater
        .engine
        .download_verified_payload(&offered, &folder, "update.zip", |_| {});
    assert!(outcome.is_err(), "a changed download is not handed on");
    assert_eq!(
        std::fs::read_dir(&folder).unwrap().count(),
        0,
        "and no part of it is left on disk"
    );

    // A download cut short is refused the same way.
    updater
        .served
        .put(PAYLOAD_URL, &payload[..payload.len() - 1]);
    let outcome = updater
        .engine
        .download_verified_payload(&offered, &folder, "update.zip", |_| {});
    assert!(outcome.is_err());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

#[test]
fn a_feed_numbered_below_one_already_accepted_is_not_offered() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"release five".repeat(64);
    let accepted = updater.look(&feed(NEWER, 5, &payload, Some(&release)), &payload);
    assert!(accepted.offered.is_some());

    // An old feed served again, properly signed, offering something that
    // looks newer still.
    let replayed = b"an old release with a known hole".repeat(64);
    let looked = updater.look(&feed("5.2.0", 4, &replayed, Some(&release)), &replayed);
    assert!(looked.offered.is_none(), "a replayed feed offers nothing");
    assert!(
        matches!(
            looked.error,
            None | Some(UpdateErrorKind::DowngradeRejected { .. })
        ),
        "{:?}",
        looked.error
    );
    if looked.error.is_some() {
        assert_eq!(looked.verdict, FailureKind::Older);
    }
}

#[test]
fn the_same_number_on_a_different_download_is_refused() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"release five".repeat(64);
    assert!(
        updater
            .look(&feed(NEWER, 5, &payload, Some(&release)), &payload)
            .offered
            .is_some()
    );
    let other = b"release five, but not the same bytes".repeat(64);
    let looked = updater.look(&feed(NEWER, 5, &other, Some(&release)), &other);
    assert!(looked.offered.is_none());
    assert!(
        matches!(
            looked.error,
            Some(UpdateErrorKind::EquivocationRejected { .. })
        ),
        "{:?}",
        looked.error
    );
    // How the app words this is not pinned here yet: the engine refuses it
    // after the feed has been read, where the app's watchers do not see it,
    // so today it is told as a failed check. See the note in PR #418.
}

#[test]
fn an_older_version_is_never_offered_however_its_feed_is_numbered() {
    let release = key();
    let updater = Updater::trusting(&release);
    let payload = b"last year's release".repeat(64);
    for older in ["4.9.9", INSTALLED] {
        let looked = updater.look(&feed(older, 99, &payload, Some(&release)), &payload);
        assert!(looked.offered.is_none(), "{older} is not an update");
        assert!(
            looked.error.is_none(),
            "and is not a failure: {:?}",
            looked.error
        );
    }
}

// --- "Not now" for a version, across a restart --------------------------------

const DISMISSED: &str = "9.9.9";

fn quiet_daemon() -> FakeDaemon {
    FakeDaemon::with_inventory(FakeInventory {
        repositories: vec![fixtures::repository(1, "conductor")],
        workspaces: vec![fixtures::workspace(1, "sidebar-polish", "conductor")],
        archductors: Vec::new(),
    })
}

fn app_on(prefs: &std::path::Path) -> Harness {
    Harness::builder()
        .daemon(quiet_daemon())
        .prefs(PrefsStore::file(prefs.to_owned()))
        .start()
}

fn ready(harness: &mut Harness, version: &str) {
    harness.state().os.updater.script(Status::Ready(Ready {
        version: Version::parse(version).unwrap(),
        delivery: Delivery::Restart,
    }));
    harness.advance(0.1);
}

fn prompts(harness: &Harness) -> Vec<String> {
    let toasts = &harness.state().overlays.toasts;
    toasts.messages().into_iter().map(str::to_owned).collect()
}

#[test]
fn not_now_for_a_version_outlives_a_restart_and_the_next_version_asks_again() {
    let prefs = scratch("dismissed").join("prefs.json");
    let mut first = app_on(&prefs);
    ready(&mut first, DISMISSED);
    assert_eq!(prompts(&first), [copy::ready(DISMISSED)]);
    let close = first
        .keys()
        .into_iter()
        .find(|key| key.starts_with("toast-") && key.ends_with("-close"))
        .expect("the prompt can be closed");
    first.click(&close);
    assert_eq!(prompts(&first), Vec::<String>::new());
    first.change(flush_prefs);
    drop(first);

    let mut again = app_on(&prefs);
    ready(&mut again, DISMISSED);
    assert_eq!(
        prompts(&again),
        Vec::<String>::new(),
        "the answer was kept: the same version does not ask again"
    );
    ready(&mut again, "10.0.0");
    assert_eq!(prompts(&again), [copy::ready("10.0.0")]);
}
