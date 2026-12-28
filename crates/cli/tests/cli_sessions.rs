#[cfg(unix)]
use archductor_core::archcar::handoff;
use archductor_core::archcar::harness::managed_harness_for_kind;
use archductor_core::archcar::harness_contract::{HarnessCapability, HarnessFeature, SupportMode};
use archductor_core::archcar::remote;
use archductor_core::provider_events::{
    ProviderEventDraft, ProviderEventKind, ProviderEventPhase, ProviderEventStore,
};
use archductor_core::workspace::{SessionKind, WorkspaceStore};
use assert_cmd::Command as AssertCommand;
use predicates::prelude::PredicateBooleanExt;
use predicates::str::contains;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn cli_starts_and_logs_real_shell_session() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_shell = temp.path().join("fake-shell");
    // Stays running after it logs, so `attach` below meets a live session. A
    // shell that exited at once left the row's status to a race: the
    // short-lived `session start` CLI records the exit from a monitor thread
    // only if it is still alive when the shell dies, so a slow CLI exit turned
    // the attach into "no running session found". The sleep is bounded so a
    // failed assertion cannot leak it for long; the test stops it at the end.
    fs::write(
        &fake_shell,
        "#!/bin/sh\nprintf 'cli-session:%s:%s\\n' \"$ARCHDUCTOR_WORKSPACE_NAME\" \"$ARCHDUCTOR_PORT\"\nexec sleep 60\n",
    )
    .unwrap();
    Command::new("chmod")
        .arg("+x")
        .arg(&fake_shell)
        .status()
        .unwrap();

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    let started = app(temp.path())
        .env("SHELL", &fake_shell)
        .args(["session", "start", "berlin", "--kind", "shell"])
        .assert()
        .success()
        .stdout(contains("Started session for berlin"));
    let pid = started_session_pid(&String::from_utf8_lossy(&started.get_output().stdout));

    wait_for_session_log(temp.path());
    // The attach must judge a session that is really running; the PTY check
    // is what this test is about, not a stale row for a process already gone.
    assert!(
        archductor_core::platform::process_alive(pid),
        "session pid {pid} exited before attach; the attach would race the start CLI's exit"
    );
    app(temp.path())
        .args(["session", "attach", "berlin", "--print-pty-path"])
        .assert()
        .failure()
        .stderr(contains(format!(
            "process {pid} is not attached to a PTY slave"
        )));
    app(temp.path())
        .args(["logs", "berlin", "--session"])
        .assert()
        .success()
        .stdout(contains("cli-session:berlin:"));
    app(temp.path())
        .args(["session", "stop", "berlin"])
        .assert()
        .success()
        .stdout(contains(format!("Stopped session for berlin (pid {pid})")));
    assert!(!archductor_core::platform::process_alive(pid));
}

#[test]
fn cli_session_attach_names_the_dead_pid_when_the_shell_exits_after_start_returns() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_shell = temp.path().join("fake-shell");
    let release = temp.path().join("release-start-outlive");
    // Blocks until the test writes `release`, so the shell is guaranteed to
    // outlive the short-lived `session start` CLI, then exits on its own with
    // no monitor thread left to record the exit: the row still says running
    // until `attach` reads it. The wait is bounded (600 x 0.05s, ~30s) so a
    // test that panics before releasing never leaks the shell indefinitely.
    // The script finds `release` next to itself via `$0` rather than having
    // the path pasted into its text, so a temp dir containing `$`, quotes or
    // spaces is never re-parsed as shell syntax.
    fs::write(
        &fake_shell,
        "#!/bin/sh\nprintf 'cli-session:%s:%s\\n' \"$ARCHDUCTOR_WORKSPACE_NAME\" \"$ARCHDUCTOR_PORT\"\nrelease=\"$(dirname \"$0\")/release-start-outlive\"\nfor i in $(seq 1 600); do [ -f \"$release\" ] && break; sleep 0.05; done\n",
    )
    .unwrap();
    Command::new("chmod")
        .arg("+x")
        .arg(&fake_shell)
        .status()
        .unwrap();

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    let started = app(temp.path())
        .env("SHELL", &fake_shell)
        .args(["session", "start", "berlin", "--kind", "shell"])
        .assert()
        .success()
        .stdout(contains("Started session for berlin"));
    let pid = started_session_pid(&String::from_utf8_lossy(&started.get_output().stdout));

    wait_for_session_log(temp.path());
    assert!(
        archductor_core::platform::process_alive(pid),
        "session pid {pid} exited before the start CLI returned; this would not exercise the race"
    );
    // The race has been exercised; release the fake shell so it exits. Its
    // own loop is bounded to ~30s, so a panic above does not leak it.
    fs::write(&release, "").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while archductor_core::platform::process_alive(pid) {
        assert!(
            Instant::now() < deadline,
            "session pid {pid} was still alive after 10s"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    app(temp.path())
        .args(["session", "attach", "berlin", "--print-pty-path"])
        .assert()
        .failure()
        .stderr(
            // The only session in a fresh store is #1; naming it is the
            // point, so pin the whole message, not just the pid suffix.
            contains(format!(
                "session #1 for workspace berlin is no longer running (pid {pid} has exited)"
            ))
            .and(contains("is not attached to a PTY slave").not())
            .and(contains("no running session found for workspace berlin").not()),
        );
}

/// The pid from `session start`'s "Started session for <ws> as pid <pid> (...)".
fn started_session_pid(stdout: &str) -> u32 {
    stdout
        .split_once(" as pid ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .and_then(|pid| pid.parse().ok())
        .unwrap_or_else(|| panic!("no pid in session start output: {stdout:?}"))
}

#[cfg(unix)]
#[test]
fn cli_archcar_shell_accepts_raw_terminal_pwd_and_stops() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let _archcar = ArchcarDaemon::start(temp.path(), &[("SHELL", Path::new("/bin/sh"))]);

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    app(temp.path())
        .env("SHELL", "/bin/sh")
        .args(["archcar", "spawn", "berlin", "--kind", "shell"])
        .assert()
        .success()
        .stdout(contains("Shell session for berlin"));
    let session_id = wait_for_running_session(temp.path(), "berlin");

    app(temp.path())
        .args([
            "archcar",
            "send",
            &session_id.to_string(),
            "--kind",
            "raw-terminal",
            "pwd\n",
        ])
        .assert()
        .success()
        .stdout(contains("ok"));

    let workspace_path = workspace_parent.join("berlin").canonicalize().unwrap();
    wait_for_archcar_screen_contains(temp.path(), session_id, workspace_path.to_str().unwrap());

    app(temp.path())
        .args(["archcar", "kill", &session_id.to_string()])
        .assert()
        .success()
        .stdout(contains("stopped session"));
    wait_for_session_exit(temp.path(), session_id);
}

/// Archductors end to end through the CLI against a real daemon: create one
/// watching a workspace, list and show it, add and remove targets, pause,
/// rename, read its (empty) chat, and delete it. The hidden home it lives in
/// never appears as a workspace, and deleting leaves the watched workspace's
/// chats alone.
#[test]
fn cli_archductor_lifecycle_against_the_daemon() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let _archcar = ArchcarDaemon::start(temp.path(), &[]);
    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    let db = temp.path().join("xdg/data/archductor/archductor.db");
    let watched_chat = WorkspaceStore::open(&db)
        .unwrap()
        .create_chat_thread("berlin", "claude", "Fix login", None)
        .unwrap()
        .id;

    app(temp.path())
        .args(["archductor", "list"])
        .assert()
        .success()
        .stdout(contains("No Archductors yet"));
    app(temp.path())
        .args([
            "archductor",
            "create",
            "Release Captain",
            "--workspace",
            "berlin",
        ])
        .assert()
        .success()
        .stdout(contains("Release Captain").and(contains("watching: berlin")));
    app(temp.path())
        .args(["archductor", "create", "Bad", "--workspace", "nowhere"])
        .assert()
        .failure()
        .stderr(contains("no workspace named `nowhere`"));

    app(temp.path())
        .args([
            "archductors",
            "watch",
            "release captain",
            "--chat",
            &watched_chat.to_string(),
        ])
        .assert()
        .success()
        .stdout(contains("\"Fix login\""));
    let shown = app(temp.path())
        .args(["archductor", "show", "Release Captain", "--json"])
        .output()
        .unwrap();
    assert!(shown.status.success(), "{shown:?}");
    let shown: serde_json::Value = serde_json::from_slice(&shown.stdout).unwrap();
    assert_eq!(shown["targets"].as_array().unwrap().len(), 2);
    assert_eq!(shown["workspace"], "@archductors");
    let folder = PathBuf::from(shown["directory"].as_str().unwrap());
    let agents = fs::read_to_string(folder.join("AGENTS.md")).unwrap();
    assert!(agents.contains("workspace berlin (all chats)"), "{agents}");
    assert!(agents.contains("chat \"Fix login\""), "{agents}");

    app(temp.path())
        .args([
            "archductor",
            "unwatch",
            "Release Captain",
            "--workspace",
            "berlin",
        ])
        .assert()
        .success()
        .stdout(contains("watching: \"Fix login\"").and(contains("berlin,").not()));
    app(temp.path())
        .args(["archductor", "pause", "Release Captain"])
        .assert()
        .success()
        .stdout(contains("updates=paused"));
    app(temp.path())
        .args(["archductor", "resume", "Release Captain"])
        .assert()
        .success()
        .stdout(contains("updates=on"));
    app(temp.path())
        .args(["archductor", "rename", "Release Captain", "Captain"])
        .assert()
        .success()
        .stdout(contains("Captain"));
    app(temp.path())
        .args(["archductor", "chat", "Captain"])
        .assert()
        .success();

    // The home is not a workspace anywhere a person looks.
    app(temp.path())
        .args(["workspace", "list"])
        .assert()
        .success()
        .stdout(contains("berlin").and(contains("@archductors").not()));
    app(temp.path())
        .args(["status"])
        .assert()
        .success()
        .stdout(contains("@archductors").not());

    app(temp.path())
        .args(["archductor", "delete", "Captain"])
        .assert()
        .success()
        .stdout(contains("unchanged"));
    app(temp.path())
        .args(["archductor", "list"])
        .assert()
        .success()
        .stdout(contains("No Archductors yet"));
    let berlin_chat = WorkspaceStore::open(&db)
        .unwrap()
        .get_chat_thread_record(watched_chat)
        .unwrap();
    assert_eq!(berlin_chat.status, "active");
}

/// A commit the daemon refuses must fail the command. It used to print the
/// error and exit 0, so a script — the remote-transfer test among them — went
/// on as if the commit had landed.
#[test]
fn cli_archcar_commit_fails_when_the_daemon_refuses_it() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    // The daemon commits with whatever identity and signing setup git finds:
    // CI runners have no identity, and a host that signs by default cannot sign
    // here. Worktrees share the repository's config.
    for (key, value) in [
        ("user.name", "Archductor"),
        ("user.email", "archductor@example.test"),
        ("commit.gpgsign", "false"),
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(&repo_path)
            .args(["config", key, value])
            .status()
            .unwrap()
            .success());
    }
    let workspace_parent = temp.path().join("workspaces/demo");
    let _archcar = ArchcarDaemon::start(temp.path(), &[]);

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    // Nothing staged, so the daemon refuses.
    app(temp.path())
        .args(["archcar", "commit", "berlin", "nothing to commit"])
        .assert()
        .failure()
        .stderr(contains("stage at least one file before committing"));

    fs::write(workspace_parent.join("berlin/parser.rs"), "fn parse() {}\n").unwrap();
    app(temp.path())
        .args(["archcar", "commit", "berlin", "add parser", "--stage-all"])
        .assert()
        .success();
    let subject = Command::new("git")
        .arg("-C")
        .arg(workspace_parent.join("berlin"))
        .args(["log", "-1", "--format=%s"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&subject.stdout).trim(),
        "add parser"
    );
}

#[test]
fn cli_exports_and_imports_repository_settings() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let conductor_dir = repo_path.join(".archductor");
    fs::create_dir(&conductor_dir).unwrap();
    fs::write(
        conductor_dir.join("settings.toml"),
        r#"
[scripts]
run = "cargo run"

[customization.view]
keybindings = "vim"
colors = {}
notification_rules = []
command_palette_presets = []

[prompts]
general = "Before import"
"#,
    )
    .unwrap();
    let export_path = temp.path().join("settings-export.toml");

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "repo",
            "settings",
            "demo",
            "export",
            "--output",
            export_path.to_str().unwrap(),
        ])
        .assert()
        .success()
        .stdout(contains("Exported shared settings"));

    let exported = fs::read_to_string(&export_path).unwrap();
    assert!(exported.contains("keybindings = \"vim\""));
    fs::write(
        &export_path,
        exported.replace("Before import", "After import"),
    )
    .unwrap();

    app(temp.path())
        .args([
            "repo",
            "settings",
            "demo",
            "import",
            export_path.to_str().unwrap(),
            "--local",
        ])
        .assert()
        .success()
        .stdout(contains("Imported local settings"));

    let local_settings = fs::read_to_string(conductor_dir.join("settings.local.toml")).unwrap();
    assert!(local_settings.contains("keybindings = \"vim\""));
    assert!(local_settings.contains("[customization.view.colors]"));
    assert!(local_settings.contains("notification_rules = []"));
    assert!(local_settings.contains("command_palette_presets = []"));
    assert!(
        fs::read_to_string(workspace_parent.join("berlin/.context/PROMPTS.md"))
            .unwrap()
            .contains("After import")
    );
}

