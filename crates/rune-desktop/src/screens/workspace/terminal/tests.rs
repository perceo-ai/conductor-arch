//! The dock, driven through the harness against the fake daemon.

mod bench;
mod parity;

use std::sync::{Arc, Mutex};

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarInputKind, ArchcarProcessSummary, ArchcarRequest, ArchcarResponse,
    ArchcarRunScript, QueuedArchcarInput,
};
use archductor_core::session_kind::SessionKind;
use rune::{Key, Mods};

use super::limits::MAX_TERMINALS;
use super::state::{Dock, Phase, Tab};
use crate::domain::LayoutPresetId;
use crate::screens::workspace::workbench::{self, model::presets};
use crate::state::Route;
use crate::strings::terminal as copy;
use crate::testing::{FakeDaemon, Harness, HarnessBuilder, fixtures};

pub const WORKSPACE: &str = "daemon-logs";
pub const PROMPT: &str = "Write a setup script for this repository.";
/// Repository settings that give a setup script.
pub const SETTINGS: &str = "[scripts]\nsetup = \"make setup\"\n";
pub const RUN_LOG: &str = "\u{1b}[32mready\u{1b}[0m on http://localhost:3000\nGET / 200 in 12ms\n";
pub const SCREEN: &str = "$ cargo test\n   Compiling archductor v0.18.4\ntest result: ok. 42 passed\n$ ";

/// A daemon that answers everything the dock asks, and the screen its
/// shells show.
pub struct Shell {
    pub daemon: FakeDaemon,
    screen: Arc<Mutex<String>>,
}

impl Shell {
    pub fn new() -> Self {
        let daemon = FakeDaemon::with_inventory(fixtures::inventory());
        let screen = Arc::new(Mutex::new(SCREEN.to_owned()));
        let shown = Arc::clone(&screen);
        daemon.respond(move |request| answer(request, &shown.lock().unwrap()));
        Self { daemon, screen }
    }

    /// Say whether the workspace's run script is running.
    pub fn running(self, running: bool) -> Self {
        self.daemon.update_inventory(|inventory| {
            for workspace in &mut inventory.workspaces {
                if workspace.name == WORKSPACE {
                    workspace.run_running = running;
                }
            }
        });
        self
    }

    /// A repository whose settings give neither a setup nor a run script.
    pub fn without_scripts(self) -> Self {
        self.daemon.respond(|request| match request {
            ArchcarRequest::GetSettings {
                repository: Some(repository),
            } => Some(ArchcarResponse::Settings {
                scope: repository.clone(),
                toml: String::new(),
            }),
            ArchcarRequest::GetWorkspaceRunScripts { workspace } => {
                Some(ArchcarResponse::WorkspaceRunScripts {
                    workspace: workspace.clone(),
                    scripts: Vec::new(),
                })
            }
            _ => None,
        });
        self
    }

    pub fn show(&self, screen: &str) {
        *self.screen.lock().unwrap() = screen.to_owned();
    }

    pub fn builder(&self) -> HarnessBuilder {
        Harness::builder()
            .daemon(self.daemon.clone())
            .route(Route::Workspace {
                name: WORKSPACE.into(),
            })
    }

    pub fn open(&self) -> Harness {
        self.builder().start()
    }

    pub fn asked(&self, wanted: impl Fn(&ArchcarRequest) -> bool) -> usize {
        self.daemon
            .requests()
            .iter()
            .filter(|request| wanted(request))
            .count()
    }
}

fn process(kind: &str) -> ArchcarProcessSummary {
    ArchcarProcessSummary {
        id: 1,
        kind: kind.to_owned(),
        pid: 4_242,
        status: "running".to_owned(),
        log_path: "/tmp/run.log".to_owned(),
    }
}

