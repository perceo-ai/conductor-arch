//! Parity with the Electron terminal dock: what
//! `docs/rune/parity/04-panels.md` §8 and §9 list and the tests beside this
//! file do not already drive. The checklist that maps each behaviour to its
//! test is `docs/rune/checklist/wp-30b/pr-checks-terminal.md`.

use std::path::PathBuf;

use archductor_core::archcar::protocol::{
    ArchcarChatThread, ArchcarEvent, ArchcarInputKind, ArchcarRequest, ArchcarResponse,
    ArchcarRunScript,
};
use archductor_core::session_kind::SessionKind;
use rune::{ClipboardContent, Key, Mods};

use super::super::console::Msg as ConsoleMsg;
use super::super::keys::Platform;
use super::super::scripts::Pending;
use super::super::seams::NoticeTone;
use super::super::state::{Phase, Prompt, Tab};
use super::super::{Msg, ScriptKind, update};
use super::{
    PROMPT, RUN_LOG, SCREEN, Shell, WORKSPACE, dock, inputs, kills, open_terminal, sizes, started,
    widen_dock,
};
use crate::settings::PrefsStore;
use crate::strings::terminal as copy;
use crate::testing::Harness;
use crate::update::flush_prefs;

/// The shortcut key alone: Command on a Mac, Control elsewhere.
const PRIMARY: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

/// Another workspace of the fixture inventory.
const OTHER: &str = "payments-audit";

/// A preferences file of this test's own.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "archductor-rune-dock-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("prefs.json")
}

fn dock_open(harness: &Harness) -> bool {
    harness.state().prefs.window.terminal_dock_open
}

/// How often the daemon was asked for the run log.
fn log_reads(shell: &Shell) -> usize {
    shell.asked(|request| matches!(request, ArchcarRequest::GetRunLog { .. }))
}

fn screen_reads(shell: &Shell) -> usize {
    shell.asked(|request| matches!(request, ArchcarRequest::GetSessionScreen { .. }))
}

fn shells_asked_for(shell: &Shell) -> usize {
    shell.asked(|request| matches!(request, ArchcarRequest::SpawnSession { .. }))
}

/// How often the daemon was asked to start or stop a script.
fn starts_and_stops(shell: &Shell) -> usize {
    shell.asked(|request| {
        matches!(
            request,
            ArchcarRequest::StartWorkspaceRun { .. }
                | ArchcarRequest::StartWorkspaceSetup { .. }
                | ArchcarRequest::StopWorkspaceRun { .. }
        )
    })
}

/// The dock's notice: what it says and how.
fn notice(harness: &Harness) -> (String, NoticeTone) {
    dock(harness)
        .notice
        .clone()
        .map(|notice| (notice.text, notice.tone))
        .expect("the dock says something")
}

/// The session each open terminal has, in tab order.
fn sessions(harness: &Harness) -> Vec<Option<i64>> {
    dock(harness)
        .terminals
        .iter()
        .map(|terminal| terminal.session)
        .collect()
}

/// The daemon announcing a session it has started.
fn announced(session: i64, workspace: &str, kind: SessionKind, replayed: bool) -> ArchcarEvent {
    ArchcarEvent::SessionStarted {
        session_id: session,
        thread_id: 0,
        workspace: workspace.to_owned(),
        kind,
        pid: 4_242,
        replayed,
        ready: false,
        runtime_state: None,
    }
}

fn script(id: &str, places: &[&str], default: bool, reason: Option<&str>) -> ArchcarRunScript {
    ArchcarRunScript {
        id: id.to_owned(),
        command: format!("make {id}"),
        available_in: places.iter().map(|&place| place.to_owned()).collect(),
        default,
        icon: None,
        runnable_here: reason.is_none(),
        unavailable_reason: reason.map(str::to_owned),
    }
}