#[test]
fn cli_app_shared_import_export_preserves_explicit_empty_collections() {
    let temp = tempfile::tempdir().unwrap();
    let input = temp.path().join("shared-input.toml");
    let output = temp.path().join("shared-output.toml");
    fs::write(
        &input,
        r#"
file_include_globs = ""
env_file_refs = ""

[environment_variables]

[customization.view]
colors = {}
notification_rules = []
command_palette_presets = []
"#,
    )
    .unwrap();

    app(temp.path())
        .args(["settings", "import", input.to_str().unwrap()])
        .assert()
        .success();
    app(temp.path())
        .args(["settings", "export", "--output", output.to_str().unwrap()])
        .assert()
        .success();

    let exported = fs::read_to_string(output).unwrap();
    assert!(exported.contains("file_include_globs = \"\""));
    assert!(exported.contains("env_file_refs = \"\""));
    assert!(exported.contains("[environment_variables]"));
    assert!(exported.contains("[customization.view.colors]"));
    assert!(exported.contains("notification_rules = []"));
    assert!(exported.contains("command_palette_presets = []"));
}

#[test]
fn cli_archcar_round_trips_complete_appearance_source() {
    let temp = tempfile::tempdir().unwrap();
    let _archcar = ArchcarDaemon::start(temp.path(), &[]);
    let appearance = r##"# Preserve this comment.
[customization.view]
theme = "dark"
ui_font = "Georgia, serif"
ui_font_size = 14
code_font = "JetBrains Mono, monospace"
code_font_size = 15
terminal_font = "Iosevka, monospace"
terminal_font_size = 16
terminal_scrollback = 9000
future_visual_setting = "keep-me"

[customization.view.colors]
background = "#102030"
accent = "#5b9dff"
text = "#f0f0f0"
"##;

    app(temp.path())
        .args(["archcar", "save-settings", "--content", appearance])
        .assert()
        .success()
        .stdout(contains("settings_saved global global"));
    app(temp.path())
        .args(["archcar", "settings-source"])
        .assert()
        .success()
        .stdout(contains("# Preserve this comment."))
        .stdout(contains("future_visual_setting = \"keep-me\""))
        .stdout(contains("terminal_font_size = 16"));
    app(temp.path())
        .args(["archcar", "settings"])
        .assert()
        .success()
        .stdout(contains("ui_font = \"Georgia, serif\""))
        .stdout(contains("terminal_font_size = 16"))
        .stdout(contains("background = \"#102030\""));

    app(temp.path())
        .args([
            "archcar",
            "save-settings",
            "--content",
            "# Reset appearance overrides.\n",
        ])
        .assert()
        .success();
    app(temp.path())
        .args(["archcar", "settings"])
        .assert()
        .success()
        .stdout(contains("ui_font_size = 13"))
        .stdout(contains("terminal_font_size = 13"));
}

#[test]
fn cli_session_open_print_command_uses_explicit_provider_models() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    app(temp.path())
        .args([
            "session",
            "open",
            "berlin",
            "--kind",
            "codex",
            "--model",
            "gpt-5.6-sol",
            "--print-command",
        ])
        .assert()
        .success()
        .stdout(contains(
            "codex --no-alt-screen --dangerously-bypass-approvals-and-sandbox",
        ))
        .stdout(contains("--model gpt-5.6-sol"));

    app(temp.path())
        .args([
            "session",
            "open",
            "berlin",
            "--kind",
            "claude",
            "--model",
            "claude-sonnet-5",
            "--print-command",
        ])
        .assert()
        .success()
        .stdout(contains(
            "claude --permission-mode bypassPermissions --dangerously-skip-permissions",
        ))
        .stdout(contains("--model claude-sonnet-5"));
}

#[test]
fn cli_session_open_applies_app_shared_launch_settings() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let shared_settings = temp.path().join("xdg/config/archductor/settings.toml");
    fs::create_dir_all(shared_settings.parent().unwrap()).unwrap();
    fs::write(
        shared_settings,
        r#"
codex_executable_path = "/shared/bin/codex"

[environment_variables]
SHARED_SESSION_VALUE = "from-app-shared"
"#,
    )
    .unwrap();

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    app(temp.path())
        .args([
            "session",
            "open",
            "berlin",
            "--kind",
            "codex",
            "--print-command",
        ])
        .assert()
        .success()
        .stdout(contains("SHARED_SESSION_VALUE=from-app-shared"))
        .stdout(contains("exec /shared/bin/codex"));
}

#[test]
fn cli_session_send_hides_general_prompt_while_provider_receives_first_turn_prefix() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_codex = fake_codex_path(temp.path());
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let fake_home = temp.path().join("home");
    write_fake_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
        ],
    );

    app_with_home(temp.path(), &fake_home)
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app_with_home(temp.path(), &fake_home)
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "codex_executable_path = {:?}\n\n[prompts]\ngeneral = \"Keep changes focused.\"\n",
            fake_codex.to_string_lossy()
        ),
    )
    .unwrap();

    app_with_home(temp.path(), &fake_home)
        .env("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs)
        .env("ARCHDUCTOR_AGENT", "1")
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Fix auth",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);

    let store = WorkspaceStore::open(app_database_path(temp.path())).unwrap();
    let thread = store
        .list_chat_threads("berlin")
        .unwrap()
        .into_iter()
        .find(|thread| thread.provider == "codex")
        .unwrap();
    let first_session = store.list_sessions("berlin").unwrap()[0].id;
    app_with_home(temp.path(), &fake_home)
        .env("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs)
        .args(["archcar", "kill", &first_session.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), first_session);

    app_with_home(temp.path(), &fake_home)
        .env("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs)
        .env("ARCHDUCTOR_AGENT", "1")
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--thread-id",
            &thread.id.to_string(),
            "--timeout-ms",
            "5000",
            "Run tests",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 2);

    let captured = fs::read_to_string(&provider_inputs).unwrap();
    let captured = captured
        .lines()
        .map(|line| serde_json::from_str::<String>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        captured,
        vec![
            "[Archductor] Sent by agent: unknown\n\nKeep changes focused.\n\nFix auth",
            "[Archductor] Sent by agent: unknown\n\nRun tests"
        ]
    );

    let visible_messages =
        wait_for_visible_user_messages(temp.path(), thread.id, &["Fix auth", "Run tests"]);
    assert!(visible_messages
        .iter()
        .all(|message| !message.content.contains("Keep changes focused.")));
    let second_session = store
        .list_sessions("berlin")
        .unwrap()
        .into_iter()
        .find(|session| session.id != first_session)
        .unwrap()
        .id;
    app_with_home(temp.path(), &fake_home)
        .env("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs)
        .args(["archcar", "kill", &second_session.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), second_session);
}

/// Failure this guards: `session send` to an agent mid-turn used to wait for the
/// session to become ready and fail with "timed out waiting for session", so an
/// operator could not steer exactly when it mattered. Now the message is queued
/// and lands at the next turn boundary, and `status`/`chat` report the busy
/// agent as working.
#[cfg(unix)]
#[test]
fn cli_session_send_to_a_busy_agent_queues_until_the_turn_ends() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_codex = temp.path().join("fake-busy-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-first-turn");
    let fake_home = temp.path().join("home");
    write_fake_busy_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
        ],
    );
    let app = || {
        let mut command = app_with_home(temp.path(), &fake_home);
        command
            .env("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs)
            .env("ARCHDUCTOR_RELEASE_PATH", &release);
        command
    };

    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "codex_executable_path = {:?}\n",
            fake_codex.to_string_lossy()
        ),
    )
    .unwrap();

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);

    // Busy: the first turn is still open. Status says so. The daemon writes
    // the turn to the provider before it records the input and marks the
    // session working, so the provider can capture the input while status
    // still reads awaiting_input; wait for the daemon to catch up. The turn
    // cannot finish meanwhile: it is held until `release` exists, which is
    // written only further down.
    let status = wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    let session = &status["workspaces"][0]["sessions"][0];
    assert_eq!(session["alive"], true, "{status}");
    assert_eq!(session["liveness_source"], "daemon", "{status}");

    // No --kind: the workspace's chat is a codex chat. A short timeout proves
    // nothing waits on the busy session.
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Also run clippy",
        ])
        .assert()
        .success()
        .stdout(contains("queued codex message"))
        .stdout(contains("delivers at the next turn boundary"));
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        1,
        "the queued message must wait for the turn to end"
    );

    fs::write(&release, "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(|line| without_sender(serde_json::from_str(line).unwrap()))
        .collect::<Vec<_>>();
    assert_eq!(captured.len(), 2);
    // The queued message reaches the agent exactly as sent: no metadata
    // request appended, the same as a message that went straight in.
    assert!(captured[0].ends_with("Start the long task"), "{captured:?}");
    assert_eq!(captured[1], "Also run clippy", "{captured:?}");

    // The daemon records the delivered message just after the provider gets
    // it, so give the transcript a moment to catch up.
    let mut chat = String::new();
    for _ in 0..50 {
        let output = app()
            .args(["chat", "berlin", "--tail", "5"])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        chat = String::from_utf8(output).unwrap();
        if chat.contains("user: Also run clippy") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(chat.starts_with("chat berlin thread "), "{chat}");
    assert!(chat.contains("user: Start the long task"), "{chat}");
    assert!(chat.contains("user: Also run clippy"), "{chat}");

    let store = WorkspaceStore::open(app_database_path(temp.path())).unwrap();
    let session_id = store.list_sessions("berlin").unwrap()[0].id;
    app()
        .args(["archcar", "kill", &session_id.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), session_id);
}

/// Failure this guards: when the daemon delivered a queued message at a turn
/// boundary, it handed the turn to the provider first and only afterwards
/// marked the session not ready. A `session send` landing in that gap read
/// `ready = true`, went straight in, and was steered into the turn that had
/// just started -- two prompts merged into one turn. The daemon now marks the
/// session busy before the handoff, so the send queues for the next turn.
///
/// The gap is a few milliseconds in a real daemon. The test daemon is built
/// with the `test-handoff-delay` seam, which stalls right after each handoff,
/// so the send below lands in the gap every time.
#[cfg(unix)]
#[test]
fn cli_session_send_while_a_queued_message_is_handed_off_queues_behind_it() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_TEST_HANDOFF_DELAY_MS", Path::new("1500")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("queued codex message"));

    // End turn 1. The daemon drains the queue and hands "Then the second
    // task" to the provider; the moment the provider has it, send again.
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "a send during the queued handoff must queue, not join the live turn: {stdout}"
    );

    // Turn 2 is still held: the third message waits, then opens turn 3.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        2,
        "the third message must wait for turn 2 to end"
    );
    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(captured.len(), 3, "{captured:?}");
    assert_eq!(captured[0].0, "turn/start", "{captured:?}");
    assert!(
        captured[0].1.ends_with("Start the long task"),
        "{captured:?}"
    );
    assert_eq!(
        captured[1],
        ("turn/start".to_owned(), "Then the second task".to_owned())
    );
    assert_eq!(
        captured[2],
        ("turn/start".to_owned(), "Then the third task".to_owned())
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the queue drain's own busy mark. It is the only thing
/// that covers the gap between the drain sending a queued input and the
/// session loop taking it: until the loop gets to the input, nothing else has
/// marked the session busy, so without the drain's mark a `session send` in
/// that gap read `ready = true` and went straight in behind the queued input.
///
/// The test above cannot tell the drain's mark from the codex loop's: both
/// run for the same delivery, and either closes its window. Here the loop is
/// stalled as it takes the input, before it marks anything, so the drain's
/// mark is all that stands between the third send and the live turn.
#[cfg(unix)]
#[test]
fn cli_session_send_while_the_queue_drain_hands_off_queues_behind_it() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_TEST_HANDOFF_DELAY_MS", Path::new("1500")),
            ("ARCHDUCTOR_TEST_HANDOFF_PICKUP_DELAY_MS", Path::new("1500")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("queued codex message"));

    // End turn 1. The drain claims "Then the second task" and sends it; the
    // loop sits on it unmarked. Send the moment the claim lands.
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_empty_chat_queue(temp.path(), "berlin");
    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "a send while the drain hands off must queue, not go straight in: {stdout}"
    );

    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            ("turn/start".to_owned(), "Then the second task".to_owned()),
            ("turn/start".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the codex loop's own busy mark, on its own. A send to
/// an idle session with nothing queued goes straight to the session loop; the
/// daemon's queue drain never runs, so the loop's mark -- set before it writes
/// `turn/start` -- is the only thing that makes the next send queue. Without
/// it the next send read `ready = true` while the loop sat after the write,
/// and was steered into the live turn.
///
/// The first send is no use for this: it starts the session. The probe is
/// the send after turn 1 has finished.
#[cfg(unix)]
#[test]
fn cli_session_send_while_codex_takes_a_direct_send_queues_behind_it() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_TEST_HANDOFF_DELAY_MS", Path::new("1500")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    // Finish turn 1: idle, nothing queued, so the next send goes direct.
    // The loop marks the session ready itself; the daemon marks it ready
    // again when it handles the same `TurnCompleted`, and does so on its own
    // thread, later. Wait for that, or the late mark could clear the busy
    // mark of the send under test (a separate race this test is not about).
    let events = subscribe_to_archcar_events(temp.path());
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_session_state(&app, "berlin", "finished", "working");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "5000",
            "Then the second task",
        ])
        .assert()
        .success()
        // Straight in, not the queue route that also says "sent".
        .stdout(contains("sent codex message").and(contains("queued").not()));
    // The provider has turn 2; the loop is stalled just after writing it.
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "a send while codex takes a direct send must queue, not join the live turn: {stdout}"
    );

    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            ("turn/start".to_owned(), "Then the second task".to_owned()),
            ("turn/start".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the claude stream loop had the same ordering bug as
/// codex -- it wrote the user message to claude's stdin and only then marked
/// the session busy -- so a send in that gap read `ready = true` and was
/// written into the live turn. Same shape as the codex test above: a direct
/// send to an idle claude session, where the loop's mark is the only one.
#[cfg(unix)]
#[test]
fn cli_session_send_while_claude_takes_a_direct_send_queues_behind_it() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_claude = temp.path().join("fake-held-claude");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_claude(&fake_claude).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_TEST_HANDOFF_DELAY_MS", Path::new("1500")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_berlin_workspace(
        &app,
        temp.path(),
        "claude_code_executable_path",
        &fake_claude,
    );

    // Start the session and let it come up first, so turn 1 goes straight
    // in; a first send racing the transport start is covered by
    // `cli_session_send_first_claude_message_waits_for_the_transport_to_come_up`.
    app()
        .args(["session", "start", "berlin", "--kind", "claude"])
        .assert()
        .success();
    wait_for_archcar_ready(&app, wait_for_running_session(temp.path(), "berlin"));
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    // Finish turn 1: idle, nothing queued, so the next send goes direct.
    // The loop marks the session ready itself; the daemon marks it ready
    // again when it handles the same `TurnCompleted`, and does so on its own
    // thread, later. Wait for that, or the late mark could clear the busy
    // mark of the send under test (a separate race this test is not about).
    let events = subscribe_to_archcar_events(temp.path());
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_session_state(&app, "berlin", "finished", "working");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "5000",
            "Then the second task",
        ])
        .assert()
        .success()
        // Straight in, not the queue route that also says "sent".
        .stdout(contains("sent claude message").and(contains("queued").not()));
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued claude message"),
        "a send while claude takes a direct send must queue, not join the live turn: {stdout}"
    );

    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            ("turn".to_owned(), "Then the second task".to_owned()),
            ("turn".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the daemon marks a session ready on `TurnCompleted`
/// as a safety net for a provider `Ready` that is delayed or lost. It does so
/// on its event pump, after the session loop has already marked the session
/// ready itself. A `session send` landing between the two opened the next
/// turn and marked the session busy for it; the daemon's late mark for the
/// turn before then set `ready = true` again while that turn was live, and
/// the send after it was steered into the live turn instead of queueing. The
/// late mark now checks the session's turn generation and leaves a newer
/// turn's busy mark alone.
///
/// The gap is the pump's latency in a real daemon. The test daemon is built
/// with the `test-handoff-delay` seams; one stalls the pump just before the
/// late mark, so the second send lands in the gap every time.
#[cfg(unix)]
#[test]
fn cli_session_send_after_a_late_turn_boundary_mark_queues_behind_the_live_turn() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            (
                "ARCHDUCTOR_TEST_TURN_BOUNDARY_MARK_DELAY_MS",
                Path::new("3000"),
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");

    // End turn 1. The loop marks the session ready at once; the daemon's own
    // mark for the same `TurnCompleted` is held back by the stall.
    let events = subscribe_to_archcar_events(temp.path());
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_session_state(&app, "berlin", "finished", "working");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex message"));
    // Turn 2 is open and held. Only once the provider has it is the session
    // marked busy for it -- the loop marks busy before it writes the turn.
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    // The race needs turn 2 open before the late mark; if the stall ever ran
    // out first, this test would pass without exercising it.
    assert!(
        !events
            .try_iter()
            .any(|event| event["type"] == "turn_completed"),
        "turn 1's late ready mark landed before turn 2 started; lengthen the stall"
    );
    // Let the late mark for turn 1 land. The daemon broadcasts the event
    // only after it has handled it.
    wait_for_archcar_event(&events, "turn_completed");

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "a send after turn 1's late ready mark must queue behind turn 2, not join it: {stdout}"
    );

    // Turn 2 is still held: the third message waits, then opens turn 3.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        2,
        "the third message must wait for turn 2 to end"
    );
    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            ("turn/start".to_owned(), "Then the second task".to_owned()),
            ("turn/start".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: `session send --immediate` reaches a busy claude
/// session and marks it busy for a new turn generation. Claude had no tool
/// boundary left to take the message in at, so it ran it as a turn of its
/// own after the open one. The open turn's completion still recorded every
/// generation started so far as finished, so the daemon's ready mark for it
/// reopened the session while the immediate message's turn was live, and the
/// next ordinary send was steered into that turn instead of queueing. A
/// completion now finishes only the inputs claude had taken in by its
/// `result`.
///
/// No stall is needed: the immediate message is in before turn 1 ends, so the
/// daemon's mark for turn 1 always sees its generation.
#[cfg(unix)]
#[test]
fn cli_session_send_after_an_immediate_claude_message_queues_behind_its_turn() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_claude = temp.path().join("fake-held-claude");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_claude(&fake_claude).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_FAKE_CLAUDE_MIDTURN", Path::new("queue")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_berlin_workspace(
        &app,
        temp.path(),
        "claude_code_executable_path",
        &fake_claude,
    );

    app()
        .args(["session", "start", "berlin", "--kind", "claude"])
        .assert()
        .success();
    wait_for_archcar_ready(&app, wait_for_running_session(temp.path(), "berlin"));
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success()
        .stdout(contains("sent claude immediate message"));
    // Claude has it, so the loop has marked the session busy for it.
    wait_for_file_lines_through_stalls(&provider_inputs, 2);

    // End turn 1. Claude moves straight on to the immediate message's turn,
    // which stays held.
    let events = subscribe_to_archcar_events(temp.path());
    fs::write(release.with_extension("1"), "").unwrap();
    // The daemon broadcasts turn 1's completion only after its ready mark.
    wait_for_archcar_event(&events, "turn_completed");

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued claude message"),
        "a send while the immediate message's turn is live must queue, not join it: {stdout}"
    );

    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        2,
        "the third message must wait for the immediate message's turn to end"
    );
    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            ("queued".to_owned(), "Also check the edge case".to_owned()),
            ("turn".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// The daemon rebuilds a workspace's summary after a turn, and that runs git
/// over the worktree and every sibling workspace. However long git takes, the
/// message queued behind the turn must go out when the turn ends.
#[cfg(unix)]
#[test]
fn cli_queued_message_does_not_wait_for_the_summary_after_a_turn() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_claude = temp.path().join("fake-held-claude");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_claude(&fake_claude).unwrap();

    // The daemon's git: the real one, except that it hangs while `hold` exists.
    let bin = temp.path().join("bin");
    let hold = temp.path().join("hold-git");
    let held = temp.path().join("git-was-held");
    fs::create_dir_all(&bin).unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let real_git = std::env::split_paths(&path)
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    let git = bin.join("git");
    fs::write(
        &git,
        format!(
            "#!/bin/sh\nwhile [ -e '{}' ]; do echo \"$@\" >> '{}'; sleep 0.1; done\nexec '{}' \"$@\"\n",
            hold.display(),
            held.display(),
            real_git.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
    let daemon_path = PathBuf::from(
        std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&path))).unwrap(),
    );

    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("PATH", &daemon_path),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_berlin_workspace(
        &app,
        temp.path(),
        "claude_code_executable_path",
        &fake_claude,
    );

    app()
        .args(["session", "start", "berlin", "--kind", "claude"])
        .assert()
        .success();
    wait_for_archcar_ready(&app, wait_for_running_session(temp.path(), "berlin"));
    let send = |text: &str, expected: &'static str| {
        app()
            .args(["session", "send", "berlin", "--kind", "claude"])
            .args(["--timeout-ms", "5000", text])
            .assert()
            .success()
            .stdout(contains(expected));
    };
    send("Start the long task", "sent claude message");
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    send("Then the second task", "queued claude message");

    // Summaries are rebuilt at most every two seconds inside a turn. Past
    // that, the turn's last message starts one, just ahead of the turn's end.
    std::thread::sleep(Duration::from_millis(2500));
    fs::write(&hold, "").unwrap();
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    // Git did hang, or this would prove nothing about the summary.
    wait_for_file_lines_through_stalls(&held, 1);
    fs::remove_file(&hold).unwrap();
    kill_berlin_session(&app, temp.path());
}

