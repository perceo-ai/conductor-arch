//! How the shell behaves with 2,000 workspaces. The claim under test: a
//! person with a hundred times the usual inventory still gets frames the
//! eye reads as smooth, in the sidebar and on the pages that list
//! everything.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::state::Route;
use crate::testing::{FakeDaemon, FakeInventory, Harness, fixtures};
use crate::theme::size;

const REPOSITORIES: usize = 20;
const FRAMES: usize = 60;
/// One notch of a mouse wheel, in points.
const NOTCH: f32 = 220.0;

fn inventory(workspaces: usize) -> FakeInventory {
    let repositories: Vec<String> = (0..REPOSITORIES).map(|n| format!("repo-{n:02}")).collect();
    FakeInventory {
        repositories: (1_i64..)
            .zip(&repositories)
            .map(|(id, name)| fixtures::repository(id, name))
            .collect(),
        workspaces: (1_i64..)
            .zip(repositories.iter().cycle())
            .take(workspaces)
            .map(|(id, repository)| fixtures::workspace(id, &format!("work-{id:04}"), repository))
            .collect(),
        archductors: Vec::new(),
    }
}

/// Scroll at a point `FRAMES` times and return how long each took.
fn scroll(harness: &mut Harness, (x, y): (f32, f32)) -> Vec<Duration> {
    (0..FRAMES)
        .map(|_| {
            let started = Instant::now();
            harness.wheel_at(x, y, -NOTCH);
            started.elapsed()
        })
        .collect()
}

fn summary(times: &mut [Duration]) -> (Duration, Duration, Duration) {
    times.sort();
    let at = |share: usize| {
        times
            .get((times.len() * share / 100).min(times.len().saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    };
    (at(50), at(95), at(100))
}

#[test]
fn two_thousand_workspaces_are_listed_and_scrolled() {
    let (width, height) = size::WINDOW_DEFAULT;
    let sidebar = (size::SIDEBAR_DEFAULT / 2.0, height / 2.0);
    let page = (
        size::SIDEBAR_DEFAULT + (width - size::SIDEBAR_DEFAULT) / 2.0,
        height / 2.0,
    );
    let mut report = String::from(
        "workspaces | page | elements | open | sidebar p50 | p95 | max | page p50 | p95 | max\n",
    );
    for workspaces in [20, 2_000] {
        for route in [Route::Dashboard, Route::History] {
            let daemon = FakeDaemon::with_inventory(inventory(workspaces));
            let started = Instant::now();
            let mut harness = Harness::builder()
                .daemon(daemon)
                .route(route.clone())
                .start();
            let open = started.elapsed();
            assert_eq!(harness.state().inventory.workspaces().len(), workspaces);

            let elements = harness.keys().len();
            let (side50, side95, side_max) = summary(&mut scroll(&mut harness, sidebar));
            let (page50, page95, page_max) = summary(&mut scroll(&mut harness, page));
            let _ = writeln!(
                report,
                "{workspaces} | {route:?} | {elements} | {open:?} | {side50:?} | {side95:?} | \
                 {side_max:?} | {page50:?} | {page95:?} | {page_max:?}"
            );
            harness.assert_accessible();
        }
    }
    let path = Harness::new().write_report("inventory-bench", &report);
    assert!(path.exists());
}
