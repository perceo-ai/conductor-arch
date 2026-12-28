use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use super::{LoadReport, PrefsStore, SaveOutcome};
use crate::daemon::DaemonId;
use crate::domain::WorkspaceId;
use crate::settings::device::tests::changed_everywhere;
use crate::settings::{DevicePrefs, PREFS_VERSION};
use crate::theme::size;

/// An empty folder of this test's own, and the settings file inside it.
fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("archductor-rune-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("prefs.json")
}

fn files_beside(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `save_soon`, with the outcome of each write delivered to the receiver.
fn save_soon(store: &PrefsStore, prefs: &DevicePrefs) -> Receiver<SaveOutcome> {
    let (sender, receiver) = channel();
    store.save_soon(prefs, move |outcome| {
        let _ = sender.send(outcome);
    });
    receiver
}

#[test]
fn a_first_run_starts_with_defaults() {
    let loaded = PrefsStore::file(scratch("first-run")).load();
    assert_eq!(loaded.prefs, DevicePrefs::default());
    assert_eq!(loaded.report, LoadReport::Fresh);

    let loaded = PrefsStore::memory().load();
    assert_eq!(loaded.prefs, DevicePrefs::default());
    assert_eq!(loaded.report, LoadReport::NotStored);
    assert!(matches!(
        loaded.store.save_now(&changed_everywhere()),
        SaveOutcome::Saved
    ));
}

#[test]
fn what_is_saved_is_read_back() {
    let path = scratch("round-trip");
    let prefs = changed_everywhere();
    assert!(matches!(
        PrefsStore::file(path.clone()).save_now(&prefs),
        SaveOutcome::Saved
    ));

    let loaded = PrefsStore::file(path.clone()).load();
    assert_eq!(loaded.prefs, prefs);
    assert_eq!(loaded.report, LoadReport::Current);
    assert_eq!(loaded.store.path(), Some(path.as_path()));
    assert_eq!(
        files_beside(&path),
        ["prefs.json"],
        "the staging file is gone once the write lands"
    );
}

#[test]
fn an_older_file_is_brought_up_to_date_and_stays_ours_to_rewrite() {
    let path = scratch("migrate");
    let old = r#"{"version":1,"sidebar_width":9000.0,"collapsed_sections":["archductors"]}"#;
    std::fs::write(&path, old).unwrap();

    let loaded = PrefsStore::file(path.clone()).load();
    assert_eq!(loaded.report, LoadReport::Migrated { from: 1 });
    assert_eq!(loaded.prefs.version, PREFS_VERSION);
    assert!((loaded.prefs.window.sidebar_width - size::SIDEBAR_MAX).abs() < f32::EPSILON);
    assert!(
        loaded
            .prefs
            .view(&DaemonId::Local)
            .collapsed_sections
            .contains("archductors")
    );
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        old,
        "reading changes nothing on disk"
    );

    assert!(matches!(
        loaded.store.save_now(&loaded.prefs),
        SaveOutcome::Saved
    ));
    let again = PrefsStore::file(path).load();
    assert_eq!(again.report, LoadReport::Current);
    assert_eq!(again.prefs, loaded.prefs);
}

#[test]
fn a_damaged_file_is_kept_aside_and_reported_not_overwritten() {
    for damaged in [
        "not json",
        "[1, 2, 3]",
        r#"{"version":"two"}"#,
        r#"{"version":2,"window":{"sidebar_open":"yes"}}"#,
    ] {
        let path = scratch("damaged");
        std::fs::write(&path, damaged).unwrap();

        let loaded = PrefsStore::file(path.clone()).load();
        assert_eq!(loaded.prefs, DevicePrefs::default(), "{damaged}");
        let LoadReport::Damaged { kept } = &loaded.report else {
            panic!("{damaged} was reported as {:?}", loaded.report);
        };
        assert_eq!(std::fs::read_to_string(kept).unwrap(), damaged);
        assert!(!path.exists(), "the damaged file is no longer in the way");

        assert!(matches!(
            loaded.store.save_now(&loaded.prefs),
            SaveOutcome::Saved
        ));
        assert_eq!(
            std::fs::read_to_string(kept).unwrap(),
            damaged,
            "saving afterwards leaves the kept copy alone"
        );
        assert_eq!(files_beside(&path).len(), 2);
    }
}

#[test]
fn a_file_from_a_newer_build_is_never_overwritten() {
    let path = scratch("newer");
    let newer = r#"{"version":999,"window":{"sidebar_open":false},"added_later":[1,2]}"#;
    std::fs::write(&path, newer).unwrap();

    let loaded = PrefsStore::file(path.clone()).load();
    assert_eq!(loaded.prefs, DevicePrefs::default());
    assert_eq!(loaded.report, LoadReport::Newer { version: 999 });
    assert_eq!(loaded.store.path(), None, "nothing is written this run");

    let _ = loaded.store.save_now(&changed_everywhere());
    drop(save_soon(&loaded.store, &changed_everywhere()));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
}