/// The other way claude takes an immediate message: at the open turn's next
/// tool boundary, folded into that turn, whose one `result` then answers
/// both. Nothing of the message's own is left to run, so the session must
/// come back ready at that `result` -- a completion that left the merged
/// message's generation open would keep the session busy for good and strand
/// every later send in the queue.
#[cfg(unix)]
#[test]
fn cli_session_immediate_claude_message_merged_into_the_turn_leaves_the_session_ready() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_claude = temp.path().join("fake-held-claude");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_claude(&fake_claude).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_FAKE_CLAUDE_MIDTURN", Path::new("join")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_berlin_workspace(
        &app,
        temp.path(),
        "claude_code_executable_path",
        &fake_claude,
    );

    app()
        .args(["session", "start", "berlin", "--kind", "claude"])
        .assert()
        .success();
    let session_id = wait_for_running_session(temp.path(), "berlin");
    wait_for_archcar_ready(&app, session_id);
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success()
        .stdout(contains("sent claude immediate message"));
    wait_for_file_lines_through_stalls(&provider_inputs, 2);

    let events = subscribe_to_archcar_events(temp.path());
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_archcar_ready(&app, session_id);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "5000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("sent claude message").and(contains("queued").not()));
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            ("joined".to_owned(), "Also check the edge case".to_owned()),
            ("turn".to_owned(), "Then the second task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: a codex `--immediate` steer joins the open turn, so
/// that turn's `turn/completed` honestly ends it too -- unless the turn ended
/// on codex's side just before the steer arrived. Codex then refuses the
/// steer and the loop starts the message as a new turn instead. That turn
/// went out with the session still marked ready by the old turn's
/// completion, so the next ordinary send was steered into it instead of
/// queueing. The fallback start now marks the session busy for its turn.
#[cfg(unix)]
#[test]
fn cli_session_send_after_a_refused_codex_steer_queues_behind_the_fallback_turn() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_FAKE_CODEX_STEER", Path::new("late")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    wait_for_codex_turn_started(temp.path(), "turn-1");

    let events = subscribe_to_archcar_events(temp.path());
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex immediate message"));
    // The refused steer, then the turn the loop started for it instead.
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    wait_for_archcar_event(&events, "turn_completed");

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "a send while the fallback turn is live must queue, not join it: {stdout}"
    );

    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        3,
        "the third message must wait for the fallback turn to end"
    );
    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 4);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            (
                "turn/steer".to_owned(),
                "Also check the edge case".to_owned()
            ),
            (
                "turn/start".to_owned(),
                "Also check the edge case".to_owned()
            ),
            ("turn/start".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the same refused steer as above, in the other order.
/// Codex refuses the steer while the turn it named is still ending, the loop
/// starts the fallback turn, and only then does the old turn's
/// `turn/completed` arrive. That completion finished every turn started so
/// far, the fallback turn's included, and marked the session ready over it,
/// so the next ordinary send was steered into the fallback turn instead of
/// queueing. A codex completion now finishes only the inputs that joined the
/// turn it names.
#[cfg(unix)]
#[test]
fn cli_session_send_after_a_steer_refused_before_its_turn_completed_queues_behind_the_fallback_turn(
) {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_FAKE_CODEX_STEER", Path::new("refuse-first")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    wait_for_codex_turn_started(temp.path(), "turn-1");

    let events = subscribe_to_archcar_events(temp.path());
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex immediate message"));
    // The refused steer, the fallback turn, and only then turn 1's
    // completion, which is the one completion so far.
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    wait_for_archcar_event(&events, "turn_completed");

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "a send after the old turn's late completion must queue behind the fallback turn, \
         not join it: {stdout}"
    );

    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        3,
        "the third message must wait for the fallback turn to end"
    );
    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_file_lines_through_stalls(&provider_inputs, 4);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            (
                "turn/steer".to_owned(),
                "Also check the edge case".to_owned()
            ),
            (
                "turn/start".to_owned(),
                "Also check the edge case".to_owned()
            ),
            ("turn/start".to_owned(), "Then the third task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: a codex completion finishes only the inputs that
/// joined its turn, so an accepted steer must count as one of them. If it did
/// not, its turn would stay open after codex ended it, and every later send
/// would queue behind a turn that never completes.
#[cfg(unix)]
#[test]
fn cli_session_send_after_an_accepted_codex_steer_goes_straight_in_once_its_turn_ends() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    wait_for_codex_turn_started(temp.path(), "turn-1");

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex immediate message"));
    // The fake accepts the steer before recording it, so its acceptance is
    // ahead of turn 1's completion on codex's output.
    wait_for_file_lines_through_stalls(&provider_inputs, 2);

    let events = subscribe_to_archcar_events(temp.path());
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_archcar_ready(&app, 1);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "5000",
            "Then the next task",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex message"));
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            (
                "turn/steer".to_owned(),
                "Also check the edge case".to_owned()
            ),
            ("turn/start".to_owned(), "Then the next task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: codex refuses a steer, then rejects the fallback
/// `turn/start` the refusal triggers, and only then does the old turn's
/// `turn/completed` arrive. The failed input had started two turn generations
/// that no completion would ever finish, so that completion left the session
/// busy for good, and the daemon's own ready mark, gated on the same ledger,
/// could not rescue it. A failed input now retires its generations. Nothing is
/// live on codex's side afterwards, so an ordinary send goes straight in.
#[cfg(unix)]
#[test]
fn a_rejected_fallback_start_must_not_leave_the_session_stuck_busy() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            ("ARCHDUCTOR_FAKE_CODEX_STEER", Path::new("reject-fallback")),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    wait_for_codex_turn_started(temp.path(), "turn-1");

    let events = subscribe_to_archcar_events(temp.path());
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success();
    // The refused steer, the fallback turn/start codex rejects, and then the
    // old turn's completion.
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_archcar_ready(&app, 1);

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "2000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("sent codex message"),
        "no turn is live after the rejected fallback and the old turn's \
         completion, so an ordinary send must go straight in: {stdout}"
    );
    wait_for_file_lines_through_stalls(&provider_inputs, 4);

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: as above, in `late`'s order: the old turn completes,
/// codex refuses the steer, and then rejects the fallback `turn/start`. The
/// fallback's busy mark was the last thing to touch readiness, and nothing
/// was left to clear it, so the session stayed busy with no turn live. The
/// rejection now retires the input and, with nothing live, marks the session
/// ready.
#[cfg(unix)]
#[test]
fn a_fallback_start_rejected_after_its_turn_completed_leaves_the_session_ready() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            (
                "ARCHDUCTOR_FAKE_CODEX_STEER",
                Path::new("late-reject-fallback"),
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    wait_for_codex_turn_started(temp.path(), "turn-1");

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success();
    // The steer, then the fallback turn/start codex rejects.
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    wait_for_archcar_ready(&app, 1);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "2000",
            "Then the third task",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex message"));
    wait_for_file_lines_through_stalls(&provider_inputs, 4);

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: codex refuses a steer and rejects the fallback
/// `turn/start`, but the turn the steer named is still live. Retiring the
/// failed input must leave the session busy until that turn completes; marking
/// it ready would hand the next ordinary send straight to codex mid-turn. The
/// `reject-fallback` fixture completes the old turn in the same tick as the
/// rejection, so it cannot see this; `reject-fallback-open` holds the turn open
/// on its own release file.
#[cfg(unix)]
#[test]
fn a_rejected_fallback_start_must_not_ready_a_session_whose_turn_is_still_live() {
    let temp = tempfile::tempdir().unwrap();
    init_repo(temp.path().join("demo"));
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            (
                "ARCHDUCTOR_FAKE_CODEX_STEER",
                Path::new("reject-fallback-open"),
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    create_berlin_workspace(&app, temp.path(), "codex_executable_path", &fake_codex);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    wait_for_codex_turn_started(temp.path(), "turn-1");

    let events = subscribe_to_archcar_events(temp.path());
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--immediate",
            "--timeout-ms",
            "5000",
            "Also check the edge case",
        ])
        .assert()
        .success();
    // The refused steer, then the fallback turn/start codex rejects. Turn 1
    // stays live past the rejection.
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    wait_for_archcar_event(&events, "session_error");

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "2000",
            "Then the third task",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    assert!(
        stdout.contains("queued codex message"),
        "turn 1 is still live after the rejected fallback, so an ordinary send \
         must queue, not go straight in: {stdout}"
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        3,
        "the queued send must wait for turn 1 to end"
    );

    // Turn 1 ends; nothing else is live, so the queued send starts turn 2.
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_file_lines_through_stalls(&provider_inputs, 4);
    wait_for_codex_turn_started(temp.path(), "turn-2");

    fs::write(release.with_extension("2"), "").unwrap();
    wait_for_archcar_event(&events, "turn_completed");
    wait_for_archcar_ready(&app, 1);

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "2000",
            "Then the fourth task",
        ])
        .assert()
        .success()
        .stdout(contains("sent codex message"));
    wait_for_file_lines_through_stalls(&provider_inputs, 5);

    let captured = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(received)
        .collect::<Vec<_>>();
    assert_eq!(
        captured[1..],
        [
            (
                "turn/steer".to_owned(),
                "Also check the edge case".to_owned()
            ),
            (
                "turn/start".to_owned(),
                "Also check the edge case".to_owned()
            ),
            ("turn/start".to_owned(), "Then the third task".to_owned()),
            ("turn/start".to_owned(), "Then the fourth task".to_owned()),
        ],
        "{captured:?}"
    );

    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the daemon marks a session busy before it hands a