pub fn answer(request: &ArchcarRequest, screen: &str) -> Option<ArchcarResponse> {
    Some(match request {
        ArchcarRequest::GetWorkspaceScriptPrompt { workspace, kind } => {
            ArchcarResponse::WorkspaceScriptPrompt {
                workspace: workspace.clone(),
                kind: kind.clone(),
                prompt: PROMPT.to_owned(),
            }
        }
        ArchcarRequest::GetSettings {
            repository: Some(repository),
        } => ArchcarResponse::Settings {
            scope: repository.clone(),
            toml: SETTINGS.to_owned(),
        },
        ArchcarRequest::GetWorkspaceRunScripts { workspace } => {
            ArchcarResponse::WorkspaceRunScripts {
                workspace: workspace.clone(),
                scripts: vec![ArchcarRunScript {
                    id: "dev".to_owned(),
                    command: "make dev".to_owned(),
                    available_in: vec!["local".to_owned()],
                    default: true,
                    icon: None,
                    runnable_here: true,
                    unavailable_reason: None,
                }],
            }
        }
        ArchcarRequest::GetRunLog { workspace } => ArchcarResponse::RunLog {
            workspace: workspace.clone(),
            log: RUN_LOG.to_owned(),
        },
        ArchcarRequest::SpawnSession { workspace, kind, .. } => {
            ArchcarResponse::SessionSpawnQueued {
                workspace: workspace.clone(),
                kind: *kind,
            }
        }
        ArchcarRequest::SendInput { .. } | ArchcarRequest::ResizeSession { .. } => {
            ArchcarResponse::Ack
        }
        ArchcarRequest::GetSessionScreen { session_id } => ArchcarResponse::SessionScreen {
            session_id: *session_id,
            screen: screen.to_owned(),
        },
        ArchcarRequest::KillSession { session_id } => ArchcarResponse::SessionKilled {
            session_id: *session_id,
            pid: 4_242,
            exit_code: None,
            processes: 1,
            forced: false,
            survivors: Vec::new(),
            already_exited: false,
        },
        ArchcarRequest::StartWorkspaceRun { workspace }
        | ArchcarRequest::StartWorkspaceSetup { workspace } => {
            ArchcarResponse::WorkspaceProcessStarted {
                workspace: workspace.clone(),
                process: process("run"),
            }
        }
        ArchcarRequest::StopWorkspaceRun { workspace } => {
            ArchcarResponse::WorkspaceProcessStopped {
                workspace: workspace.clone(),
                process: process("run"),
            }
        }
        ArchcarRequest::QueueChatInput {
            thread_id,
            input,
            kind,
            session_kind,
            ..
        } => ArchcarResponse::QueuedChatInput {
            input: QueuedArchcarInput {
                id: 1,
                thread_id: *thread_id,
                input: input.clone(),
                visible_input: None,
                kind: kind.clone(),
                session_kind: *session_kind,
                created_at: String::new(),
                updated_at: String::new(),
                editing_until: None,
            },
        },
        _ => return None,
    })
}

/// The daemon announcing a shell it has just started.
pub fn started(session: i64) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: session,
        thread_id: 0,
        workspace: WORKSPACE.to_owned(),
        kind: SessionKind::SHELL,
        pid: 4_242,
        replayed: false,
        ready: false,
        runtime_state: None,
    }
}

/// Give the dock the window's width, as the Watch layout does: a dock full
/// of terminals does not fit the side column.
pub fn widen_dock(harness: &mut Harness) {
    let watch = LayoutPresetId(presets::WATCH.to_owned());
    harness.change(|app| workbench::update(app, workbench::Msg::Select(watch)));
}

/// Open a terminal and let its shell start as `session`.
pub fn open_terminal(harness: &mut Harness, session: i64) {
    harness.click("dock-new-terminal");
    harness.emit(started(session));
}

fn dock(harness: &Harness) -> &Dock {
    harness
        .state()
        .screens
        .workspace
        .terminal
        .dock(WORKSPACE)
        .expect("the dock exists once the workspace is shown")
}

fn inputs(shell: &Shell) -> Vec<String> {
    shell
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::SendInput {
                input,
                kind: ArchcarInputKind::RawTerminal,
                ..
            } => Some(input),
            _ => None,
        })
        .collect()
}

fn sizes(shell: &Shell) -> Vec<(u16, u16)> {
    shell
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::ResizeSession { rows, cols, .. } => Some((rows, cols)),
            _ => None,
        })
        .collect()
}

fn kills(shell: &Shell) -> Vec<i64> {
    shell
        .daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::KillSession { session_id } => Some(session_id),
            _ => None,
        })
        .collect()
}

#[test]
fn opening_a_terminal_asks_for_a_shell_and_draws_its_screen() {
    let shell = Shell::new();
    let mut harness = shell.open();
    harness.click("dock-new-terminal");
    assert_eq!(
        harness.focused().as_deref(),
        Some("terminal-0"),
        "a new terminal is ready for typing"
    );
    assert_eq!(
        shell.asked(|request| matches!(
            request,
            ArchcarRequest::SpawnSession { workspace, kind, harness: None }
                if workspace == WORKSPACE && *kind == SessionKind::SHELL
        )),
        1
    );
    assert!(harness.has_text(copy::TERMINAL_STARTING));
    harness.emit(started(70));
    assert_eq!(
        shell.asked(|request| matches!(request, ArchcarRequest::GetSessionScreen { session_id: 70 })),
        1
    );
    let terminal = dock(&harness).terminals.first().unwrap();
    assert_eq!(terminal.phase, Phase::Running);
    let drawn: Vec<&str> = terminal.screen.rows().collect();
    assert!(drawn.contains(&"test result: ok. 42 passed"), "{drawn:?}");
    assert!(!harness.has_text(copy::TERMINAL_STARTING));
    let screen = harness.tree().find("terminal-0").cloned().unwrap();
    assert_eq!(screen.role, "terminal");
    assert_eq!(screen.name.as_deref(), Some("Terminal 1"));
}