/// A daemon that refuses to start or stop either script.
fn refusing_scripts(shell: &Shell, reason: &'static str) {
    shell.daemon.respond(move |request| match request {
        ArchcarRequest::StartWorkspaceRun { .. }
        | ArchcarRequest::StartWorkspaceSetup { .. }
        | ArchcarRequest::StopWorkspaceRun { .. } => Some(ArchcarResponse::Error {
            message: reason.to_owned(),
        }),
        _ => None,
    });
}

#[test]
fn the_toggle_shortcut_folds_the_dock_and_opens_it_again() {
    let shell = Shell::new();
    let mut harness = shell.open();
    assert!(harness.has("console-setup"));
    harness.press(Key::Command('j'), PRIMARY);
    assert!(!dock_open(&harness), "the shortcut folds an open dock");
    assert!(!harness.has("console-setup"));
    assert!(harness.has("dock-bar"), "the bar stays");
    harness.press(Key::Command('j'), PRIMARY);
    assert!(dock_open(&harness));
    assert!(harness.has("console-setup"));
}

#[test]
fn a_new_dock_is_open_on_setup_and_a_folded_one_stays_folded_after_a_restart() {
    let path = scratch("folded");
    let shell = Shell::new();
    let mut harness = shell
        .builder()
        .prefs(PrefsStore::file_without_timer(path.clone()))
        .start();
    assert!(dock_open(&harness), "never set means open");
    assert_eq!(dock(&harness).tab, Tab::Setup);
    assert!(harness.has("console-setup"));
    harness.click("dock-toggle");
    harness.change(flush_prefs);
    drop(harness);

    let harness = shell
        .builder()
        .prefs(PrefsStore::file_without_timer(path))
        .start();
    assert!(!dock_open(&harness));
    assert!(harness.has("dock-bar"));
    assert!(!harness.has("console-setup"));
}

#[test]
fn each_console_is_headed_for_its_script_and_only_run_says_it_is_running() {
    let shell = Shell::new().running(true);
    let mut harness = shell.open();
    assert!(harness.has_text(copy::SETUP_SCRIPT));
    assert!(
        !harness.has("console-running"),
        "setup is not what is running"
    );
    let tab = harness.tree().find("dock-tab-run").cloned().unwrap();
    assert_eq!(tab.description.as_deref(), Some(copy::RUNNING_HELP));
    harness.click("dock-tab-run");
    assert!(harness.has_text(copy::RUN_SCRIPT));
    assert!(harness.has("console-running"));

    let shell = Shell::new();
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    assert!(!harness.has("console-running"));
    let tab = harness.tree().find("dock-tab-run").cloned().unwrap();
    assert_eq!(tab.description, None, "{tab:?}");
}

#[test]
fn the_run_console_lists_the_configured_scripts_and_where_each_can_run() {
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceRunScripts { workspace } => {
            Some(ArchcarResponse::WorkspaceRunScripts {
                workspace: workspace.clone(),
                scripts: vec![
                    script("dev", &[], true, None),
                    script("preview", &["local", "cloud"], false, None),
                    script("deploy", &["cloud"], false, Some("Needs a cloud workspace")),
                ],
            })
        }
        _ => None,
    });
    let mut harness = shell.open();
    assert!(
        !harness.has("console-scripts"),
        "the list is the run console's"
    );
    harness.click("dock-tab-run");
    let list = harness.tree().find("console-scripts").cloned().unwrap();
    assert_eq!(list.name.as_deref(), Some(copy::SCRIPTS));
    for id in ["dev", "preview", "deploy"] {
        let row = list
            .find(&format!("console-script-{id}"))
            .unwrap_or_else(|| panic!("no row for {id}"));
        assert!(!row.can("click"), "a script cannot be picked: {row:?}");
        assert!(harness.has_text(id), "{id}");
    }
    for said in [
        copy::LOCAL,
        copy::STARTS_BY_DEFAULT,
        copy::LOCAL_AND_CLOUD,
        copy::RUNS_HERE,
        copy::CLOUD_ONLY,
        "Needs a cloud workspace",
    ] {
        assert!(harness.has_text(said), "{said}: {:?}", harness.texts());
    }
}