#[test]
fn a_file_that_cannot_be_read_is_reported_and_left_alone() {
    // A folder where the file should be: reading it fails, and not because
    // it is missing.
    let path = scratch("unreadable");
    std::fs::create_dir_all(&path).unwrap();

    let loaded = PrefsStore::file(path.clone()).load();
    assert_eq!(loaded.prefs, DevicePrefs::default());
    assert!(matches!(
        &loaded.report,
        LoadReport::Unreadable { path: reported, .. } if *reported == path
    ));
    assert_eq!(loaded.store.path(), None);
}

#[test]
fn many_quick_changes_are_written_once_with_the_newest_value() {
    let path = scratch("debounce");
    let store = PrefsStore::file_without_timer(path.clone());
    let mut prefs = DevicePrefs::default();

    let mut outcomes = Vec::new();
    for workspace in 1..=3 {
        prefs
            .view_mut(&DaemonId::Local)
            .toggle_pin(WorkspaceId(workspace));
        outcomes.push(save_soon(&store, &prefs));
    }
    assert!(!path.exists(), "nothing is written until the wait is over");

    store.fire_timer();
    assert_eq!(PrefsStore::file(path.clone()).load().prefs, prefs);
    let told: Vec<bool> = outcomes
        .iter()
        .map(|outcome| matches!(outcome.try_recv(), Ok(SaveOutcome::Saved)))
        .collect();
    assert_eq!(
        told,
        [false, false, true],
        "only the write that happened reports"
    );

    std::fs::remove_file(&path).unwrap();
    store.fire_timer();
    assert!(
        !path.exists(),
        "a timer with nothing waiting writes nothing"
    );
}

#[test]
fn saving_now_wins_over_a_change_still_waiting() {
    let path = scratch("flush");
    let store = PrefsStore::file_without_timer(path.clone());
    let older = DevicePrefs::default();
    let newer = changed_everywhere();

    let waiting = save_soon(&store, &older);
    assert!(matches!(store.save_now(&newer), SaveOutcome::Saved));
    store.fire_timer();

    assert_eq!(
        PrefsStore::file(path).load().prefs,
        newer,
        "the late timer must not put the older document back"
    );
    assert!(waiting.try_recv().is_err());
}

#[test]
fn a_write_that_reaches_the_disk_late_does_not_undo_a_newer_one() {
    // The timer took its document, a newer one was saved, and only then did
    // the timer get to the disk.
    let path = scratch("late-write");
    let store = PrefsStore::file_without_timer(path.clone());
    assert!(store.write_out_of_turn(&changed_everywhere()).is_none());
    assert_eq!(PrefsStore::file(path).load().prefs, DevicePrefs::default());
}

#[test]
fn the_real_timer_writes_without_being_asked_again() {
    let path = scratch("timer");
    let store = PrefsStore::file(path.clone());
    let prefs = changed_everywhere();
    let outcome = save_soon(&store, &prefs);
    assert!(matches!(
        outcome.recv_timeout(std::time::Duration::from_secs(30)),
        Ok(SaveOutcome::Saved)
    ));
    assert_eq!(PrefsStore::file(path).load().prefs, prefs);
}

#[test]
fn a_failed_save_is_reported_and_so_is_the_recovery() {
    let path = scratch("failure");
    let store = PrefsStore::file_without_timer(path.clone());
    let prefs = changed_everywhere();

    // A folder in the file's place: the rename over it fails.
    std::fs::create_dir_all(&path).unwrap();
    let SaveOutcome::Failed(error) = store.save_now(&prefs) else {
        panic!("writing over a folder must fail");
    };
    assert!(error.to_string().contains("prefs.json"), "{error}");
    assert_eq!(
        files_beside(&path),
        ["prefs.json"],
        "a failed write leaves no staging file behind"
    );

    std::fs::remove_dir(&path).unwrap();
    let outcome = save_soon(&store, &prefs);
    store.fire_timer();
    assert!(matches!(outcome.try_recv(), Ok(SaveOutcome::Recovered)));
    assert!(matches!(store.save_now(&prefs), SaveOutcome::Saved));
}

#[cfg(unix)]
#[test]
fn only_this_account_can_read_the_file_even_when_it_was_open_to_others() {
    use std::os::unix::fs::PermissionsExt;

    let path = scratch("private");
    std::fs::write(&path, "{}").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    let store = PrefsStore::file(path.clone());
    let outcome = store.save_now(&changed_everywhere());
    assert!(matches!(outcome, SaveOutcome::Saved), "{outcome:?}");
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