/// queued message to the session loop, trusting the loop to either start the
/// turn or mark the session failed. Two `continue` paths in the loop's
/// `SendInput` handler -- the first-turn history check failing, and (Codex
/// only) the app-server thread not being initialized -- did neither: they
/// emitted a `SessionError` and dropped the message, so no turn ever started,
/// no `TurnCompleted` ever cleared the busy state, and `status` reported the
/// session `working` forever. Those paths now mark the session failed, which
/// `archcar status` reports as `state=failed` and `status` as no longer live.
///
/// The test daemon is built with the `test-handoff-delay` seams; one of them
/// makes the first-turn history check fail once a marker file exists, so the
/// first send starts the session normally and only the queued one is dropped.
#[cfg(unix)]
#[test]
fn cli_session_queued_send_dropped_before_the_turn_starts_resolves_to_failed() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let force_error = temp.path().join("force-first-turn-check-error");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            (
                "ARCHDUCTOR_TEST_FORCE_FIRST_TURN_CHECK_ERROR_PATH",
                &force_error,
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "codex_executable_path = {:?}\n",
            fake_codex.to_string_lossy()
        ),
    )
    .unwrap();

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("queued codex message"));

    let store = WorkspaceStore::open(app_database_path(temp.path())).unwrap();
    let session_id = store.list_sessions("berlin").unwrap()[0].id;

    // From here on the session loop's first-turn history check fails. End
    // turn 1: the daemon marks the session busy and hands "Then the second
    // task" to the loop, which drops it before starting a turn.
    fs::write(&force_error, "").unwrap();
    fs::write(release.with_extension("1"), "").unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let output = app()
            .args(["archcar", "status", &session_id.to_string()])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let daemon_status = String::from_utf8(output).unwrap();
        if daemon_status.contains("state=failed") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "a dropped send must resolve the session to failed, not leave it claiming a turn: {daemon_status}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    // A failed session is no longer live, but `status` reports it as failed
    // even though the last turn that actually ran succeeded.
    let output = app()
        .args(["status", "berlin", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let status: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let session = &status["workspaces"][0]["sessions"][0];
    assert_eq!(session["alive"], false, "{status}");
    assert_eq!(session["state"], "failed", "{status}");
    assert_eq!(
        fs::read_to_string(&provider_inputs)
            .unwrap()
            .lines()
            .count(),
        1,
        "the dropped message must never reach the provider: {status}"
    );

    app()
        .args(["archcar", "kill", &session_id.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), session_id);
}

/// Failure this guards: a direct send to an idle ("finished") Codex session
/// whose loop could not prepare or persist the input -- under write load,
/// "database is locked" after the busy timeout -- was acknowledged to nobody
/// and lost: no turn started and nothing was queued. The loop also marked the
/// session failed while its process lived on, and every later send for the
/// thread was handed that failed session back and refused. The message must
/// go to the head of the thread's queue, and the next send must replace the
/// failed session and deliver both.
#[cfg(unix)]
#[test]
fn cli_session_direct_send_the_loop_cannot_take_is_queued_and_delivered_by_a_fresh_session() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let force_error = temp.path().join("force-first-turn-check-error");
    let ready_handled = temp
        .path()
        .join("force-first-turn-check-error.ready-handled");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            (
                "ARCHDUCTOR_TEST_FORCE_FIRST_TURN_CHECK_ERROR_PATH",
                &force_error,
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "codex_executable_path = {:?}\n",
            fake_codex.to_string_lossy()
        ),
    )
    .unwrap();

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    fs::write(release.with_extension("1"), "").unwrap();
    wait_for_session_state(&app, "berlin", "finished", "working");
    // "finished" shows once the daemon has handled the turn's TurnCompleted;
    // the SessionReady the loop sends right behind it can still be waiting,
    // and it drains the queue. Wait until the daemon has handled it (one for
    // the session coming up, one for turn 1 ending), so no drain is left to
    // claim the requeued send back off the queue before it is listed.
    wait_for_file_lines_through_stalls(&ready_handled, 2);

    // The idle session's loop now fails to take a direct send. Armed before
    // the send's process starts, so both the loop's check and the daemon's
    // wait for the loop's answer see it: the send is told "queued" once the
    // loop has requeued it, however long that write takes, rather than racing
    // the daemon's short confirmation window.
    fs::write(&force_error, "").unwrap();
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "5000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("so it is queued"));
    let store = WorkspaceStore::open(app_database_path(temp.path())).unwrap();
    let failed_session = store.list_sessions("berlin").unwrap()[0].id;
    let thread_id = store.list_sessions("berlin").unwrap()[0]
        .chat_thread_id
        .unwrap();
    app()
        .args(["archcar", "queue", "list", &thread_id.to_string()])
        .assert()
        .success()
        .stdout(contains("Then the second task"));

    // With the fault gone, the next send replaces the failed session, which
    // delivers the queued message.
    fs::remove_file(&force_error).unwrap();
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "And the third",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 2);
    let delivered = fs::read_to_string(&provider_inputs).unwrap();
    assert!(
        delivered
            .lines()
            .nth(1)
            .unwrap()
            .contains("Then the second task"),
        "{delivered}"
    );
    wait_for_fresh_session(temp.path(), "berlin", failed_session);
    kill_berlin_session(&app, temp.path());
}

/// Failure this guards: the daemon takes a queued message off the queue
/// before the session loop writes it to the provider. When the loop then
/// failed the handoff, the session was marked failed but the message was
/// simply gone -- the user had to notice and retype it. It must go back to the
/// head of the thread's queue, and be delivered (and shown in the thread)
/// once, by the next session.
#[cfg(unix)]
#[test]
fn cli_session_queued_send_dropped_before_the_turn_starts_stays_queued_for_the_next_session() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_codex = temp.path().join("fake-held-codex");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let release = temp.path().join("release-turn");
    let force_error = temp.path().join("force-first-turn-check-error");
    let fake_home = temp.path().join("home");
    write_fake_held_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_RELEASE_PATH", &release),
            (
                "ARCHDUCTOR_TEST_FORCE_FIRST_TURN_CHECK_ERROR_PATH",
                &force_error,
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "codex_executable_path = {:?}\n",
            fake_codex.to_string_lossy()
        ),
    )
    .unwrap();

    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "Start the long task",
        ])
        .assert()
        .success();
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    wait_for_session_state(&app, "berlin", "working", "awaiting_input");
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--timeout-ms",
            "1000",
            "Then the second task",
        ])
        .assert()
        .success()
        .stdout(contains("queued codex message"));

    let store = WorkspaceStore::open(app_database_path(temp.path())).unwrap();
    let session = store.list_sessions("berlin").unwrap()[0].clone();
    let session_id = session.id;
    let thread_id = session.chat_thread_id.unwrap();

    // From here on the session loop's first-turn history check fails. End
    // turn 1: the daemon marks the session busy and hands "Then the second
    // task" to the loop, which drops it before starting a turn.
    fs::write(&force_error, "").unwrap();
    fs::write(release.with_extension("1"), "").unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let output = app()
            .args(["archcar", "status", &session_id.to_string()])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let daemon_status = String::from_utf8(output).unwrap();
        if daemon_status.contains("state=failed") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "a dropped send must resolve the session to failed, not leave it claiming a turn: {daemon_status}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
    // The message never reached the provider, so it is back at the head of
    // the thread's queue rather than gone with the failed session, and the
    // thread does not claim it was sent.
    let output = app()
        .args(["status", "berlin", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let status: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        status["workspaces"][0]["sessions"][0]["queued_inputs"], 1,
        "{status}"
    );
    app()
        .args(["archcar", "queue", "list", &thread_id.to_string()])
        .assert()
        .success()
        .stdout(contains("Then the second task"));
    let sent = |text: &str| {
        WorkspaceStore::open(app_database_path(temp.path()))
            .unwrap()
            .list_chat_messages(thread_id)
            .unwrap()
            .iter()
            .filter(|message| message.content == text)
            .count()
    };
    assert_eq!(sent("Then the second task"), 0);

    // The next session for the thread delivers it, ahead of anything queued
    // after it, and the thread shows it once.
    app()
        .args(["archcar", "kill", &session_id.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), session_id);
    fs::remove_file(&force_error).unwrap();
    app()
        .args([
            "archcar",
            "queue",
            "add",
            &thread_id.to_string(),
            "And a third",
        ])
        .assert()
        .success();
    // A fresh session has to spawn and come up first, and every handoff on
    // this daemon stalls.
    wait_for_file_lines_through_stalls(&provider_inputs, 3);
    let delivered: Vec<String> = fs::read_to_string(&provider_inputs)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    assert!(
        delivered[1].contains("Then the second task"),
        "{delivered:?}"
    );
    assert!(delivered[2].contains("And a third"), "{delivered:?}");
    assert_eq!(sent("Then the second task"), 1);

    let live = WorkspaceStore::open(app_database_path(temp.path()))
        .unwrap()
        .list_sessions("berlin")
        .unwrap()
        .into_iter()
        .find(|session| session.status == archductor_core::workspace::ProcessStatus::Running)
        .expect("the retry ran in a new session");
    app()
        .args(["archcar", "kill", &live.id.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), live.id);
}