#[test]
fn the_run_console_shows_the_log_with_its_colours_read_and_setup_shows_its_prompt() {
    let shell = Shell::new();
    let mut harness = shell.open();
    assert!(harness.has("console-prompt"));
    assert!(
        !harness.has("console-output"),
        "the run log is not setup's output"
    );
    assert!(harness.has_text(copy::SETUP_HINT));
    harness.click("dock-tab-run");
    assert!(harness.has("console-output"));
    assert!(!harness.has("console-prompt"));
    let log = &dock(&harness).log;
    assert_eq!(log.text, RUN_LOG);
    let first = log.parsed.line(0).expect("the log's first line");
    assert_eq!(first.text(), "ready on http://localhost:3000");
    assert!(!first.is_plain(), "the colour is kept, not printed");
    let second = log.parsed.line(1).expect("the log's second line");
    assert_eq!(second.text(), "GET / 200 in 12ms");
    assert!(second.is_plain());
}

#[test]
fn a_console_with_no_log_shows_the_prompt_or_says_why_there_is_none() {
    // A log of blank lines is no output.
    let shell = Shell::new().without_scripts();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::GetRunLog { workspace } => Some(ArchcarResponse::RunLog {
            workspace: workspace.clone(),
            log: " \n\n".to_owned(),
        }),
        _ => None,
    });
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    assert!(!harness.has("console-output"));
    assert!(harness.has_text(copy::RUN_HINT));
    assert!(harness.has_text(PROMPT));
    assert!(harness.has("console-add-prompt"));

    // While the prompt is on its way.
    harness.change(|app| {
        let dock = app.screens.workspace.terminal.dock_mut(WORKSPACE);
        dock.run.prompt = Prompt::Loading;
    });
    assert!(harness.has_text(copy::LOADING));
    assert!(!harness.has("console-add-prompt"));

    // No prompt to offer.
    let shell = Shell::new().without_scripts();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceScriptPrompt { workspace, kind } => {
            Some(ArchcarResponse::WorkspaceScriptPrompt {
                workspace: workspace.clone(),
                kind: kind.clone(),
                prompt: String::new(),
            })
        }
        _ => None,
    });
    let harness = shell.open();
    assert!(harness.has_text(copy::NO_PROMPT));
    assert!(
        !harness.has("console-add-prompt"),
        "nothing to add to a chat"
    );

    // The prompt could not be read.
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::GetWorkspaceScriptPrompt { .. } => Some(ArchcarResponse::Error {
            message: "prompt template missing".to_owned(),
        }),
        _ => None,
    });
    let harness = shell.open();
    assert!(
        harness.has_text(&copy::prompt_unavailable("prompt template missing")),
        "{:?}",
        harness.texts()
    );
}

#[test]
fn the_log_is_read_when_the_dock_shows_and_after_a_start_or_stop_but_not_on_a_timer_while_idle() {
    let shell = Shell::new();
    let mut harness = shell.open();
    assert!(log_reads(&shell) >= 1, "read when the dock shows");
    harness.click("dock-tab-run");
    let shown = log_reads(&shell);
    harness.advance(4.0);
    assert_eq!(
        log_reads(&shell),
        shown,
        "nothing is running, so nothing polls"
    );
    harness.click("console-start");
    assert!(
        log_reads(&shell) > shown,
        "read again once the start is answered"
    );

    let shell = Shell::new().running(true);
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    let before = log_reads(&shell);
    harness.click("console-stop");
    assert!(
        log_reads(&shell) > before,
        "read again once the stop is answered"
    );
}