#[test]
fn a_changed_screen_is_read_again() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    shell.show("$ echo done\ndone\n$ ");
    harness.emit(ArchcarEvent::SessionScreenUpdated { session_id: 70 });
    let terminal = dock(&harness).terminals.first().unwrap();
    assert!(terminal.screen.rows().any(|row| row == "done"));
}

#[test]
fn keys_reach_the_shell_as_terminal_bytes() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.focus("terminal-0");
    harness.press(Key::Text("ls".to_owned()), Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    harness.press(Key::Up, Mods::NONE);
    harness.press(Key::Text("c".to_owned()), Mods::CTRL);
    assert_eq!(inputs(&shell), ["ls", "\r", "\u{1b}[A", "\u{3}"]);
}

#[test]
fn keys_typed_before_the_shell_starts_are_held_for_it() {
    let shell = Shell::new();
    let mut harness = shell.open();
    harness.click("dock-new-terminal");
    harness.focus("terminal-0");
    harness.press(Key::Text("ls".to_owned()), Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(inputs(&shell), [] as [&str; 0]);
    harness.emit(started(70));
    assert_eq!(inputs(&shell), ["ls\r"]);
}

#[test]
fn the_shell_is_told_its_size_and_told_again_when_the_dock_resizes() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    let first = sizes(&shell);
    assert_eq!(first.len(), 1, "{first:?}");
    assert_eq!(dock(&harness).size.map(|size| (size.rows, size.cols)), first.first().copied());
    harness.resize(1_000.0, 820.0);
    let after = sizes(&shell);
    assert_eq!(after.len(), 2, "{after:?}");
    assert!(after[1].1 < after[0].1, "a narrower dock has fewer columns: {after:?}");
    harness.settle();
    assert_eq!(sizes(&shell).len(), 2, "the same size is not sent twice");
}

#[test]
fn closing_a_running_terminal_asks_first_then_stops_its_shell() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.click("dock-close-terminal-0");
    assert!(harness.has("dock-confirm-close"));
    assert_eq!(
        harness.focused().as_deref(),
        Some("dock-keep-open"),
        "the safe answer has focus"
    );
    assert_eq!(kills(&shell), [] as [i64; 0]);
    harness.click("dock-keep-open");
    assert!(!harness.has("dock-confirm-close"));
    assert_eq!(harness.focused().as_deref(), Some("dock-tab-terminal-0"));
    assert_eq!(dock(&harness).terminals.len(), 1);
    harness.click("dock-close-terminal-0");
    harness.click("dock-confirm-close-yes");
    assert_eq!(kills(&shell), [70]);
    assert!(dock(&harness).terminals.is_empty());
    assert_eq!(dock(&harness).tab, Tab::Setup);
    assert_eq!(harness.focused().as_deref(), Some("dock-tab-setup"));
    assert!(!harness.has("dock-tab-terminal-0"));
}

#[test]
fn a_terminal_whose_shell_has_ended_closes_without_asking() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.emit(ArchcarEvent::SessionExited {
        session_id: 70,
        exit_code: Some(2),
    });
    assert!(harness.has_text(&copy::exited(Some(2))));
    harness.click("dock-close-terminal-0");
    assert!(dock(&harness).terminals.is_empty());
    assert_eq!(kills(&shell), [] as [i64; 0]);
}

#[test]
fn a_shell_that_arrives_after_its_tab_closed_is_stopped() {
    let shell = Shell::new();
    let mut harness = shell.open();
    harness.click("dock-new-terminal");
    harness.click("dock-close-terminal-0");
    harness.click("dock-confirm-close-yes");
    assert_eq!(kills(&shell), [] as [i64; 0]);
    harness.emit(started(70));
    assert_eq!(kills(&shell), [70]);
}