/// Failure this guards: a provider that dies mid-handshake leaves the session
/// with `runtime_state = failed` while its process `status` still reads
/// `running`, and `session send` printed both side by side, e.g. "session 1 is
/// not running (status=running state=failed)" -- a message that contradicts
/// itself. The send must fail with a message that names the failed state and
/// does not also call the session running.
#[cfg(unix)]
#[test]
fn cli_session_send_to_a_provider_that_fails_its_handshake_reports_one_state() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let fake_codex = temp.path().join("fake-failing-codex");
    let fake_home = temp.path().join("home");
    write_fake_failing_codex(&fake_codex).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[("HOME", &fake_home), ("USERPROFILE", &fake_home)],
    );
    let app = || app_with_home(temp.path(), &fake_home);

    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "codex_executable_path = {:?}\n",
            fake_codex.to_string_lossy()
        ),
    )
    .unwrap();

    // The first send spawns the session; its readiness check runs while the
    // handshake is still in flight, so it is not the call under test.
    app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--timeout-ms",
            "5000",
            "hello",
        ])
        .output()
        .unwrap();
    let store = WorkspaceStore::open(app_database_path(temp.path())).unwrap();
    let record = store.list_sessions("berlin").unwrap()[0].clone();
    let session_id = record.id.to_string();
    let thread_id = record.chat_thread_id.unwrap().to_string();

    // Wait for the handshake failure to land: the daemon still reports the
    // process as running, but the provider state is failed.
    let mut status = String::new();
    for _ in 0..100 {
        let output = app()
            .args(["archcar", "status", &session_id])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        status = String::from_utf8(output).unwrap();
        if status.contains("state=failed") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(status.contains("status=running"), "{status}");
    assert!(status.contains("state=failed"), "{status}");

    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "codex",
            "--thread-id",
            &thread_id,
            "--timeout-ms",
            "5000",
            "hello again",
        ])
        .assert()
        .failure()
        .get_output()
        .clone();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("state=failed"), "{stderr}");
    assert!(
        !(stderr.contains("status=running") && stderr.contains("state=failed")),
        "the message must not call the failed session running: {stderr}"
    );
}

/// Failure this guards: the CLI skipped the readiness wait for a Claude
/// thread's first message, a leftover from when a fresh Claude session only
/// reported ready after reading its first input. It now reports ready once its
/// transport is up, and the daemon refuses non-immediate input before that, so
/// a first send that beat the transport failed with "claude session N is not
/// ready for automatic input" instead of waiting the way every later send does.
///
/// The test daemon is built with the `test-handoff-delay` seams; one of them
/// holds the new session just before its transport reports ready until a file
/// exists, so the send lands in that window every run.
#[cfg(unix)]
#[test]
fn cli_session_send_first_claude_message_waits_for_the_transport_to_come_up() {
    let temp = tempfile::tempdir().unwrap();
    let fake_claude = temp.path().join("fake-claude");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let hold = temp.path().join("release-claude-transport");
    let not_ready_seen = temp.path().join("not-ready-status-seen");
    let fake_home = temp.path().join("home");
    write_fake_claude_stream(&fake_claude).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_TEST_HOLD_CLAUDE_READY_PATH", &hold),
            (
                "ARCHDUCTOR_TEST_NOT_READY_STATUS_SEEN_PATH",
                &not_ready_seen,
            ),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_claude_workspace(&app, temp.path(), &fake_claude);

    let send = std::thread::spawn({
        let mut send = app();
        send.args([
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--timeout-ms",
            "15000",
            "First message",
        ]);
        move || send.output().unwrap()
    });
    // Release the transport only once the daemon has told the send the
    // session is not ready, so the send has met it before it came up. Nothing
    // else here asks the daemon for status, so the marker is the send's.
    let deadline = Instant::now() + Duration::from_secs(15);
    while !not_ready_seen.exists() {
        assert!(
            Instant::now() < deadline,
            "the send never saw the held session not ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let session_id = wait_for_running_session(temp.path(), "berlin");
    fs::write(&hold, "").unwrap();

    let output = send.join().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "a first claude send racing the transport start must wait, not be refused\n\
         stdout: {stdout}\nstderr: {stderr}"
    );
    assert!(stdout.contains("sent claude message"), "{stdout}");
    wait_for_file_lines_through_stalls(&provider_inputs, 1);
    // Delivered as the first turn, so behind the general prompt.
    let captured = fs::read_to_string(&provider_inputs).unwrap();
    let captured = serde_json::from_str::<String>(captured.trim_end()).unwrap();
    assert!(captured.ends_with("\n\nFirst message"), "{captured:?}");

    app()
        .args(["archcar", "kill", &session_id.to_string()])
        .assert()
        .success();
    wait_for_session_exit(temp.path(), session_id);
}

/// The other half of the wait above: a first Claude send to a session whose
/// transport never comes up fails once `--timeout-ms` runs out, and says it
/// timed out waiting for the session, not that the daemon refused the input.
#[cfg(unix)]
#[test]
fn cli_session_send_first_claude_message_times_out_when_the_transport_never_comes_up() {
    let temp = tempfile::tempdir().unwrap();
    let fake_claude = temp.path().join("fake-claude");
    let provider_inputs = temp.path().join("provider-inputs.txt");
    let hold = temp.path().join("never-created");
    let fake_home = temp.path().join("home");
    write_fake_claude_stream(&fake_claude).unwrap();
    let _archcar = ArchcarDaemon::start(
        temp.path(),
        &[
            ("HOME", &fake_home),
            ("USERPROFILE", &fake_home),
            ("ARCHDUCTOR_CAPTURE_PATH", &provider_inputs),
            ("ARCHDUCTOR_TEST_HOLD_CLAUDE_READY_PATH", &hold),
        ],
    );
    let app = || app_with_home(temp.path(), &fake_home);
    create_claude_workspace(&app, temp.path(), &fake_claude);
    // Spawn the session up front so the send's whole budget goes to waiting
    // for the transport, not to the daemon spawning the session.
    app()
        .args(["session", "start", "berlin", "--kind", "claude"])
        .assert()
        .success();
    let session_id = wait_for_running_session(temp.path(), "berlin");
    wait_for_archcar_status_contains(&app, session_id, "ready=false");

    let timeout = Duration::from_millis(1500);
    let started = Instant::now();
    let output = app()
        .args([
            "session",
            "send",
            "berlin",
            "--kind",
            "claude",
            "--timeout-ms",
            &timeout.as_millis().to_string(),
            "First message",
        ])
        .assert()
        .failure()
        .get_output()
        .clone();
    let elapsed = started.elapsed();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.contains(&format!(
            "timed out waiting for session {session_id} to become ready (still state=starting)"
        )),
        "{stderr}"
    );
    assert!(
        !stderr.contains("not ready for automatic input"),
        "{stderr}"
    );
    assert!(
        elapsed >= timeout,
        "the send gave up after {elapsed:?}, before its {timeout:?} timeout"
    );
    assert!(
        elapsed < timeout + Duration::from_secs(10),
        "the send took {elapsed:?}; --timeout-ms {timeout:?} must bound it"
    );
    assert!(
        !provider_inputs.exists(),
        "nothing may reach a transport that never came up"
    );
}