#[test]
fn a_start_or_stop_on_its_way_shows_in_place_of_the_button_and_is_not_asked_twice() {
    let shell = Shell::new().running(true);
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    let wait_for = |harness: &mut Harness, pending: Pending| {
        harness.change(move |app| {
            let dock = app.screens.workspace.terminal.dock_mut(WORKSPACE);
            dock.pending = Some(pending);
        });
    };

    wait_for(&mut harness, Pending::Stopping);
    let waiting = harness.tree().find("console-waiting").cloned().unwrap();
    assert_eq!(waiting.name.as_deref(), Some(copy::STOPPING));
    assert!(waiting.has_state("disabled"), "{waiting:?}");
    assert!(!harness.has("console-stop"));
    assert!(!harness.has("console-start"));

    wait_for(&mut harness, Pending::Starting(ScriptKind::Setup));
    assert!(
        !harness.has("console-waiting"),
        "it is setup that is starting"
    );
    assert!(!harness.has("console-stop"));
    harness.click("dock-tab-setup");
    let waiting = harness.tree().find("console-waiting").cloned().unwrap();
    assert_eq!(waiting.name.as_deref(), Some(copy::STARTING));
    assert!(!harness.has("console-start"));

    // A second request is not made while the first is out.
    for kind in [ScriptKind::Setup, ScriptKind::Run] {
        harness.change(move |app| {
            let workspace = WORKSPACE.to_owned();
            update(app, Msg::Console(ConsoleMsg::Start { workspace, kind }));
        });
    }
    harness.change(|app| {
        let workspace = WORKSPACE.to_owned();
        update(app, Msg::Console(ConsoleMsg::Stop { workspace }));
    });
    assert_eq!(starts_and_stops(&shell), 0);
}

#[test]
fn a_start_or_stop_the_daemon_refuses_says_why_and_offers_the_button_again() {
    let shell = Shell::new();
    refusing_scripts(&shell, "no script configured");
    let mut harness = shell.open();
    harness.click("console-start");
    let problem = copy::start_failed(ScriptKind::Setup, "no script configured");
    assert_eq!(notice(&harness), (problem, NoticeTone::Problem));
    assert_eq!(dock(&harness).pending, None);
    assert!(harness.has("console-start"));
    harness.click("dock-tab-run");
    harness.click("console-start");
    let problem = copy::start_failed(ScriptKind::Run, "no script configured");
    assert_eq!(notice(&harness), (problem.clone(), NoticeTone::Problem));
    assert!(harness.has_text(&problem), "{:?}", harness.texts());

    let shell = Shell::new().running(true);
    refusing_scripts(&shell, "no such process");
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    harness.click("console-stop");
    let problem = copy::stop_failed("no such process");
    assert_eq!(notice(&harness), (problem, NoticeTone::Problem));
    assert!(harness.has("console-stop"));
}

/// The one control a console's header holds: its key and its label.
fn console_control(harness: &Harness) -> Vec<(String, String)> {
    ["console-start", "console-stop", "console-waiting", "console-add-prompt"]
        .into_iter()
        .filter_map(|key| {
            let control = harness.tree().find(key).cloned()?;
            Some((key.to_owned(), control.name.unwrap_or_default()))
        })
        .collect()
}

fn one(key: &str, label: &str) -> Vec<(String, String)> {
    vec![(key.to_owned(), label.to_owned())]
}

/// Electron drew both buttons on both tabs. Here each tab has one: "Run"
/// when the repository's settings give the script, and otherwise the prompt
/// an agent can write it from.
#[test]
fn each_console_has_one_button_run_with_a_script_and_add_prompt_without() {
    let shell = Shell::new();
    let mut harness = shell.open();
    assert_eq!(console_control(&harness), one("console-start", copy::RUN));
    let start = harness.tree().find("console-start").cloned().unwrap();
    assert_eq!(start.description.as_deref(), Some(copy::RUN_SETUP));
    harness.snapshot("console-setup-with-script");
    harness.click("dock-tab-run");
    assert_eq!(console_control(&harness), one("console-start", copy::RUN));
    let start = harness.tree().find("console-start").cloned().unwrap();
    assert_eq!(start.description.as_deref(), Some(copy::START_RUN));
    harness.snapshot("console-run-with-script");
    harness.assert_accessible();

    let shell = Shell::new().without_scripts();
    let mut harness = shell.open();
    let add_prompt = one("console-add-prompt", copy::ADD_PROMPT_TO_CHAT);
    assert_eq!(console_control(&harness), add_prompt);
    harness.snapshot("console-setup-without-script");
    harness.click("dock-tab-run");
    assert_eq!(console_control(&harness), add_prompt);
    harness.snapshot("console-run-without-script");
    harness.assert_accessible();
    harness.click("console-add-prompt");
    assert_eq!(starts_and_stops(&shell), 0, "there is nothing to start");
}

