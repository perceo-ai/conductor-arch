//! What a terminal costs as its scrollback grows: one line of output, one
//! echoed key, and one notch of the wheel, with nothing scrolled off and
//! with the scrollback full. It measures, writes `terminal-bench.txt` beside
//! the snapshots, and fails if a full scrollback makes the frames of a new
//! line cost much more than they do with none.
//!
//! The wheel column is reported and not held to anything yet: a notch costs
//! in step with the rows up to about eight thousand of them, and almost
//! nothing past that, where Rune stops keeping the whole scrolled content.

use std::fmt::Write as _;
use std::time::Duration;

use archductor_core::archcar::protocol::ArchcarEvent;

use super::{Shell, dock, open_terminal, widen_dock};
use crate::screens::workspace::terminal;
use crate::testing::Harness;

const SESSION: i64 = 70;
/// Lines on the shell's screen.
const ROWS: usize = 24;
/// How many updates each measurement is the median of.
const SAMPLES: usize = 30;
/// How far a full scrollback may slow the frames of one new line down.
/// Rebuilding every row on each change made it three and a half times.
const MOST_SLOWDOWN: f64 = 2.5;

/// A screen of output whose top line is number `top`. With `typed`, its
/// last line is a prompt holding that instead.
fn screen(top: usize, typed: Option<&str>) -> String {
    let mut text = String::new();
    for line in top..top + ROWS - 1 {
        let _ = writeln!(text, "{}", output(line));
    }
    match typed {
        Some(typed) => {
            let _ = write!(text, "$ {typed}");
        }
        None => text.push_str(&output(top + ROWS - 1)),
    }
    text
}

fn output(line: usize) -> String {
    format!("{line:>7}  Compiling archductor-core v0.18.4 (/home/dev/archductor/crates/core)")
}

fn changed() -> ArchcarEvent {
    ArchcarEvent::SessionScreenUpdated {
        session_id: SESSION,
    }
}

/// Show `text` and time the update: its frames, then its painting.
fn show(shell: &Shell, harness: &mut Harness, text: &str) -> (Duration, Duration) {
    shell.show(text);
    harness.timed_update(|app| terminal::on_daemon_event(app, &changed()))
}

fn median(mut times: Vec<Duration>) -> Duration {
    times.sort();
    times.get(times.len() / 2).copied().unwrap_or_default()
}

/// The median frame time and paint time of `SAMPLES` updates.
fn measure(mut update: impl FnMut() -> (Duration, Duration)) -> (Duration, Duration) {
    let (frames, paints): (Vec<_>, Vec<_>) = (0..SAMPLES).map(|_| update()).unzip();
    (median(frames), median(paints))
}

#[test]
fn a_full_scrollback_does_not_slow_a_new_line_down() {
    let mut report =
        String::from("scrollback | new line: frames, paint | echoed key: frames, paint | wheel notch | new line while scrolled up: frames, paint\n");
    let mut new_lines = Vec::new();
    for scrollback in [0_usize, 5_000, 20_000] {
        let shell = Shell::new();
        let mut harness = shell.open();
        widen_dock(&mut harness);
        harness.change(|app| {
            app.appearance.terminal_scrollback = u32::try_from(scrollback.max(100)).unwrap();
        });
        open_terminal(&mut harness, SESSION);

        // Fill the scrollback the way output does: most of a screen at a
        // time, unpainted.
        let mut top = 0;
        while dock(&harness).terminals.first().unwrap().screen.history_len() < scrollback {
            top += ROWS - 4;
            shell.show(&screen(top, None));
            harness.emit(changed());
        }

        let new_line = measure(|| {
            top += 1;
            show(&shell, &mut harness, &screen(top, None))
        });
        let mut typed = String::new();
        let echo = measure(|| {
            typed.push('x');
            show(&shell, &mut harness, &screen(top, Some(&typed)))
        });
        harness.keep_scroll();
        let wheel = median(harness.timed_wheel("terminal-area", -120.0, SAMPLES));
        // Output goes on arriving while a person reads further up.
        let away = measure(|| {
            top += 1;
            show(&shell, &mut harness, &screen(top, None))
        });

        new_lines.push(new_line.0);
        let _ = writeln!(
            report,
            "{scrollback} | {new_line:?} | {echo:?} | {wheel:?} | {away:?}"
        );
        harness.write_report("terminal-bench", &report);
    }
    if let (Some(empty), Some(full)) = (new_lines.first(), new_lines.last()) {
        assert!(
            full.as_secs_f64() <= empty.as_secs_f64() * MOST_SLOWDOWN,
            "a new line with no scrollback: {empty:?}; with it full: {full:?}\n{report}"
        );
    }
}