#[test]
fn processes_that_outlive_a_closed_terminal_are_reported() {
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::KillSession { session_id } => Some(ArchcarResponse::SessionKilled {
            session_id: *session_id,
            pid: 1,
            exit_code: None,
            processes: 2,
            forced: true,
            survivors: vec![99],
            already_exited: false,
        }),
        _ => None,
    });
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.click("dock-close-terminal-0");
    harness.click("dock-confirm-close-yes");
    assert!(harness.has_text(&copy::processes_outlived(1)));
    harness.click("dock-notice-dismiss");
    assert!(!harness.has("dock-notice"));
}

#[test]
fn a_shell_that_cannot_start_says_why() {
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::SpawnSession { .. } => Some(ArchcarResponse::Error {
            message: "no shell found".to_owned(),
        }),
        _ => None,
    });
    let mut harness = shell.open();
    harness.click("dock-new-terminal");
    let phase = &dock(&harness).terminals.first().unwrap().phase;
    assert!(matches!(phase, Phase::Failed(reason) if reason.contains("no shell found")), "{phase:?}");
    assert!(
        harness.texts().iter().any(|text| text.contains("no shell found")),
        "{:?}",
        harness.texts()
    );
}

#[test]
fn shift_escape_moves_focus_from_the_terminal_to_its_tab() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.focus("terminal-0");
    assert_eq!(harness.focused().as_deref(), Some("terminal-0"));
    harness.press(Key::Tab, Mods::NONE);
    assert_eq!(harness.focused().as_deref(), Some("terminal-0"), "Tab is the shell's");
    harness.press(Key::Escape, Mods::SHIFT);
    assert_eq!(harness.focused().as_deref(), Some("dock-tab-terminal-0"));
    assert_eq!(inputs(&shell), ["\t"]);
}

#[test]
fn no_more_than_six_terminals_open() {
    let shell = Shell::new();
    let mut harness = shell.open();
    widen_dock(&mut harness);
    for session in 0..MAX_TERMINALS {
        open_terminal(&mut harness, 70 + i64::try_from(session).unwrap());
    }
    assert_eq!(dock(&harness).terminals.len(), MAX_TERMINALS);
    let button = harness.tree().find("dock-new-terminal").cloned().unwrap();
    assert!(button.has_state("disabled"), "{button:?}");
    assert_eq!(button.name.as_deref(), Some(copy::TERMINAL_LIMIT));
}

#[test]
fn the_dock_collapses_to_its_bar_and_a_tab_opens_it_again() {
    let shell = Shell::new();
    let mut harness = shell.open();
    assert!(harness.has("console-setup"));
    harness.click("dock-toggle");
    assert!(!harness.has("console-setup"));
    assert!(harness.has("dock-tab-run"));
    harness.click("dock-tab-run");
    assert!(harness.has("console-run"));
}

#[test]
fn the_run_log_is_read_on_a_timer_while_the_run_console_shows_a_live_script() {
    let shell = Shell::new().running(true);
    let mut harness = shell.open();
    let reads = || shell.asked(|request| matches!(request, ArchcarRequest::GetRunLog { .. }));
    let before_showing = reads();
    harness.advance(4.0);
    assert_eq!(reads(), before_showing, "nothing polls while Setup is showing");
    harness.click("dock-tab-run");
    let shown = reads();
    assert!(shown > before_showing);
    harness.advance(1.6);
    assert!(reads() > shown, "the log is read again after the interval");
    assert!(harness.has("console-running"));
    assert!(harness.has("console-output"));
}

#[test]
fn the_run_script_starts_and_stops_from_its_console() {
    let shell = Shell::new();
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    assert!(!harness.has("console-stop"));
    harness.click("console-start");
    assert_eq!(
        shell.asked(|request| matches!(request, ArchcarRequest::StartWorkspaceRun { workspace } if workspace == WORKSPACE)),
        1
    );
    assert!(harness.has_text(copy::started(super::ScriptKind::Run)));

    let shell = Shell::new().running(true);
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    assert!(!harness.has("console-start"));
    harness.click("console-stop");
    assert_eq!(
        shell.asked(|request| matches!(request, ArchcarRequest::StopWorkspaceRun { workspace } if workspace == WORKSPACE)),
        1
    );
    assert!(harness.has_text(copy::RUN_STOPPED));
}

#[test]
fn setup_runs_from_its_console_and_never_offers_a_stop() {
    let shell = Shell::new().running(true);
    let mut harness = shell.open();
    assert!(!harness.has("console-stop"));
    harness.click("console-start");
    assert_eq!(
        shell.asked(|request| matches!(request, ArchcarRequest::StartWorkspaceSetup { .. })),
        1
    );
}