/// One tab can have its script while the other does not.
#[test]
fn the_setup_and_run_buttons_are_chosen_apart() {
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::GetSettings {
            repository: Some(repository),
        } => Some(ArchcarResponse::Settings {
            scope: repository.clone(),
            toml: "[scripts]\nsetup = \"  \"\n".to_owned(),
        }),
        _ => None,
    });
    let mut harness = shell.open();
    assert_eq!(
        console_control(&harness),
        one("console-add-prompt", copy::ADD_PROMPT_TO_CHAT),
        "a blank setup script is no script"
    );
    harness.click("dock-tab-run");
    assert_eq!(console_control(&harness), one("console-start", copy::RUN));
}

/// The settings are edited elsewhere, so each time a console comes on show
/// the scripts are asked for again.
#[test]
fn the_button_follows_the_settings_when_they_change() {
    let shell = Shell::new().without_scripts();
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    let add_prompt = one("console-add-prompt", copy::ADD_PROMPT_TO_CHAT);
    assert_eq!(console_control(&harness), add_prompt);

    // Both scripts are written into the settings.
    shell.daemon.respond(|request| super::answer(request, SCREEN));
    harness.click("dock-tab-setup");
    assert_eq!(console_control(&harness), one("console-start", copy::RUN));
    harness.click("dock-tab-run");
    assert_eq!(console_control(&harness), one("console-start", copy::RUN));

    // And taken out again. Coming back to the workspace asks too.
    let shell = shell.without_scripts();
    harness.change(|app| {
        let workspace = WORKSPACE.to_owned();
        update(app, Msg::Show { workspace });
    });
    assert_eq!(console_control(&harness), add_prompt);
    harness.click("dock-tab-setup");
    assert_eq!(console_control(&harness), add_prompt);

    // An answer that cannot be read keeps the button it had.
    shell.daemon.respond(|request| match request {
        ArchcarRequest::GetSettings { .. } => Some(ArchcarResponse::Error {
            message: "settings unreadable".to_owned(),
        }),
        _ => None,
    });
    harness.click("dock-tab-run");
    harness.click("dock-tab-setup");
    assert_eq!(console_control(&harness), add_prompt);
}

/// Electron queued the prompt into the chat the workspace had selected.
#[test]
fn the_prompt_goes_to_the_chat_the_workspace_is_showing() {
    let shell = Shell::new().without_scripts();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::ListChatThreads { workspace } if workspace == WORKSPACE => {
            Some(ArchcarResponse::ChatThreads {
                workspace: workspace.clone(),
                threads: vec![ArchcarChatThread {
                    id: 12,
                    provider: "claude".to_owned(),
                    title: "Chat 12".to_owned(),
                    status: "idle".to_owned(),
                    model: None,
                    effort_mode: None,
                    fast_mode: false,
                    updated_at: "1766400000".to_owned(),
                    archived_at: None,
                }],
            })
        }
        _ => None,
    });
    let mut harness = shell.open();
    harness.click("console-add-prompt");
    assert_eq!(
        shell.asked(|request| matches!(
            request,
            ArchcarRequest::QueueChatInput {
                thread_id: 12,
                input,
                kind: ArchcarInputKind::User,
                session_kind,
                ..
            } if input == PROMPT && *session_kind == SessionKind::CLAUDE
        )),
        1,
        "{:?}",
        dock(&harness).notice
    );
    assert!(harness.has_text(copy::prompt_added(ScriptKind::Setup)));
}