/// A Claude `--input-format stream-json` stand-in: records each user turn's
/// text to `ARCHDUCTOR_CAPTURE_PATH` and completes it at once.
#[cfg(unix)]
fn write_fake_claude_stream(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::write(
        path,
        r#"#!/usr/bin/env python3
import json
import os
import sys

capture = os.environ["ARCHDUCTOR_CAPTURE_PATH"]
turn = 0

def emit(message):
    message["session_id"] = "fake-claude-session"
    print(json.dumps(message), flush=True)

for raw in sys.stdin:
    message = json.loads(raw)
    if message.get("type") != "user":
        continue
    turn += 1
    with open(capture, "a", encoding="utf-8") as output:
        output.write(json.dumps(message["message"]["content"][0]["text"]) + "\n")
    if turn == 1:
        emit({"type": "system", "subtype": "init", "uuid": "init", "model": "claude-fixture"})
    emit({"type": "assistant", "uuid": "assistant-%d" % turn, "message": {"id": "msg-%d" % turn, "role": "assistant", "content": [{"type": "text", "text": "done %d" % turn}]}})
    emit({"type": "result", "subtype": "success", "uuid": "result-%d" % turn, "result": "done %d" % turn, "duration_ms": 1})
"#,
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// Adds the `demo` repo with a `berlin` workspace whose Claude is `claude`.
#[cfg(unix)]
fn create_claude_workspace(app: &dyn Fn() -> AssertCommand, root: &Path, claude: &Path) {
    let repo_path = init_repo(root.join("demo"));
    let workspace_parent = root.join("workspaces/demo");
    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!(
            "claude_code_executable_path = {:?}\n",
            claude.to_string_lossy()
        ),
    )
    .unwrap();
}

/// Polls `archcar status <session>` until it prints `needle`.
#[cfg(unix)]
fn wait_for_archcar_status_contains(
    app: &dyn Fn() -> AssertCommand,
    session_id: i64,
    needle: &str,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let output = app()
            .args(["archcar", "status", &session_id.to_string()])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.contains(needle) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "session {session_id} never reported {needle}: {stdout}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A codex app-server stand-in that answers `initialize` with an error, the
/// way a crashed or misconfigured provider fails its handshake.
#[cfg(unix)]
fn write_fake_failing_codex(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::write(
        path,
        r#"#!/usr/bin/env python3
import json
import sys

for raw in sys.stdin:
    message = json.loads(raw)
    if message.get("method") == "initialize":
        print(json.dumps({"id": message["id"], "error": {"message": "codex failed to start: port already in use"}}), flush=True)
"#,
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// A codex app-server stand-in whose first turn stays open until
/// `$ARCHDUCTOR_RELEASE_PATH` exists; later turns complete at once.
#[cfg(unix)]
fn write_fake_busy_codex(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::write(
        path,
        r#"#!/usr/bin/env python3
import json
import os
import sys
import threading
import time

capture = os.environ["ARCHDUCTOR_CAPTURE_PATH"]
release = os.environ["ARCHDUCTOR_RELEASE_PATH"]
lock = threading.Lock()

def emit(message):
    with lock:
        print(json.dumps(message), flush=True)

def complete(turn_id):
    emit({"method": "turn/completed", "params": {"turn": {"id": turn_id, "status": "completed"}}})

def complete_when_released(turn_id):
    while not os.path.exists(release):
        time.sleep(0.05)
    complete(turn_id)

turns = 0
for raw in sys.stdin:
    message = json.loads(raw)
    method = message.get("method")
    if method == "initialize":
        emit({"id": message["id"], "result": {}})
    elif method in ("thread/start", "thread/resume"):
        emit({"id": message["id"], "result": {"thread": {"id": "thread-busy"}}})
    elif method == "turn/start":
        turns += 1
        with open(capture, "a", encoding="utf-8") as output:
            output.write(json.dumps(message["params"]["input"][0]["text"]) + "\n")
        turn_id = "turn-%d" % turns
        emit({"id": message["id"], "result": {"turn": {"id": turn_id}}})
        emit({"method": "turn/started", "params": {"turn": {"id": turn_id}}})
        if turns == 1:
            threading.Thread(target=complete_when_released, args=(turn_id,), daemon=True).start()
        else:
            complete(turn_id)
"#,
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// A codex app-server stand-in that holds turn N open until
/// `$ARCHDUCTOR_RELEASE_PATH.N` exists, and records every input it receives
/// as a `[method, text]` line, so a steer into a live turn shows up as such.
///
/// With `$ARCHDUCTOR_FAKE_CODEX_STEER=late`, every steer arrives just after
/// the open turn ended on codex's side: the turn's `turn/completed` goes out
/// first, then the steer is refused, as codex refuses a steer whose
/// `expectedTurnId` is no longer the active turn.
///
/// With `$ARCHDUCTOR_FAKE_CODEX_STEER=refuse-first`, the steer is refused
/// while the turn it named is still ending, and that turn's `turn/completed`
/// only goes out once the next turn has started: after the fallback
/// `turn/start`'s response and `turn/started`.
///
/// With `$ARCHDUCTOR_FAKE_CODEX_STEER=reject-fallback`, the steer is refused
/// the same way, but the fallback `turn/start` is rejected too, and only then
/// does the named turn's `turn/completed` go out.
/// `late-reject-fallback` is `late` with the fallback `turn/start` rejected.
/// `reject-fallback-open` is `reject-fallback` whose rejected fallback does
/// not force the covered-for turn to completion: that turn stays open on its
/// own release file, so a test can observe the session still busy before it
/// ends, instead of the two events landing in the same tick.
#[cfg(unix)]
fn write_fake_held_codex(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::write(
        path,
        r#"#!/usr/bin/env python3
import json
import os
import sys
import threading
import time

capture = os.environ["ARCHDUCTOR_CAPTURE_PATH"]
release = os.environ["ARCHDUCTOR_RELEASE_PATH"]
steer_mode = os.environ.get("ARCHDUCTOR_FAKE_CODEX_STEER")
late_steer = steer_mode in ("late", "late-reject-fallback")
refuse_first = steer_mode in ("refuse-first", "reject-fallback", "reject-fallback-open")
reject_fallback = steer_mode in ("reject-fallback", "late-reject-fallback", "reject-fallback-open")
stay_open = steer_mode == "reject-fallback-open"
lock = threading.RLock()
completed = set()
ending = []
rejecting = []

def emit(message):
    with lock:
        print(json.dumps(message), flush=True)

def record(method, params):
    with open(capture, "a", encoding="utf-8") as output:
        output.write(json.dumps([method, params["input"][0]["text"]]) + "\n")

def complete(turn_id):
    with lock:
        if turn_id in completed:
            return
        completed.add(turn_id)
        emit({"method": "turn/completed", "params": {"turn": {"id": turn_id, "status": "completed"}}})

def complete_when_released(turn, turn_id):
    while not os.path.exists("%s.%d" % (release, turn)):
        time.sleep(0.05)
    complete(turn_id)

turns = 0
for raw in sys.stdin:
    message = json.loads(raw)
    method = message.get("method")
    if method == "initialize":
        emit({"id": message["id"], "result": {}})
    elif method in ("thread/start", "thread/resume"):
        emit({"id": message["id"], "result": {"thread": {"id": "thread-held"}}})
    elif method == "turn/start" and rejecting:
        rejecting.pop()
        record(method, message["params"])
        emit({"id": message["id"], "error": {"code": -32600, "message": "cannot start a turn now"}})
        if stay_open:
            ending.clear()
        else:
            while ending:
                complete(ending.pop())
    elif method == "turn/start":
        turns += 1
        record(method, message["params"])
        turn_id = "turn-%d" % turns
        emit({"id": message["id"], "result": {"turn": {"id": turn_id}}})
        emit({"method": "turn/started", "params": {"turn": {"id": turn_id}}})
        threading.Thread(target=complete_when_released, args=(turns, turn_id), daemon=True).start()
        if stay_open:
            ending.clear()
        else:
            while ending:
                complete(ending.pop())
    elif method == "turn/steer" and refuse_first:
        record(method, message["params"])
        ending.append(message["params"]["expectedTurnId"])
        if reject_fallback:
            rejecting.append(True)
        emit({"id": message["id"], "error": {"code": -32600, "message": "no active turn to steer"}})
    elif method == "turn/steer" and late_steer:
        record(method, message["params"])
        if reject_fallback:
            rejecting.append(True)
        with lock:
            complete(message["params"]["expectedTurnId"])
            emit({"id": message["id"], "error": {"code": -32600, "message": "no active turn to steer"}})
    elif method == "turn/steer":
        # Accept before recording, so a test that waits for the record knows
        # the acceptance is already ahead of any later turn/completed.
        emit({"id": message["id"], "result": {"turnId": "turn-%d" % turns}})
        record(method, message["params"])
"#,
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// A claude `--input-format stream-json` stand-in. Each user message that
/// arrives while no turn is open starts turn N, held until
/// `$ARCHDUCTOR_RELEASE_PATH.N` exists; one that arrives during a turn joins
/// it. Every message is recorded as a `["turn" | "joined", text]` line, so a
/// message merged into a live turn shows up as such.
///
/// `$ARCHDUCTOR_FAKE_CLAUDE_MIDTURN` picks what a message arriving during a
/// turn does, as real claude does one or the other depending on when it lands
/// (checked against Claude Code 2.1.300), and either way echoes every message
/// it takes in as an `isReplay` user record, as `--replay-user-messages` does:
/// - `join`: claude takes it in at the turn's next tool boundary. It is echoed
///   inside the open turn, and that turn's one `result` answers both.
/// - `queue`: no boundary is left, so it waits and becomes the next turn,
///   echoed and answered by its own `result` after the open turn's. Recorded
///   as `["queued", text]` when it arrives.
#[cfg(unix)]
fn write_fake_held_claude(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::write(
        path,
        r#"#!/usr/bin/env python3
import json
import os
import sys
import threading
import time

capture = os.environ["ARCHDUCTOR_CAPTURE_PATH"]
release = os.environ["ARCHDUCTOR_RELEASE_PATH"]
midturn = os.environ.get("ARCHDUCTOR_FAKE_CLAUDE_MIDTURN")
lock = threading.RLock()
state = {"turns": 0, "open": False, "waiting": []}

def emit(message):
    message["session_id"] = "fake-claude-session"
    with lock:
        print(json.dumps(message), flush=True)

def replay(text):
    if midturn:
        emit({"type": "user", "isReplay": True, "uuid": "replay-%s" % abs(hash(text)), "message": {"role": "user", "content": [{"type": "text", "text": text}]}})

def record(how, text):
    with open(capture, "a", encoding="utf-8") as output:
        output.write(json.dumps([how, text]) + "\n")

def start_turn(turn, text):
    if turn == 1:
        emit({"type": "system", "subtype": "init", "uuid": "init", "model": "claude-fixture"})
    replay(text)
    threading.Thread(target=complete_when_released, args=(turn,), daemon=True).start()

def complete_when_released(turn):
    while not os.path.exists("%s.%d" % (release, turn)):
        time.sleep(0.05)
    emit({"type": "assistant", "uuid": "assistant-%d" % turn, "message": {"id": "msg-%d" % turn, "role": "assistant", "content": [{"type": "text", "text": "done %d" % turn}]}})
    with lock:
        emit({"type": "result", "subtype": "success", "uuid": "result-%d" % turn, "result": "done %d" % turn, "duration_ms": 1})
        if state["waiting"]:
            state["turns"] += 1
            start_turn(state["turns"], state["waiting"].pop(0))
        else:
            state["open"] = False

for raw in sys.stdin:
    message = json.loads(raw)
    if message.get("type") != "user":
        continue
    text = message["message"]["content"][0]["text"]
    with lock:
        joined = state["open"]
        if not joined:
            state["turns"] += 1
            state["open"] = True
            record("turn", text)
            start_turn(state["turns"], text)
        elif midturn == "queue":
            record("queued", text)
            state["waiting"].append(text)
        else:
            record("joined", text)
            replay(text)
"#,
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(unix)]
fn fake_codex_path(root: &Path) -> PathBuf {
    root.join("fake-codex")
}

#[cfg(windows)]
fn fake_codex_path(root: &Path) -> PathBuf {
    root.join("fake-codex.cmd")
}

#[cfg(unix)]
fn write_fake_codex(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    fs::write(
        path,
        r#"#!/usr/bin/env python3
import json
import os
import sys

def write_rollout(message):
    home = os.environ.get("HOME")
    if not home:
        return
    cwd = message.get("params", {}).get("cwd", ".")
    rollout_dir = os.path.join(home, ".codex", "sessions", "2026", "07", "19")
    os.makedirs(rollout_dir, exist_ok=True)
    rollout_path = os.path.join(rollout_dir, "rollout-thread-test.jsonl")
    meta = {"type": "session_meta", "payload": {"session_id": "thread-test", "cwd": cwd}}
    with open(rollout_path, "w", encoding="utf-8") as output:
        output.write(json.dumps(meta) + "\n")

capture = os.environ["ARCHDUCTOR_CAPTURE_PATH"]
for raw in sys.stdin:
    message = json.loads(raw)
    method = message.get("method")
    if method == "initialize":
        print(json.dumps({"id": message["id"], "result": {}}), flush=True)
    elif method in ("thread/start", "thread/resume"):
        write_rollout(message)
        print(json.dumps({"id": message["id"], "result": {"thread": {"id": "thread-test"}}}), flush=True)
    elif method == "turn/start":
        text = message["params"]["input"][0]["text"]
        with open(capture, "a", encoding="utf-8") as output:
            output.write(json.dumps(text) + "\n")
        turn_id = "turn-test"
        print(json.dumps({"id": message["id"], "result": {"turn": {"id": turn_id}}}), flush=True)
        print(json.dumps({"method": "turn/completed", "params": {"turn": {"id": turn_id, "status": "completed"}}}), flush=True)
"#,
    )?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(windows)]
fn write_fake_codex(path: &Path) -> std::io::Result<()> {
    let script = path.with_extension("ps1");
    fs::write(
        path,
        format!(
            "@echo off\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\"\r\n",
            script.display()
        ),
    )?;
    fs::write(
        script,
        r#"
$capture = $env:ARCHDUCTOR_CAPTURE_PATH
function Write-Rollout($message) {
  $homeDir = if ($env:USERPROFILE) { $env:USERPROFILE } else { $env:HOME }
  if (-not $homeDir) { return }
  $cwd = if ($message.params -and $message.params.cwd) { $message.params.cwd } else { "." }
  $rolloutDir = Join-Path $homeDir ".codex/sessions/2026/07/19"
  New-Item -ItemType Directory -Force -Path $rolloutDir | Out-Null
  $meta = @{ type = "session_meta"; payload = @{ session_id = "thread-test"; cwd = $cwd } }
  Set-Content -Path (Join-Path $rolloutDir "rollout-thread-test.jsonl") -Encoding UTF8 -Value ($meta | ConvertTo-Json -Compress -Depth 8)
}
while (($raw = [Console]::In.ReadLine()) -ne $null) {
  $message = $raw | ConvertFrom-Json
  $method = $message.method
  if ($method -eq "initialize") {
    Write-Output (@{ id = $message.id; result = @{} } | ConvertTo-Json -Compress -Depth 8)
  } elseif ($method -eq "thread/start" -or $method -eq "thread/resume") {
    Write-Rollout $message
    Write-Output (@{ id = $message.id; result = @{ thread = @{ id = "thread-test" } } } | ConvertTo-Json -Compress -Depth 8)
  } elseif ($method -eq "turn/start") {
    $text = $message.params.input[0].text
    Add-Content -Path $capture -Encoding UTF8 -Value ($text | ConvertTo-Json -Compress)
    $turnId = "turn-test"
    Write-Output (@{ id = $message.id; result = @{ turn = @{ id = $turnId } } } | ConvertTo-Json -Compress -Depth 8)
    Write-Output (@{ method = "turn/completed"; params = @{ turn = @{ id = $turnId; status = "completed" } } } | ConvertTo-Json -Compress -Depth 8)
  }
  [Console]::Out.Flush()
}
"#,
    )
}

#[test]
fn cli_archcar_messages_renders_projected_provider_events() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let _archcar = ArchcarDaemon::start(temp.path(), &[]);

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    let db_path = app_database_path(temp.path());
    let store = WorkspaceStore::open(&db_path).unwrap();
    let thread = store
        .create_chat_thread("berlin", "codex", "Codex", None)
        .unwrap();
    store
        .append_chat_message(thread.id, "user", "Run tests", "cli")
        .unwrap();
    let provider_store = ProviderEventStore::new(&db_path);
    provider_store
        .upsert_event(&provider_event(
            thread.id,
            "assistant-1",
            ProviderEventKind::AssistantOutput,
            ProviderEventPhase::Completed,
            "agent_message",
            "Assistant",
            "<arch\nTests passed",
        ))
        .unwrap();
    provider_store
        .upsert_event(&provider_event(
            thread.id,
            "reasoning-1",
            ProviderEventKind::PlanningReasoning,
            ProviderEventPhase::Progress,
            "reasoning_summary",
            "Reasoning",
            "Checking failure output",
        ))
        .unwrap();
    provider_store
        .upsert_event(&provider_event(
            thread.id,
            "turn-1",
            ProviderEventKind::Turn,
            ProviderEventPhase::Started,
            "turn_started",
            "Turn started",
            "raw lifecycle",
        ))
        .unwrap();

    app(temp.path())
        .args(["archcar", "messages", &thread.id.to_string()])
        .assert()
        .success()
        .stdout(contains("You\nRun tests\n\n"))
        .stdout(contains("Assistant\nTests passed\n\n"))
        .stdout(predicates::str::contains("<arch").not())
        .stdout(contains("Reasoning\nChecking failure output\n\n"))
        .stdout(predicates::str::contains("turn_started").not())
        .stdout(predicates::str::contains("raw lifecycle").not());
}

#[test]
fn cli_archcar_messages_hides_mcp_startup_status_provider_event() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let _archcar = ArchcarDaemon::start(temp.path(), &[]);

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    let db_path = app_database_path(temp.path());
    let store = WorkspaceStore::open(&db_path).unwrap();
    let thread = store
        .create_chat_thread("berlin", "codex", "Codex", None)
        .unwrap();
    let provider_store = ProviderEventStore::new(&db_path);
    provider_store
        .upsert_event(&provider_event(
            thread.id,
            "mcp-startup-status",
            ProviderEventKind::Mcp,
            ProviderEventPhase::Progress,
            "mcpServer/startupStatus/updated",
            "MCP loading",
            "",
        ))
        .unwrap();
    provider_store
        .upsert_event(&provider_event(
            thread.id,
            "mcp-startup-status",
            ProviderEventKind::Mcp,
            ProviderEventPhase::Completed,
            "mcpServer/startupStatus/updated",
            "MCP loaded",
            "github: ready",
        ))
        .unwrap();

    app(temp.path())
        .args(["archcar", "messages", &thread.id.to_string()])
        .assert()
        .success()
        .stdout(predicates::str::contains("MCP loaded").not())
        .stdout(predicates::str::contains("github: ready").not())
        .stdout(predicates::str::contains("MCP loading").not())
        .stdout(predicates::str::contains("mcpServer/startupStatus/updated").not());
}

#[test]
fn cli_archcar_messages_renders_claude_projected_provider_events() {
    let temp = tempfile::tempdir().unwrap();
    let repo_path = init_repo(temp.path().join("demo"));
    let workspace_parent = temp.path().join("workspaces/demo");
    let _archcar = ArchcarDaemon::start(temp.path(), &[]);

    app(temp.path())
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app(temp.path())
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();

    let db_path = app_database_path(temp.path());
    let store = WorkspaceStore::open(&db_path).unwrap();
    let thread = store
        .create_chat_thread("berlin", "claude", "Claude", None)
        .unwrap();
    let provider_store = ProviderEventStore::new(&db_path);
    let mut assistant_event = provider_event(
        thread.id,
        "assistant-1",
        ProviderEventKind::AssistantOutput,
        ProviderEventPhase::Completed,
        "assistant_message",
        "Assistant",
        "Claude answer",
    );
    assistant_event.provider = "claude".to_owned();
    provider_store.upsert_event(&assistant_event).unwrap();
    let mut tool_event = provider_event(
        thread.id,
        "tool-1",
        ProviderEventKind::Tool,
        ProviderEventPhase::Completed,
        "tool_result",
        "Tool",
        "Read file",
    );
    tool_event.provider = "claude".to_owned();
    provider_store.upsert_event(&tool_event).unwrap();

    app(temp.path())
        .args(["archcar", "messages", &thread.id.to_string()])
        .assert()
        .success()
        .stdout(contains("Assistant\nClaude answer\n\n"))
        .stdout(contains("Tool\nRead file\n\n"))
        .stdout(predicates::str::contains("\"method\"").not());
}

#[test]
fn claude_thread_session_send_help_exposes_thread_targeting() {
    let temp = tempfile::tempdir().unwrap();
    app(temp.path())
        .args(["session", "send", "--help"])
        .assert()
        .success()
        .stdout(contains("--thread-id"))
        .stdout(contains("claude"));
}

#[test]
fn claude_hook_hidden_command_prints_single_json_object() {
    let temp = tempfile::tempdir().unwrap();
    let output = app(temp.path())
        .args(["--archcar-claude-hook", "42"])
        .write_stdin(
            json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "Bash",
                "tool_input": {"command": "cargo test"}
            })
            .to_string(),
        )
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let stdout = String::from_utf8(output).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();

    assert_eq!(parsed, json!({}));
    assert_eq!(stdout.trim_end_matches('\n').lines().count(), 1);
}

// A root this long pushes `<root>/xdg/state/archductor/archcar.sock` past the
// unix socket path limit, so the endpoint falls back to `$XDG_RUNTIME_DIR`.
// That fallback must never be the operator's own runtime dir. It cannot be
// asserted to land inside the root: `xdg/runtime/archcar-<hash>.sock` is a
// longer suffix than `xdg/state/archductor/archcar.sock`, so any root that
// overflows the direct path overflows the runtime candidate too, and the
// endpoint falls through to a hashed temp-dir path instead.
#[cfg(unix)]
#[test]
fn archcar_endpoint_stays_out_of_operator_runtime_dir_for_a_long_test_root() {
    let operator_runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("x".repeat(120));
    fs::create_dir_all(&root).unwrap();
    let endpoint = archcar_endpoint_path(&root);

    if let Some(operator_dir) = &operator_runtime_dir {
        assert!(
            !endpoint.starts_with(operator_dir),
            "archcar endpoint {} leaked into the operator's real XDG_RUNTIME_DIR {}",
            endpoint.display(),
            operator_dir.display()
        );
    }
}

#[test]
fn provider_interactions_help_lists_cli_actions() {
    let temp = tempfile::tempdir().unwrap();
    app(temp.path())
        .args(["archcar", "interactions", "--help"])
        .assert()
        .success()
        .stdout(contains("list"))
        .stdout(contains("allow"))
        .stdout(contains("deny"))
        .stdout(contains("answer"));
}

#[test]
fn harness_capabilities_gate_goals_to_codex_descriptor() {
    let codex = managed_harness_for_kind(SessionKind::CODEX).unwrap();
    let claude = managed_harness_for_kind(SessionKind::CLAUDE).unwrap();

    assert_eq!(
        codex.descriptor().optional(HarnessCapability::Goals),
        SupportMode::Native
    );
    assert!(matches!(
        claude.descriptor().optional(HarnessCapability::Goals),
        SupportMode::Unsupported { reason } if !reason.is_empty()
    ));
    // Session controls are an extended feature now, so support is a per-provider
    // declaration rather than a baseline guarantee — Claude reaches it by
    // restarting, Codex natively, and both count as supported.
    for harness in [codex, claude] {
        assert!(harness
            .descriptor()
            .supports(HarnessFeature::SessionControls));
    }
}

#[test]
fn archcar_daemon_guard_stops_its_daemon_when_a_test_panics() {
    let temp = tempfile::tempdir().unwrap();
    let daemon = ArchcarDaemon::start(temp.path(), &[]);
    let endpoint = archcar_endpoint_path(temp.path());
    assert!(archcar_endpoint_accepts(&endpoint));

    let started = Instant::now();
    let failed_test = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _daemon = daemon;
        panic!("simulated failing assertion");
    }));

    assert!(failed_test.is_err());
    assert!(
        started.elapsed() < ARCHCAR_DAEMON_STOP_GRACE + Duration::from_secs(5),
        "stopping the daemon took {:?}",
        started.elapsed()
    );
    assert!(!archcar_endpoint_accepts(&endpoint));
    assert!(
        !endpoint.exists(),
        "socket file {} was not unlinked after a panic killed its daemon",
        endpoint.display()
    );
}

fn app(root: &Path) -> AssertCommand {
    let mut command = AssertCommand::cargo_bin("archductor").unwrap();
    for name in developer_archcar_env() {
        command.env_remove(name);
    }
    command.envs(app_env(root)).env(
        // A CLI that finds no daemon spawns one and abandons it, leaking a
        // `--archcar-serve` process per test run. Point that fallback at a
        // binary that exits at once, so a test that needs the daemon fails
        // loudly unless it starts one through `ArchcarDaemon`.
        "ARCHDUCTOR_ARCHCAR_BIN",
        "/bin/false",
    );
    command
}

/// Set inside a developer's own Archductor session; a test must never reach
/// that session's daemon or bind its remote listener.
fn developer_archcar_env() -> Vec<&'static str> {
    let mut names = vec![remote::LISTEN_ENV, remote::REMOTE_ENV, remote::TOKEN_ENV];
    #[cfg(unix)]
    names.extend([handoff::LOCAL_FD_ENV, handoff::REMOTE_FD_ENV]);
    names
}

fn app_env(root: &Path) -> [(&'static str, PathBuf); 8] {
    [
        ("XDG_CONFIG_HOME", root.join("xdg/config")),
        ("XDG_DATA_HOME", root.join("xdg/data")),
        ("XDG_STATE_HOME", root.join("xdg/state")),
        ("XDG_CACHE_HOME", root.join("xdg/cache")),
        ("XDG_RUNTIME_DIR", root.join("xdg/runtime")),
        // The endpoint's next fallback is `env::temp_dir()`, i.e. `$TMPDIR`.
        ("TMPDIR", root.join("xdg/tmp")),
        ("APPDATA", root.join("xdg/config")),
        ("LOCALAPPDATA", root.join("xdg/data")),
    ]
}

/// The endpoint falls back to `$XDG_RUNTIME_DIR`, then `$TMPDIR`; whichever of
/// them `app_env` stops pinning is inherited from the operator, so a daemon a
/// test starts can land in (or collide with) the operator's own runtime dir.
/// Checked on the array itself, so it fails on any host, whatever its env.
#[test]
fn app_env_pins_xdg_runtime_dir_and_tmpdir_under_the_test_root() {
    let root = Path::new("/archductor-test-root");
    let env = app_env(root);
    for key in ["XDG_RUNTIME_DIR", "TMPDIR"] {
        let (_, value) = env
            .iter()
            .find(|(name, _)| *name == key)
            .unwrap_or_else(|| panic!("app_env no longer pins {key}; tests inherit the host's"));
        assert!(
            value.starts_with(root),
            "app_env pins {key} to {}, outside the test root {}",
            value.display(),
            root.display()
        );
    }
}

/// The archcar daemon a test talks to, owned by the test so it cannot outlive
/// it. Dropping the guard (also while a failed assertion unwinds) stops the
/// exact child this guard spawned; it never looks processes up by name or
/// argv, so no other daemon on the machine can be touched. It then removes
/// the socket file at the endpoint it waited on: under a long test root that
/// endpoint lands in a `/tmp/archductor` shared by every run on the box, and
/// a daemon killed before its own exit cleanup would leave the file there.
struct ArchcarDaemon {
    child: Child,
    endpoint: PathBuf,
}

const ARCHCAR_DAEMON_READY_TIMEOUT: Duration = Duration::from_secs(10);
const ARCHCAR_DAEMON_STOP_GRACE: Duration = Duration::from_secs(5);

impl ArchcarDaemon {
    /// Starts `archductor --archcar-serve` on the test's own state dir, with
    /// the same environment `app(root)` gives the CLI plus `extra_env` (which
    /// providers the daemon launches inherit), and waits until it accepts
    /// connections.
    fn start(root: &Path, extra_env: &[(&str, &Path)]) -> Self {
        // Resolved before the spawn: it runs the CLI, and a panic there must
        // not leave a child no guard owns yet.
        let endpoint = archcar_endpoint_path(root);
        let mut command = Command::new(env!("CARGO_BIN_EXE_archductor"));
        for name in developer_archcar_env() {
            command.env_remove(name);
        }
        let child = command
            .arg("--archcar-serve")
            .envs(app_env(root))
            .envs(extra_env.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn archcar daemon");
        // Guard first: a readiness panic below must still stop the child.
        let mut daemon = Self { child, endpoint };
        let deadline = Instant::now() + ARCHCAR_DAEMON_READY_TIMEOUT;
        while !archcar_endpoint_accepts(&daemon.endpoint) {
            if let Some(status) = daemon.child.try_wait().expect("poll archcar daemon") {
                panic!("archcar daemon exited before it was ready: {status}");
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for archcar daemon at {}",
                daemon.endpoint.display()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        daemon
    }

    fn stop_child(&mut self) {
        // Once `try_wait` has reaped the child (here, or in `start` before a
        // readiness panic) its pid may already belong to another process, so
        // signal nothing. While it reports the child still running, only this
        // process can reap it, so the pid stays ours until the signal lands.
        match self.child.try_wait() {
            Ok(None) => {}
            Ok(Some(_)) | Err(_) => return,
        }
        #[cfg(unix)]
        {
            let _ = Command::new("kill")
                .args(["-TERM", &self.child.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            // Bounded: a daemon stuck in shutdown is killed, never waited on.
            let deadline = Instant::now() + ARCHCAR_DAEMON_STOP_GRACE;
            while Instant::now() < deadline {
                match self.child.try_wait() {
                    Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    Ok(Some(_)) | Err(_) => return,
                }
            }
        }
        // `Child::kill` is a no-op on a child std has already reaped.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for ArchcarDaemon {
    fn drop(&mut self) {
        self.stop_child();
        // Whichever way the child stopped. A daemon that exits cleanly already
        // removed this file; one that was killed, or never got as far as
        // binding, did not. Only ever this guard's own path, so no other
        // daemon's socket (the operator's included) can be touched.
        let _ = std::fs::remove_file(&self.endpoint);
    }
}

/// The endpoint a daemon started with `app_env(root)` binds. Resolved by the
/// CLI under that same environment: under a long root the endpoint falls back
/// to `$XDG_RUNTIME_DIR`/`$TMPDIR`, which this test process does not share.
fn archcar_endpoint_path(root: &Path) -> PathBuf {
    let output = app(root)
        .args(["remote", "status"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    local_daemon_endpoint(&String::from_utf8(output).unwrap())
}

/// Parses the `local daemon (<endpoint>)` line `remote status` prints.
fn local_daemon_endpoint(stdout: &str) -> PathBuf {
    let line = stdout
        .lines()
        .find(|line| line.contains("local daemon ("))
        .unwrap_or_else(|| panic!("no local daemon line in:\n{stdout}"));
    line.split_once('(')
        .and_then(|(_, rest)| rest.rsplit_once(')'))
        .map(|(path, _)| PathBuf::from(path))
        .unwrap()
}

#[cfg(unix)]
fn archcar_endpoint_accepts(endpoint: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(endpoint).is_ok()
}

#[cfg(not(unix))]
fn archcar_endpoint_accepts(endpoint: &Path) -> bool {
    endpoint.exists()
}

fn app_with_home(root: &Path, home: &Path) -> AssertCommand {
    let mut command = app(root);
    command.env("HOME", home).env("USERPROFILE", home);
    command
}

/// Waits until the codex session loop has read `turn/started` for `turn_id`.
/// The session reports busy as soon as the turn is written, but an
/// `--immediate` send is only steered once the loop knows the turn; one sent
/// before that starts a turn of its own. The loop records each codex message
/// before acting on it, and acts on it before taking the next send.
fn wait_for_codex_turn_started(root: &Path, turn_id: &str) {
    let provider_store = ProviderEventStore::new(app_database_path(root));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let started = provider_store
            .list_for_chat_thread(1)
            .unwrap_or_default()
            .iter()
            .any(|event| {
                event.raw_json["method"] == "turn/started"
                    && event.raw_json["params"]["turn"]["id"] == turn_id
            });
        if started {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "codex never reported {turn_id} started"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn app_database_path(root: &Path) -> PathBuf {
    root.join("xdg/data/archductor/archductor.db")
}

fn provider_event(
    thread_id: i64,
    item_id: &str,
    kind: ProviderEventKind,
    phase: ProviderEventPhase,
    subtype: &str,
    title: &str,
    body: &str,
) -> ProviderEventDraft {
    ProviderEventDraft {
        provider: "codex".to_owned(),
        provider_event_id: Some(format!("evt-{item_id}")),
        provider_item_id: Some(item_id.to_owned()),
        provider_thread_id: Some("thread-1".to_owned()),
        provider_turn_id: Some("turn-1".to_owned()),
        parent_provider_item_id: None,
        parent_provider_thread_id: None,
        workspace_id: None,
        chat_thread_id: Some(thread_id),
        process_id: None,
        phase,
        kind,
        provider_subtype: Some(subtype.to_owned()),
        provider_sequence: Some(1),
        occurred_at_ms: 42,
        normalized_payload: json!({"title": title, "body": body}),
        raw_json: json!({"method": subtype, "params": {"body": body}}),
        schema_version: 1,
        adapter_version: "test".to_owned(),
    }
}

fn init_repo(path: PathBuf) -> PathBuf {
    fs::create_dir(&path).unwrap();
    Command::new("git")
        .args(["init", "--initial-branch", "main"])
        .arg(&path)
        .status()
        .unwrap();
    fs::write(path.join("README.md"), "demo\n").unwrap();
    Command::new("git")
        .arg("-C")
        .arg(&path)
        .args(["add", "."])
        .status()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(&path)
        .args([
            "-c",
            "user.name=Archductor",
            "-c",
            "user.email=archductor@example.test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-m",
            "initial",
        ])
        .status()
        .unwrap();
    path
}

/// What a stand-in agent wrote down: how a message came, and what it says.
fn received(line: &str) -> (String, String) {
    let (how, text) = serde_json::from_str(line).unwrap();
    (how, without_sender(text))
}

/// Tests may run with or without a terminal, and a message sent without one
/// says that its sender is unknown.
fn without_sender(text: String) -> String {
    archductor_core::message_sender::split(&text).1.to_owned()
}

fn wait_for_session_log(root: &Path) {
    wait_for_session_log_contains(root, "berlin", "cli-session:berlin:");
}

fn wait_for_session_log_contains(root: &Path, workspace: &str, needle: &str) {
    let log_dir = root.join("xdg/state/archductor/logs").join(workspace);
    for _ in 0..100 {
        if fs::read_dir(&log_dir)
            .ok()
            .into_iter()
            .flat_map(|entries| entries.flatten())
            .any(|entry| {
                fs::read_to_string(entry.path())
                    .map(|contents| contents.contains(needle))
                    .unwrap_or(false)
            })
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("timed out waiting for session log in {}", log_dir.display());
}

/// How long [`wait_for_file_lines_through_stalls`] waits for an input.
///
/// After a turn's `result`, a queued input reaches the fake provider's file
/// only after four SQLite writes, one after another: the result's provider
/// event (`append_runtime_provider_event`, core `archcar/session.rs:1010`), the
/// turn's terminal mark (`session.rs:1126`), the queue claim on the event pump
/// (`archcar/server.rs:6554`), and the input's own enqueue (`session.rs:4007`).
/// Each may wait up to the daemon's `SQLITE_BUSY_TIMEOUT` (15s,
/// `crates/core/src/storage.rs:8`) for another connection's lock. The old 15s
/// budget left room for one such wait and nothing else.
///
/// One lock hold blocks every write waiting on it at once, so it costs one
/// wait, not four. With the store's write lock held for 14.9s from a second
/// connection across turn 2's `result`, the third input landed 15.1-15.2s
/// after the lock was taken (3 runs, after #552). Four full waits stack only
/// if each write meets a hold of its own. 60s is that ceiling: four writes
/// that each wait out the full timeout and still succeed. It covers the
/// single-hold case four times over.
///
/// The metadata and summary refresh no longer sits on the event pump ahead of
/// the claim. Since #552 a TurnCompleted claims the input inline
/// (`server.rs:7319`) and hands the refresh to a thread of its own
/// (`maintain_context_in_background`, :7325 and :7224, through
/// `run_off_the_event_pump`, :7209). That runs in place only in core's own unit
/// tests, never in the daemon these tests spawn. The refresh's writes (the
/// metadata cursor, `server.rs:5673`, and the summary,
/// `workspace_intel.rs:1245`) now run beside the chain, so they can be among
/// the locks it waits on. That has not been measured.
///
/// The CI failure on 211d40b2 had nothing in 15s while the runner stayed
/// healthy: the next test ran normally. That is a stall confined to one
/// daemon, as a lock wait is. A passing wait returns as soon as the line
/// lands, so only a genuinely missing input pays for the bound.
const PROVIDER_INPUT_WAIT: Duration = Duration::from_secs(60);

/// Waits for the fake provider to have recorded `expected` inputs in `path`.
///
/// Every provider input reaches that file through several hops — the daemon's
/// session loop, SQLite writes that fsync, the provider's stdin — so the wait
/// covers stalls, not only the ordinary case: the `test-handoff-delay` seams
/// stall each handoff on purpose, and disk contention (a compile running beside
/// the suite) stalls the fsyncs for seconds. See [`PROVIDER_INPUT_WAIT`] for the
/// bound. A missing input still fails the test, and the failure says what did
/// land and what the daemon still holds queued, so a lost input reads
/// differently from a slow one.
fn wait_for_file_lines_through_stalls(path: &Path, expected: usize) {
    let started = Instant::now();
    while started.elapsed() < PROVIDER_INPUT_WAIT {
        if fs::read_to_string(path)
            .map(|contents| contents.lines().count() >= expected)
            .unwrap_or(false)
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let landed = fs::read_to_string(path).unwrap_or_default();
    panic!(
        "timed out after {:?} waiting for {expected} line(s) in {}\nlanded ({}):\n{landed}still queued in the daemon: {}",
        started.elapsed(),
        path.display(),
        landed.lines().count(),
        path.parent()
            .map_or_else(|| "unknown".to_owned(), daemon_queued_inputs),
    );
}

/// The inputs still on the daemon's chat queues under `root`, for a timeout
/// message.
fn daemon_queued_inputs(root: &Path) -> String {
    let store = match WorkspaceStore::open(app_database_path(root)) {
        Ok(store) => store,
        Err(err) => return format!("store unreadable: {err:#}"),
    };
    let queued = store.list_queued_chat_thread_ids().and_then(|thread_ids| {
        thread_ids
            .into_iter()
            .map(|thread_id| store.list_queued_chat_inputs(thread_id))
            .collect::<anyhow::Result<Vec<_>>>()
    });
    match queued {
        Ok(queues) => format!(
            "{:?}",
            queues
                .iter()
                .flatten()
                .map(|input| (input.thread_id, input.input.as_str()))
                .collect::<Vec<_>>()
        ),
        Err(err) => format!("queue unreadable: {err:#}"),
    }
}

/// `repo add` the `demo` repo under `root` and `workspace create berlin` in
/// it, pointing the workspace's provider binary at `provider` through the
/// `.archductor/settings.local.toml` key `settings_key`.
fn create_berlin_workspace(
    app: &dyn Fn() -> AssertCommand,
    root: &Path,
    settings_key: &str,
    provider: &Path,
) {
    let repo_path = root.join("demo");
    let workspace_parent = root.join("workspaces/demo");
    app()
        .args([
            "repo",
            "add",
            repo_path.to_str().unwrap(),
            "--name",
            "demo",
            "--default-branch",
            "main",
            "--workspace-parent",
            workspace_parent.to_str().unwrap(),
        ])
        .assert()
        .success();
    app()
        .args([
            "workspace",
            "create",
            "demo",
            "--name",
            "berlin",
            "--branch",
            "lc/berlin",
            "--base",
            "main",
        ])
        .assert()
        .success();
    fs::write(
        repo_path.join(".archductor/settings.local.toml"),
        format!("{settings_key} = {:?}\n", provider.to_string_lossy()),
    )
    .unwrap();
}

/// Waits until `workspace` has a session whose id differs from
/// `failed_session` -- the replacement session row has been inserted --
/// polling the store directly so the probe adds no daemon round trip. The
/// insert happens asynchronously on the daemon's session-replacement path, so
/// this must be a bounded poll rather than a single read taken right after
/// the provider confirms delivery.
fn wait_for_fresh_session(root: &Path, workspace: &str, failed_session: i64) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let sessions = WorkspaceStore::open(app_database_path(root))
            .unwrap()
            .list_sessions(workspace)
            .unwrap();
        if sessions.iter().any(|session| session.id != failed_session) {
            return;
        }
        assert!(Instant::now() < deadline, "a fresh session took over");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Kills `berlin`'s session through the daemon and waits for it to exit.
fn kill_berlin_session(app: &dyn Fn() -> AssertCommand, root: &Path) {
    let store = WorkspaceStore::open(app_database_path(root)).unwrap();
    let session_id = store.list_sessions("berlin").unwrap()[0].id;
    app()
        .args(["archcar", "kill", &session_id.to_string()])
        .assert()
        .success();
    wait_for_session_exit(root, session_id);
}

/// Waits until the chat queue of `workspace`'s session is empty -- the daemon
/// has claimed whatever was queued -- polling the store directly so the probe
/// adds no daemon round trip.
fn wait_for_empty_chat_queue(root: &Path, workspace: &str) {
    let store = WorkspaceStore::open(app_database_path(root)).unwrap();
    let thread_id = store.list_sessions(workspace).unwrap()[0]
        .chat_thread_id
        .expect("the session records its chat thread");
    let deadline = Instant::now() + Duration::from_secs(15);
    while !store.list_queued_chat_inputs(thread_id).unwrap().is_empty() {
        assert!(
            Instant::now() < deadline,
            "the daemon never claimed the queued input"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Subscribes to the daemon's event broadcast over its local socket and
/// returns once the daemon has the subscriber registered. Events arrive as
/// their JSON payloads. Needs a running session: the proof of registration is
/// the `session_started` the daemon replays for it, which it sends under the
/// same lock as it registers the subscriber, and every later broadcast takes
/// that lock too. Returning before that proof would let an event broadcast in
/// between go to every subscriber but this one.
#[cfg(unix)]
fn subscribe_to_archcar_events(root: &Path) -> std::sync::mpsc::Receiver<serde_json::Value> {
    use std::io::{BufRead, BufReader, Write};

    let mut stream = std::os::unix::net::UnixStream::connect(archcar_endpoint_path(root)).unwrap();
    let request = json!({
        "id": "test-subscribe",
        "payload": archductor_core::archcar::protocol::ArchcarRequest::Subscribe,
    });
    writeln!(stream, "{request}").unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            let Ok(mut envelope) = serde_json::from_str::<serde_json::Value>(&line) else {
                continue;
            };
            if tx.send(envelope["payload"].take()).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(remaining) {
            Ok(event) if event["type"] == "session_started" && event["replayed"] == true => {
                return rx;
            }
            Ok(_) => {}
            Err(err) => panic!("the daemon never confirmed the event subscription: {err}"),
        }
    }
}

/// Waits for the daemon to broadcast an event of type `event_type`. The
/// daemon broadcasts a session event only after it has handled it.
#[cfg(unix)]
fn wait_for_archcar_event(events: &std::sync::mpsc::Receiver<serde_json::Value>, event_type: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(remaining) {
            Ok(event) if event["type"] == event_type => return,
            Ok(_) => {}
            Err(err) => panic!("no {event_type} event from the daemon: {err}"),
        }
    }
}

/// Polls `archcar status <session>` until the daemon reports it ready.
fn wait_for_archcar_ready(app: &dyn Fn() -> AssertCommand, session_id: i64) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let output = app()
            .args(["archcar", "status", &session_id.to_string()])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if stdout.contains("ready=true") {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "session {session_id} never became ready: {stdout}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Polls `status <workspace> --json` until the first session reports `want`,
/// and returns that report. Any state other than `want` or `pending` fails at
/// once, and so does still reading `pending` after 5s.
fn wait_for_session_state(
    app: &dyn Fn() -> AssertCommand,
    workspace: &str,
    want: &str,
    pending: &str,
) -> serde_json::Value {
    let deadline = Instant::now() + Duration::from_millis(5000);
    loop {
        let output = app()
            .args(["status", workspace, "--json"])
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        let status: serde_json::Value = serde_json::from_slice(&output).unwrap();
        let state = &status["workspaces"][0]["sessions"][0]["state"];
        if state == want {
            return status;
        }
        assert_eq!(state, pending, "unexpected session state: {status}");
        assert!(
            Instant::now() < deadline,
            "session never reported {want}, still {pending}: {status}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_for_running_session(root: &Path, workspace: &str) -> i64 {
    for _ in 0..100 {
        if let Some(session) = WorkspaceStore::open(app_database_path(root))
            .ok()
            .and_then(|store| store.list_sessions(workspace).ok())
            .into_iter()
            .flatten()
            .find(|session| session.status == archductor_core::workspace::ProcessStatus::Running)
        {
            return session.id;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("timed out waiting for running session in workspace {workspace}");
}

fn wait_for_archcar_screen_contains(root: &Path, session_id: i64, needle: &str) {
    for _ in 0..100 {
        let output = app(root)
            .args(["archcar", "screen", &session_id.to_string()])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if output.status.success() && stdout.contains(needle) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("timed out waiting for session {session_id} screen to contain {needle:?}");
}

fn wait_for_visible_user_messages(
    root: &Path,
    thread_id: i64,
    expected: &[&str],
) -> Vec<archductor_core::workspace::ChatMessageRecord> {
    for _ in 0..100 {
        let visible_messages = WorkspaceStore::open(app_database_path(root))
            .and_then(|store| store.list_chat_messages(thread_id))
            .unwrap_or_default();
        let visible_user_messages = visible_messages
            .iter()
            .filter(|message| message.role == "user")
            .map(|message| message.content.as_str())
            .collect::<Vec<_>>();
        if visible_user_messages == expected {
            return visible_messages;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("timed out waiting for visible user messages {expected:?}");
}

fn wait_for_session_exit(root: &Path, session_id: i64) {
    for _ in 0..300 {
        if WorkspaceStore::open(app_database_path(root))
            .and_then(|store| store.get_process_record(session_id))
            .map(|process| process.status != archductor_core::workspace::ProcessStatus::Running)
            .unwrap_or(false)
        {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("timed out waiting for session {session_id} to exit");
}