#[test]
fn a_prompt_with_no_chat_to_go_to_says_so() {
    let shell = Shell::new().without_scripts();
    let mut harness = shell.open();
    assert!(harness.has_text(PROMPT));
    // The chats have not been listed: there is nowhere to send it.
    harness.change(|app| app.screens.workspace.chats.clear());
    harness.click("console-add-prompt");
    assert!(harness.has_text(copy::OPEN_A_CHAT_FIRST));
    assert_eq!(
        shell.asked(|request| matches!(request, ArchcarRequest::QueueChatInput { .. })),
        0
    );
}

/// A screen of numbered output whose first line is number `top`.
fn output_from(top: usize) -> String {
    (top..top + 24)
        .map(|line| format!("{line:>6}  Compiling archductor-core v0.18.4"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The left part of the terminal area's middle lines: where output is.
fn middle_of_the_terminal(harness: &Harness) -> [f32; 4] {
    let [x, y, _, height] = harness.rect("terminal-area").unwrap();
    [x + 20.0, y + height / 4.0, 160.0, height / 2.0]
}

/// How many of the first terminal's rows draw nothing.
fn quiet_rows(harness: &Harness) -> usize {
    dock(harness)
        .terminals
        .first()
        .unwrap()
        .drawn
        .iter()
        .filter(|row| row.reading_line_text().is_some())
        .count()
}

/// A terminal with about two thousand rows of scrollback.
fn long_terminal(shell: &Shell) -> Harness {
    let mut harness = shell.open();
    widen_dock(&mut harness);
    open_terminal(&mut harness, 70);
    for step in 1..=100 {
        shell.show(&output_from(step * 20));
        harness.emit(ArchcarEvent::SessionScreenUpdated { session_id: 70 });
    }
    harness
}

#[test]
fn rows_far_from_the_screen_draw_nothing_and_still_read() {
    let shell = Shell::new();
    let mut harness = long_terminal(&shell);
    let rows = dock(&harness).terminals.first().unwrap().drawn.len();
    assert!(rows > 2_000, "{rows} rows of scrollback");
    assert!(
        quiet_rows(&harness) > rows / 2,
        "most rows are far from the end, where the dock is"
    );
    let middle = middle_of_the_terminal(&harness);
    assert_eq!(harness.blank(&[middle]), [false]);

    // A screen reader is given each row's reading line where it has one,
    // so a row that draws nothing still reads.
    let terminal = dock(&harness).terminals.first().unwrap();
    let early = terminal.drawn.get(100).unwrap();
    assert_eq!(early.text(), "");
    assert_eq!(
        early.reading_line_text(),
        Some("   120  Compiling archductor-core v0.18.4")
    );
    assert_eq!(
        terminal.drawn.last().unwrap().text(),
        "  2023  Compiling archductor-core v0.18.4"
    );
}

#[test]
fn scrolling_never_shows_a_frame_with_rows_missing() {
    let shell = Shell::new();
    let mut harness = long_terminal(&shell);
    let middle = middle_of_the_terminal(&harness);
    harness.keep_scroll();
    // A wheel notch a frame, then a hard fling: ninety rows a frame.
    for (step, frames) in [(-120.0, 40), (-1_500.0, 12), (1_500.0, 12)] {
        for frame in 0..frames {
            let _ = harness.timed_wheel("terminal-area", step, 1);
            assert_eq!(
                harness.blank_now(&[middle]),
                [false],
                "frame {frame} of scrolling {step} points a frame"
            );
        }
    }
    let terminal = dock(&harness).terminals.first().unwrap();
    assert!(
        terminal.near.end < terminal.drawn.len(),
        "the dock is scrolled well away from the end: {:?}",
        terminal.near
    );
}

#[test]
fn a_terminal_scrolled_away_comes_back_on_screen_with_its_end_drawn() {
    let shell = Shell::new();
    let mut harness = long_terminal(&shell);
    let middle = middle_of_the_terminal(&harness);
    harness.wheel("terminal-area", -20_000.0);
    let id = dock(&harness).terminals.first().unwrap().id;

    // Another tab and back: the terminal's area is new, and opens at its
    // end before it has said where it is scrolled to.
    for tab in [Tab::Setup, Tab::Terminal(id)] {
        harness.runtime().update(|app: &mut crate::state::AppState, _: &mut rune::Tx| {
            super::update(
                app,
                super::Msg::Select {
                    workspace: WORKSPACE.to_owned(),
                    tab,
                },
            );
        });
        harness.runtime().frame(0.0);
    }
    assert_eq!(
        harness.blank_now(&[middle]),
        [false],
        "the first frame back shows the end of the terminal"
    );
}