#[test]
fn no_shell_is_asked_for_until_a_terminal_is_opened_and_opening_one_unfolds_the_dock() {
    let shell = Shell::new();
    let mut harness = shell.open();
    harness.click("dock-tab-run");
    harness.click("dock-toggle");
    assert_eq!(shells_asked_for(&shell), 0);
    assert!(dock(&harness).terminals.is_empty());
    assert!(!dock_open(&harness));

    harness.click("dock-new-terminal");
    assert_eq!(shells_asked_for(&shell), 1);
    assert!(dock_open(&harness), "a new terminal is shown");
    let opened = dock(&harness).terminals.first().map(|terminal| terminal.id);
    assert_eq!(opened.map(Tab::Terminal), Some(dock(&harness).tab));
    assert!(harness.has("terminal-0"));
}

#[test]
fn shells_go_to_tabs_in_the_order_they_were_opened_and_other_sessions_are_left_alone() {
    let shell = Shell::new();
    let mut harness = shell.open();
    widen_dock(&mut harness);
    harness.click("dock-new-terminal");
    harness.click("dock-new-terminal");
    // None of these is the answer to a waiting tab: another workspace's
    // shell, a shell the daemon already had, and an agent's session.
    harness.emit(announced(60, OTHER, SessionKind::SHELL, false));
    harness.emit(announced(61, WORKSPACE, SessionKind::SHELL, true));
    harness.emit(announced(62, WORKSPACE, SessionKind::CLAUDE, false));
    assert_eq!(sessions(&harness), [None::<i64>, None]);

    harness.emit(started(70));
    harness.emit(started(71));
    assert_eq!(sessions(&harness), [Some(70), Some(71)]);
    let running = |harness: &Harness| {
        dock(harness)
            .terminals
            .iter()
            .all(|terminal| terminal.phase == Phase::Running)
    };
    assert!(running(&harness));

    // A shell nobody is waiting for is neither adopted nor stopped.
    harness.emit(started(72));
    assert_eq!(sessions(&harness), [Some(70), Some(71)]);
    assert_eq!(kills(&shell), [] as [i64; 0]);
    let read = shell
        .asked(|request| matches!(request, ArchcarRequest::GetSessionScreen { session_id: 72 }));
    assert_eq!(read, 0, "its screen is nobody's to draw");
}

#[test]
fn a_shell_that_cannot_be_stopped_says_so() {
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::KillSession { .. } => Some(ArchcarResponse::Error {
            message: "permission denied".to_owned(),
        }),
        _ => None,
    });
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.click("dock-close-terminal-0");
    harness.click("dock-confirm-close-yes");
    assert!(
        dock(&harness).terminals.is_empty(),
        "the tab goes at once, whatever the daemon says"
    );
    let problem = copy::close_failed(1, "permission denied");
    assert_eq!(notice(&harness), (problem.clone(), NoticeTone::Problem));
    assert!(harness.has_text(&problem), "{:?}", harness.texts());
}

#[test]
fn a_terminal_keeps_its_shell_and_screen_while_another_tab_or_a_folded_dock_hides_it() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.click("dock-tab-setup");
    assert!(!harness.has("terminal-0"));
    // Output that arrives meanwhile is still read.
    shell.show("$ echo done\ndone\n$ ");
    harness.emit(ArchcarEvent::SessionScreenUpdated { session_id: 70 });
    assert_eq!(screen_reads(&shell), 2);
    harness.click("dock-toggle");
    assert!(!harness.has("dock-confirm-close"));
    harness.click("dock-tab-terminal-0");
    assert!(dock_open(&harness));
    assert!(harness.has("terminal-0"));
    let terminal = dock(&harness).terminals.first().unwrap();
    assert_eq!(terminal.session, Some(70));
    assert_eq!(terminal.phase, Phase::Running);
    assert!(terminal.screen.rows().any(|row| row == "done"));
    assert_eq!(kills(&shell), [] as [i64; 0]);
    assert_eq!(shells_asked_for(&shell), 1, "the same shell, not a new one");
}

