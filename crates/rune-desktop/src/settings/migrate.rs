//! Bringing a document written by an older build up to the current shape.
//!
//! Each step takes the document from one version to the next and nothing
//! else; [`upgrade`] runs the steps a file still needs, in order. A step
//! works on the raw JSON because the old shape no longer has a type.
//!
//! To change the shape: bump `PREFS_VERSION`, add a step to [`STEPS`], and
//! add a test with a file of the old shape.

use serde_json::{Map, Value, json};

use super::device::PREFS_VERSION;

/// A document as it sits in the file.
pub type Document = Map<String, Value>;

/// `STEPS[n]` takes a version `n` document to version `n + 1`.
const STEPS: &[fn(&mut Document)] = &[stamp_a_version, split_into_sections];

/// The version a document says it is. A document with no version is from
/// before versions were written: version 0. `None` when the version is not a
/// number this app could have written.
pub fn version_of(document: &Document) -> Option<u32> {
    match document.get("version") {
        None => Some(0),
        Some(version) => version.as_u64().and_then(|version| version.try_into().ok()),
    }
}

/// Run every step `document` still needs.
pub fn upgrade(document: &mut Document, from: u32) {
    for step in STEPS.iter().skip(from as usize) {
        step(document);
    }
    document.insert("version".to_owned(), json!(PREFS_VERSION));
}

/// 0 to 1. The first files had no version; nothing else changed.
fn stamp_a_version(_: &mut Document) {}

/// 1 to 2. Version 1 was one flat object. Version 2 groups fields into
/// sections and keeps per-daemon state per daemon, keyed by workspace id.
///
/// - `sidebar_width` and `sidebar_open` move into `window`.
/// - `collapsed_sections` moves to the local daemon's view: version 1 could
///   only ever be pointed at one daemon without mixing them up.
/// - `pinned_workspaces` held workspace *names*, which version 2 does not
///   key by, and a file has no way to look up the id behind a name. The pins
///   are dropped. Version 1 only ever shipped in development builds.
fn split_into_sections(document: &mut Document) {
    let mut window = Document::new();
    for field in ["sidebar_width", "sidebar_open"] {
        if let Some(value) = document.remove(field) {
            window.insert(field.to_owned(), value);
        }
    }
    document.insert("window".to_owned(), Value::Object(window));

    document.remove("pinned_workspaces");
    let collapsed = document
        .remove("collapsed_sections")
        .filter(|sections| sections.as_array().is_some_and(|list| !list.is_empty()));
    let daemons = collapsed.map_or_else(Vec::new, |collapsed| {
        vec![json!({
            "daemon": { "kind": "local" },
            "view": { "collapsed_sections": collapsed },
        })]
    });
    document.insert("daemons".to_owned(), Value::Array(daemons));
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Document, STEPS, upgrade, version_of};
    use crate::daemon::DaemonId;
    use crate::settings::{DevicePrefs, PREFS_VERSION};

    fn document(value: Value) -> Document {
        match value {
            Value::Object(document) => document,
            other => panic!("{other} is not a document"),
        }
    }

    #[test]
    fn there_is_one_step_for_every_version_before_this_one() {
        assert_eq!(STEPS.len(), PREFS_VERSION as usize);
    }

    #[test]
    fn a_missing_version_is_zero_and_a_strange_one_is_refused() {
        assert_eq!(version_of(&document(json!({}))), Some(0));
        assert_eq!(version_of(&document(json!({ "version": 2 }))), Some(2));
        for strange in [json!("2"), json!(-1), json!(1.5), json!(null)] {
            assert_eq!(version_of(&document(json!({ "version": strange }))), None);
        }
    }

    #[test]
    fn a_version_one_file_becomes_sections() {
        let mut old = document(json!({
            "version": 1,
            "sidebar_width": 300.0,
            "sidebar_open": false,
            "pinned_workspaces": ["tokyo", "lisbon"],
            "collapsed_sections": ["archductors", "repository-conductor"],
        }));
        upgrade(&mut old, 1);
        let prefs: DevicePrefs = serde_json::from_value(Value::Object(old)).unwrap();

        assert_eq!(prefs.version, PREFS_VERSION);
        assert!((prefs.window.sidebar_width - 300.0).abs() < f32::EPSILON);
        assert!(!prefs.window.sidebar_open);
        let local = prefs.view(&DaemonId::Local);
        assert!(local.collapsed_sections.contains("repository-conductor"));
        assert!(local.collapsed_sections.contains("archductors"));
        assert!(
            local.pinned_workspaces.is_empty(),
            "pins by name cannot become pins by id"
        );
    }

    #[test]
    fn a_file_from_before_versions_runs_every_step() {
        let mut oldest = document(json!({ "sidebar_width": 250.0 }));
        upgrade(&mut oldest, 0);
        let prefs: DevicePrefs = serde_json::from_value(Value::Object(oldest)).unwrap();
        assert!((prefs.window.sidebar_width - 250.0).abs() < f32::EPSILON);
        assert!(
            prefs.window.sidebar_open,
            "a field the file lacks is the default"
        );
        assert_eq!(prefs.daemons, DevicePrefs::default().daemons);
    }

    #[test]
    fn a_current_file_is_left_alone() {
        let current = serde_json::to_value(DevicePrefs::default()).unwrap();
        let mut upgraded = document(current.clone());
        upgrade(&mut upgraded, PREFS_VERSION);
        assert_eq!(Value::Object(upgraded), current);
    }
}
