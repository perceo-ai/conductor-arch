//! Files whose path is wider than the panel, and lists longer than it.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use crate::screens::workspace::tests::review::{WORKSPACE, daemon, file};
use crate::state::Route;
use crate::testing::Harness;

const FOLDER: &str = "crates/payments/src/background/workers/scheduling/persistence/strategies";

fn start(names: &[&str]) -> Harness {
    let paths: Vec<String> = names.iter().map(|name| format!("{FOLDER}/{name}")).collect();
    let daemon = daemon();
    daemon.respond(move |request| match request {
        ArchcarRequest::GetWorkspaceChanges { workspace, scope } => {
            Some(ArchcarResponse::WorkspaceChanges {
                workspace: workspace.clone(),
                scope: scope.clone(),
                files: paths.iter().map(|path| file(path, Some((1, 1)))).collect(),
            })
        }
        _ => None,
    });
    Harness::builder()
        .daemon(daemon)
        .route(Route::Workspace { name: WORKSPACE.to_owned() })
        .start()
}

/// Two files deep in one folder read apart: the folder is what is cut.
#[test]
fn a_long_path_keeps_its_file_name() {
    let mut app = start(&["retry.rs", "queue.rs"]);
    app.snapshot("names-long-paths");
    let mut name = |file: &str| {
        let label = app.rect_in(&format!("change-{FOLDER}/{file}"), "label").unwrap();
        app.picture(label)
    };
    let (retry, queue) = (name("retry.rs"), name("queue.rs"));
    assert_eq!(retry.len(), queue.len());
    assert!(retry != queue, "both rows draw the same words");
    app.click(&format!("change-{FOLDER}/retry.rs"));
    app.snapshot("names-long-path-open");
}

/// Pointing at a cut path shows all of it, beside what changed in the file.
#[test]
fn pointing_at_a_long_path_shows_all_of_it() {
    let mut app = start(&["retry.rs"]);
    let row = format!("change-{FOLDER}/retry.rs");
    let [x, y, _, height] = app.rect_in(&row, "label").unwrap();
    let help = app.tooltip_at(x + 4.0, y + height / 2.0).unwrap();
    app.snapshot("names-long-path-help");
    assert!(help.contains(&format!("{FOLDER}/retry.rs")), "{help}");
}

/// The edge with more behind it fades, and only that one.
#[test]
fn a_long_list_fades_where_there_is_more() {
    let names: Vec<String> = (10..70).map(|index| format!("worker_{index}.rs")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut app = start(&names);
    app.snapshot("names-list-top");
    let [x, y, width, height] = app.rect("changes-list").unwrap();
    let (_, end) = app.scroll_position("changes-list").unwrap();
    assert!(end > 0.0, "the files past the panel's end cannot be reached");
    // How far the brightest pixel stands out of the ground, near an edge.
    let ink = |app: &mut Harness, top: f32| {
        let strip = app.picture([x, top, width, 4.0]);
        let light = |shade: &crate::theme::Rgba| u32::from(shade.r) + u32::from(shade.g) + u32::from(shade.b);
        strip.iter().map(light).max().unwrap() - strip.iter().map(light).min().unwrap()
    };
    // Rows pass under both edges: look at a few places, so that a gap
    // between two rows is not taken for a fade.
    let strongest = |app: &mut Harness, top: f32| {
        let mut most = 0;
        for _ in 0..6 {
            most = most.max(ink(app, top));
            app.wheel("changes-list", 5.0);
        }
        most
    };
    let top = ink(&mut app, y + 6.0);
    app.wheel("changes-list", 200.0);
    app.snapshot("names-list-middle");
    let (above, below) = (strongest(&mut app, y), strongest(&mut app, y + height - 4.0));
    let middle = strongest(&mut app, y + height / 2.0);
    assert!(above * 2 < middle && below * 2 < middle, "{above} {below} {middle}");
    assert!(top * 2 > middle, "nothing is above the first row: {top} {middle}");
}