#[test]
fn nothing_is_sent_to_a_shell_that_has_ended() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.emit(ArchcarEvent::SessionExited {
        session_id: 70,
        exit_code: Some(0),
    });
    assert!(harness.has("terminal-exited"));
    harness.focus("terminal-0");
    harness.press(Key::Text("ls".to_owned()), Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(inputs(&shell), [] as [&str; 0]);
}

#[test]
fn keys_typed_while_a_send_is_out_travel_together_in_the_next_one() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.focus("terminal-0");
    // The fake daemon answers within the frame, so hold a send open by
    // hand: the queue hands out its bytes and waits to be told they went.
    harness.change(|app| {
        let dock = app.screens.workspace.terminal.dock_mut(WORKSPACE);
        let terminal = dock.terminals.first_mut().unwrap();
        terminal.input.push("l");
        assert_eq!(terminal.input.take().as_deref(), Some("l"));
    });
    harness.press(Key::Text("s".to_owned()), Mods::NONE);
    harness.press(Key::Text(" -la".to_owned()), Mods::NONE);
    harness.press(Key::Enter, Mods::NONE);
    assert_eq!(inputs(&shell), [] as [&str; 0], "one send at a time");
    let id = dock(&harness).terminals.first().unwrap().id;
    harness.change(move |app| {
        let workspace = WORKSPACE.to_owned();
        update(app, Msg::Sent { workspace, id });
    });
    assert_eq!(inputs(&shell), ["s -la\r"]);
}

#[test]
fn a_send_the_daemon_refuses_does_not_hold_up_the_next_key() {
    let shell = Shell::new();
    shell.daemon.respond(|request| match request {
        ArchcarRequest::SendInput { .. } => Some(ArchcarResponse::Error {
            message: "session is gone".to_owned(),
        }),
        _ => None,
    });
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.focus("terminal-0");
    harness.press(Key::Text("a".to_owned()), Mods::NONE);
    harness.press(Key::Text("b".to_owned()), Mods::NONE);
    assert_eq!(inputs(&shell), ["a", "b"]);
    assert_eq!(dock(&harness).notice, None, "a lost key is not announced");
}

#[test]
fn screen_changes_during_a_read_cost_one_more_read_however_many_there_are() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    assert_eq!(screen_reads(&shell), 1);
    // Hold a read open by hand: the fake daemon answers within the frame.
    harness.change(|app| {
        let dock = app.screens.workspace.terminal.dock_mut(WORKSPACE);
        dock.terminals.first_mut().unwrap().sync.in_flight = true;
    });
    shell.show("$ echo done\ndone\n$ ");
    for _ in 0..3 {
        harness.emit(ArchcarEvent::SessionScreenUpdated { session_id: 70 });
    }
    assert_eq!(screen_reads(&shell), 1, "the read in flight is not doubled");
    harness.change(|app| {
        let result = Ok(SCREEN.to_owned());
        update(
            app,
            Msg::ScreenRead {
                session: 70,
                result,
            },
        );
    });
    assert_eq!(screen_reads(&shell), 2, "three changes, one more read");
    let terminal = dock(&harness).terminals.first().unwrap();
    assert!(terminal.screen.rows().any(|row| row == "done"));
    assert!(!terminal.sync.in_flight && !terminal.sync.stale);
}

