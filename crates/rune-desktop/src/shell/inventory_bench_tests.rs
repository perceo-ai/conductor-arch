//! How the shell behaves as the inventory grows: 20 to 200 workspaces, in
//! the sidebar and on the pages that list everything. It measures, writes
//! `inventory-bench.txt` beside the snapshots, and fails if a scroll step
//! grows faster than the inventory does.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use crate::state::Route;
use crate::testing::{FakeDaemon, FakeInventory, Harness, fixtures};
use crate::theme::size;

const REPOSITORIES: usize = 20;
const FRAMES: usize = 20;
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

/// Where the 200-workspace measurement sits among the sizes: ten times
/// the first.
const TENFOLD: usize = 2;

/// How long one measurement may take before the bench stops waiting for
/// it. A size that blows this is the finding; later sizes are skipped.
const BUDGET: Duration = Duration::from_secs(45);

/// Scroll at a point up to `FRAMES` times, within the budget, and return
/// how long each took.
fn scroll(harness: &mut Harness, (x, y): (f32, f32)) -> Vec<Duration> {
    let began = Instant::now();
    let mut times = Vec::new();
    while times.len() < FRAMES && began.elapsed() < BUDGET {
        let started = Instant::now();
        harness.wheel_at(x, y, -NOTCH);
        times.push(started.elapsed());
    }
    times
}

fn summary(times: &mut [Duration]) -> (usize, Duration, Duration, Duration) {
    times.sort();
    let at = |share: usize| {
        times
            .get((times.len() * share / 100).min(times.len().saturating_sub(1)))
            .copied()
            .unwrap_or_default()
    };
    (times.len(), at(50), at(95), at(100))
}

#[test]
fn a_scroll_step_grows_no_faster_than_the_inventory() {
    let (width, height) = size::WINDOW_DEFAULT;
    let sidebar = (size::SIDEBAR_DEFAULT / 2.0, height / 2.0);
    let page = (
        size::SIDEBAR_DEFAULT + (width - size::SIDEBAR_DEFAULT) / 2.0,
        height / 2.0,
    );
    let mut report = String::from(
        "workspaces | page | elements | open | sidebar frames, p50, p95, max | page frames, p50, p95, max\n",
    );
    let mut medians = Vec::new();
    'sizes: for workspaces in [20, 100, 200] {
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
            let side = summary(&mut scroll(&mut harness, sidebar));
            if route == Route::Dashboard {
                medians.push(side.1);
            }
            let main = summary(&mut scroll(&mut harness, page));
            let _ = writeln!(
                report,
                "{workspaces} | {route:?} | {elements} | {open:?} | {side:?} | {main:?}"
            );
            // After every row, so a run that is cut short still reports.
            harness.write_report("inventory-bench", &report);
            if open > BUDGET || side.0 < FRAMES || main.0 < FRAMES {
                let _ = writeln!(
                    report,
                    "stopped: {workspaces} workspaces went over {BUDGET:?}"
                );
                harness.write_report("inventory-bench", &report);
                break 'sizes;
            }
        }
    }
    let path = Harness::new().write_report("inventory-bench", &report);
    assert!(path.exists());
    // The lists are not virtual yet, so a step costs more with every
    // workspace (see the WP-30 checklist). This holds the line at "no worse
    // than in step with the inventory": ten times the workspaces may not
    // cost more than ten times the step.
    if let (Some(small), Some(large)) = (medians.first(), medians.get(TENFOLD)) {
        assert!(
            *large <= *small * 10,
            "20 workspaces: {small:?} a step; 200: {large:?}\n{report}"
        );
    } else {
        panic!("the bench stopped before 200 workspaces:\n{report}");
    }
}