#[test]
fn every_key_of_the_contract_reaches_the_shell_as_its_bytes() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.focus("terminal-0");
    let keys = [
        (Key::Enter, Mods::NONE, "\r"),
        (Key::Backspace, Mods::NONE, "\u{7f}"),
        (Key::Tab, Mods::NONE, "\t"),
        (Key::Tab, Mods::SHIFT, "\u{1b}[Z"),
        (Key::Escape, Mods::NONE, "\u{1b}"),
        (Key::Up, Mods::NONE, "\u{1b}[A"),
        (Key::Down, Mods::NONE, "\u{1b}[B"),
        (Key::Right, Mods::NONE, "\u{1b}[C"),
        (Key::Left, Mods::NONE, "\u{1b}[D"),
        (Key::Home, Mods::NONE, "\u{1b}[H"),
        (Key::End, Mods::NONE, "\u{1b}[F"),
        (Key::Delete, Mods::NONE, "\u{1b}[3~"),
        (Key::PageUp, Mods::NONE, "\u{1b}[5~"),
        (Key::PageDown, Mods::NONE, "\u{1b}[6~"),
        (Key::Text("a".to_owned()), Mods::CTRL, "\u{1}"),
        (Key::Text("z".to_owned()), Mods::CTRL, "\u{1a}"),
    ];
    let mut wanted = Vec::new();
    for (key, mods, bytes) in keys {
        harness.press(key, mods);
        wanted.push(bytes);
    }
    assert_eq!(
        inputs(&shell),
        wanted,
        "one raw send for each key, in order"
    );
    assert_eq!(
        harness.focused().as_deref(),
        Some("terminal-0"),
        "none of them moved focus"
    );
}

#[test]
fn a_paste_is_one_send_with_return_ending_each_line() {
    let shell = Shell::new();
    let mut harness = shell.open();
    open_terminal(&mut harness, 70);
    harness.focus("terminal-0");
    let chord = match Platform::current() {
        Platform::Mac => PRIMARY,
        Platform::Other => Mods {
            ctrl: true,
            shift: true,
            ..Mods::NONE
        },
    };
    harness.press(Key::Command('v'), chord);
    let reads = harness.runtime().take_clipboard_read_requests();
    assert_eq!(reads.len(), 1, "the paste chord asks for the clipboard");
    let content = ClipboardContent::new("git status\r\ngit diff\n");
    assert!(
        harness
            .runtime()
            .complete_clipboard_read(reads[0].id, content)
    );
    harness.settle();
    assert_eq!(inputs(&shell), ["git status\rgit diff\r"]);
}

#[test]
fn a_terminal_keeps_as_many_lines_as_the_setting_said_when_it_opened() {
    let lines: Vec<String> = (0..12).map(|line| format!("line {line}")).collect();
    let window = |top: usize| lines[top..top + 4].join("\n");
    let shell = Shell::new();
    shell.show(&window(0));
    let mut harness = shell.open();
    harness.change(|app| app.appearance.terminal_scrollback = 2);
    open_terminal(&mut harness, 70);
    // A change to the setting is for terminals opened after it.
    harness.change(|app| app.appearance.terminal_scrollback = 5_000);
    for top in 1..=6 {
        shell.show(&window(top));
        harness.emit(ArchcarEvent::SessionScreenUpdated { session_id: 70 });
    }
    let screen = &dock(&harness).terminals.first().unwrap().screen;
    assert_eq!(screen.history_len(), 2, "six lines scrolled off, two kept");
    let rows: Vec<&str> = screen.rows().collect();
    assert_eq!(
        rows,
        ["line 4", "line 5", "line 6", "line 7", "line 8", "line 9"]
    );
}

#[test]
fn a_larger_terminal_font_tells_the_shell_it_has_fewer_columns() {
    let columns = |size: Option<u16>| {
        let shell = Shell::new();
        let mut harness = shell.open();
        if let Some(size) = size {
            harness.change(move |app| app.appearance.fonts.terminal.size = size);
        }
        open_terminal(&mut harness, 70);
        let told = sizes(&shell);
        told.first().copied().expect("the shell is told its size").1
    };
    let (large, usual) = (columns(Some(26)), columns(None));
    assert!(large < usual, "{large} columns at 26pt, {usual} as shipped");
}
