//! The window chrome and the operating-system actions, run through the real
//! app against a fake daemon and a scripted host.

use std::path::{Path, PathBuf};

use rune::{FileDialogKind, Shell};

use super::editors::Editor;
use super::host::HostCall;
use super::links::FileLink;
use super::open::{self, LocalAction, Opener, PathKind};
use super::window::{self, FolderChoice};
use super::{Platform, github};
use crate::daemon::DaemonId;
use crate::strings;
use crate::testing::{FakeDaemon, Harness, fixtures};

const REMOTE: &str = "studio.local:7420";

fn on(platform: Platform) -> Harness {
    let mut app = Harness::new();
    app.change(|state| state.os.platform = platform);
    app
}

fn remote() -> Harness {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.set_identity(DaemonId::Saved(REMOTE.to_owned()));
    Harness::builder().daemon(daemon).start()
}

fn notice(app: &Harness) -> String {
    app.state().shell.notice.clone().unwrap_or_default()
}

// ---- Window chrome ----

#[test]
fn drawn_caption_buttons_are_named_buttons() {
    for platform in [Platform::Windows, Platform::Linux] {
        let app = on(platform);
        let tree = app.dump_tree("window-chrome-drawn");
        let group = tree.find("window-controls").unwrap();
        assert_eq!(group.name.as_deref(), Some(strings::window::CONTROLS));
        let expected = [
            ("window-minimize", strings::window::MINIMIZE),
            ("window-maximize", strings::window::MAXIMIZE),
            ("window-close", strings::window::CLOSE),
        ];
        for (key, name) in expected {
            let button = group
                .find(key)
                .unwrap_or_else(|| panic!("{key} on {platform:?}"));
            assert_eq!(button.role, "button", "{key}");
            assert_eq!(button.name.as_deref(), Some(name), "{key}");
            assert!(
                button.can("click") && button.can("focus"),
                "{key}: {button:?}"
            );
        }
        app.assert_accessible();
    }
}

#[test]
fn the_maximize_button_says_restore_once_maximized() {
    let mut app = on(Platform::Windows);
    let name = |app: &Harness| app.tree().find("window-maximize").unwrap().name.clone();
    assert_eq!(name(&app).as_deref(), Some(strings::window::MAXIMIZE));

    app.runtime().set_maximized(true);
    app.settle();
    assert_eq!(name(&app).as_deref(), Some(strings::window::RESTORE));
    app.assert_accessible();

    app.runtime().set_maximized(false);
    app.settle();
    assert_eq!(name(&app).as_deref(), Some(strings::window::MAXIMIZE));
}

#[test]
fn macos_keeps_its_own_window_buttons() {
    let app = on(Platform::MacOs);
    assert!(!app.has("window-controls"));
    assert!(!app.has("window-close"));
    app.dump_tree("window-chrome-macos");
    app.assert_accessible();
}

#[test]
fn caption_buttons_act_on_the_window() {
    let mut app = on(Platform::Linux);
    app.click("window-minimize");
    app.click("window-maximize");
    assert!(
        app.runtime().take_toggle_maximized(),
        "maximize was asked for"
    );
    app.click("window-close");
    assert_eq!(app.runtime().take_shell_request(), Some(Shell::Close));
    let log = app.state().os.log.entries().concat();
    for action in [
        "[window] Minimize",
        "[window] ToggleMaximize",
        "[window] Close",
    ] {
        assert!(log.contains(action), "{action} missing from {log}");
    }
}

#[test]
fn the_title_bar_is_drawn_for_each_platform() {
    for (platform, name) in [(Platform::MacOs, "macos"), (Platform::Windows, "drawn")] {
        for dark in [true, false] {
            let builder = Harness::builder();
            let builder = if dark { builder } else { builder.light() };
            let mut app = builder.start();
            app.change(|state| state.os.platform = platform);
            let mode = if dark { "dark" } else { "light" };
            app.snapshot(&format!("window-chrome-{name}-{mode}"));
        }
    }
    let mut app = on(Platform::Windows);
    app.runtime().set_maximized(true);
    app.snapshot("window-chrome-drawn-maximized-dark");
}

#[test]
fn coming_back_to_the_window_re_reads_the_inventory() {
    let mut app = Harness::new();
    let reads = |app: &Harness| app.daemon.requests().len();
    let before = reads(&app);
    app.change(|state| window::focus_changed(state, false));
    assert!(!app.state().os.window_focused);
    assert_eq!(reads(&app), before, "losing focus reads nothing");
    app.change(|state| window::focus_changed(state, true));
    assert!(app.state().os.window_focused);
    assert!(reads(&app) > before, "gaining focus re-reads");
    let after = reads(&app);
    app.change(|state| window::focus_changed(state, true));
    assert_eq!(reads(&app), after, "a repeated event does nothing");
}

// ---- Local-only actions ----

#[test]
fn open_menus_name_the_platform_file_manager() {
    let labels = |platform, kind| -> Vec<String> {
        let app = on(platform);
        let entries = open::entries(app.state(), kind);
        assert!(
            entries
                .iter()
                .all(|entry| entry.availability.is_available())
        );
        entries.into_iter().map(|entry| entry.label).collect()
    };
    assert_eq!(
        labels(Platform::MacOs, PathKind::Folder),
        ["Open in Finder", "Open in Cursor", "Open in VS Code"]
    );
    assert_eq!(
        labels(Platform::Windows, PathKind::File),
        [
            "Open in default app",
            "Show in File Explorer",
            "Open in Cursor",
            "Open in VS Code"
        ]
    );
    assert_eq!(
        labels(Platform::Linux, PathKind::Folder)
            .first()
            .map(String::as_str),
        Some("Open in file manager")
    );
}

#[test]
fn local_actions_are_disabled_and_explained_on_a_remote_machine() {
    let app = remote();
    for kind in [PathKind::Folder, PathKind::File] {
        for entry in open::entries(app.state(), kind) {
            let reason = entry.availability.reason().unwrap_or_else(|| {
                panic!("{} should be unavailable on a remote machine", entry.label)
            });
            assert!(reason.contains(REMOTE), "{reason}");
            assert!(reason.contains("this computer"), "{reason}");
        }
    }
    let listing = open::availability(app.state(), LocalAction::ListGithubWork);
    assert!(
        listing
            .reason()
            .is_some_and(|reason| reason.contains("GitHub"))
    );
}

#[test]
fn local_actions_do_nothing_but_explain_on_a_remote_machine() {
    let mut app = remote();
    let folder = PathBuf::from("/work/tokyo");
    app.change(|state| state.os.host.create(Path::new("/work/tokyo")));
    for opener in [
        Opener::FileManager,
        Opener::DefaultApp,
        Opener::Reveal,
        Opener::Editor(Editor::Cursor),
    ] {
        let path = folder.clone();
        app.change(|state| {
            state.shell.notice = None;
            open::open_path(state, path, opener);
        });
        assert!(
            notice(&app).contains(REMOTE),
            "{opener:?}: {}",
            notice(&app)
        );
    }
    assert_eq!(app.state().os.host.calls(), [], "nothing reached the host");
}

#[test]
fn paths_open_in_the_file_manager_the_default_app_and_editors() {
    let mut app = Harness::new();
    let folder = PathBuf::from("/work/tokyo");
    let file = folder.join("src/main.rs");
    app.change(|state| {
        state.os.host.create(Path::new("/work/tokyo"));
        state.os.host.create(Path::new("/work/tokyo/src/main.rs"));
        state.os.host.install("code");
    });
    let (a, b, c, d) = (folder.clone(), file.clone(), file.clone(), folder.clone());
    app.change(|state| {
        open::open_path(state, a, Opener::FileManager);
        open::open_path(state, b, Opener::DefaultApp);
        open::open_path(state, c, Opener::Reveal);
        open::open_path(state, d, Opener::Editor(Editor::VsCode));
    });
    assert_eq!(app.state().shell.notice, None);
    let calls = app.state().os.host.calls();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert_eq!(calls.first(), Some(&HostCall::OpenPath(folder)));
    assert_eq!(calls.get(1), Some(&HostCall::OpenPath(file.clone())));
    assert_eq!(calls.get(2), Some(&HostCall::RevealPath(file)));
    assert!(
        matches!(calls.get(3), Some(HostCall::Launch(launch)) if launch.program == "code"),
        "{calls:?}"
    );
}

#[test]
fn failures_say_what_to_do() {
    let mut app = on(Platform::Linux);
    app.change(|state| {
        state.os.host.create(Path::new("/work/tokyo"));
        open::open_path(state, "/work/tokyo".into(), Opener::Editor(Editor::Cursor));
    });
    let missing_editor = notice(&app);
    assert!(
        missing_editor.starts_with("Cursor was not found."),
        "{missing_editor}"
    );
    assert!(missing_editor.contains("`cursor`"), "{missing_editor}");
    assert!(!missing_editor.contains("ENOENT"));

    app.change(|state| open::open_path(state, "/work/gone".into(), Opener::FileManager));
    assert_eq!(
        notice(&app),
        "/work/gone is no longer there, so it was not opened."
    );
    let log = app.state().os.log.entries().concat();
    assert!(
        log.contains("[error] /work/gone is no longer there"),
        "{log}"
    );
}

// ---- Links ----

#[test]
fn web_links_go_to_the_browser() {
    let mut app = Harness::new();
    app.change_with(|state, tx| {
        let file = open::follow_link(state, tx, "https://example.com/pull/7", Some("/work/tokyo"));
        assert_eq!(file, None);
        open::open_url(state, tx, "mailto:ada@example.com");
    });
    assert_eq!(
        app.runtime().take_url_requests(),
        ["https://example.com/pull/7", "mailto:ada@example.com"]
    );
    assert_eq!(app.state().shell.notice, None);
}

#[test]
fn file_links_come_back_for_a_file_tab_and_open_nothing() {
    let mut app = Harness::new();
    app.change_with(|state, tx| {
        let file = open::follow_link(state, tx, "/work/tokyo/src/main.rs:12", Some("/work/tokyo"));
        assert_eq!(
            file,
            Some(FileLink {
                path: "src/main.rs".to_owned(),
                line: Some(12)
            })
        );
    });
    assert_eq!(app.runtime().take_url_requests(), [] as [String; 0]);
    assert_eq!(app.state().os.host.calls(), []);
}

#[test]
fn local_pdf_links_open_in_the_default_app() {
    let mut app = Harness::new();
    app.state()
        .os
        .host
        .create(Path::new("/work/tokyo/docs/report.pdf"));
    app.change_with(|state, tx| {
        let file = open::follow_link(state, tx, "docs/report.pdf", Some("/work/tokyo"));
        assert_eq!(file, None);
    });
    assert_eq!(
        app.state().os.host.calls(),
        [HostCall::OpenPath(PathBuf::from(
            "/work/tokyo/docs/report.pdf"
        ))]
    );
    assert_eq!(app.runtime().take_url_requests(), [] as [String; 0]);
    assert_eq!(app.state().shell.notice, None);
}

#[test]
fn previewable_and_executable_local_links_do_not_open_in_the_default_app() {
    let mut app = Harness::new();
    app.state()
        .os
        .host
        .create(Path::new("/work/tokyo/docs/notes.md"));
    app.state()
        .os
        .host
        .create(Path::new("/work/tokyo/scripts/install.sh"));
    app.change_with(|state, tx| {
        assert_eq!(
            open::follow_link(state, tx, "docs/notes.md", Some("/work/tokyo")),
            Some(FileLink {
                path: "docs/notes.md".to_owned(),
                line: None
            })
        );
        assert_eq!(
            open::follow_link(state, tx, "scripts/install.sh", Some("/work/tokyo")),
            Some(FileLink {
                path: "scripts/install.sh".to_owned(),
                line: None
            })
        );
    });
    assert_eq!(app.state().os.host.calls(), []);
}

#[test]
fn uncommon_safe_data_links_open_in_the_default_app() {
    let mut app = Harness::new();
    app.state()
        .os
        .host
        .create(Path::new("/work/tokyo/data/table.parquet"));
    app.change_with(|state, tx| {
        let file = open::follow_link(state, tx, "data/table.parquet", Some("/work/tokyo"));
        assert_eq!(file, None);
    });
    assert_eq!(
        app.state().os.host.calls(),
        [HostCall::OpenPath(PathBuf::from(
            "/work/tokyo/data/table.parquet"
        ))]
    );
}

#[test]
fn link_open_failures_clear_after_successful_retry() {
    let mut app = Harness::new();
    app.change_with(|state, tx| {
        open::follow_link(state, tx, "docs/report.pdf", Some("/work/tokyo"));
    });
    assert_eq!(
        notice(&app),
        "/work/tokyo/docs/report.pdf is no longer there, so it was not opened."
    );

    app.state()
        .os
        .host
        .create(Path::new("/work/tokyo/docs/report.pdf"));
    app.change_with(|state, tx| {
        open::follow_link(state, tx, "docs/report.pdf", Some("/work/tokyo"));
    });
    assert_eq!(app.state().shell.notice, None);
}

#[test]
fn link_open_failures_can_be_dismissed_without_a_successful_retry() {
    let mut app = Harness::new();
    app.change_with(|state, tx| {
        open::follow_link(state, tx, "docs/report.pdf", Some("/work/tokyo"));
    });
    assert!(app.has("sidebar-notice"));
    assert_eq!(
        notice(&app),
        "/work/tokyo/docs/report.pdf is no longer there, so it was not opened."
    );

    app.click("sidebar-notice-dismiss");
    assert_eq!(app.state().shell.notice, None);
    assert!(!app.has("sidebar-notice"));
}

#[test]
fn link_open_recovery_does_not_clear_a_new_active_failure() {
    let mut app = Harness::new();
    app.change_with(|state, tx| {
        open::follow_link(state, tx, "docs/report.pdf", Some("/work/tokyo"));
    });
    app.change(|state| {
        state.shell.notice = Some("Another failure is still active.".to_owned());
    });

    app.state()
        .os
        .host
        .create(Path::new("/work/tokyo/docs/report.pdf"));
    app.change_with(|state, tx| {
        open::follow_link(state, tx, "docs/report.pdf", Some("/work/tokyo"));
    });
    assert_eq!(notice(&app), "Another failure is still active.");
}

#[test]
fn other_links_are_refused_with_a_notice() {
    for href in [
        "javascript:alert(1)",
        "/etc/passwd",
        "vscode://file/x",
        "file:///etc/hosts",
    ] {
        let mut app = Harness::new();
        app.change_with(|state, tx| {
            assert_eq!(
                open::follow_link(state, tx, href, Some("/work/tokyo")),
                None
            );
        });
        assert_eq!(notice(&app), strings::os::LINK_REFUSED, "{href}");
        assert_eq!(
            app.runtime().take_url_requests(),
            [] as [String; 0],
            "{href}"
        );
    }
    // A button that should only ever hold a web link refuses a path too.
    let mut app = Harness::new();
    app.change_with(|state, tx| open::open_url(state, tx, "src/main.rs"));
    assert_eq!(notice(&app), strings::os::LINK_REFUSED);
}

// ---- Folder picker ----

#[test]
fn the_folder_picker_returns_the_chosen_folder() {
    let mut app = Harness::new();
    let ask = |app: &mut Harness| {
        app.change_with(|_, tx| {
            let start = Some(PathBuf::from("/work"));
            window::pick_folder(tx, strings::os::SELECT_FOLDER, start, |state, choice| {
                state.shell.notice = Some(format!("{choice:?}"));
            });
        });
    };
    ask(&mut app);
    let (kind, options) = app.runtime().file_dialog().unwrap();
    assert_eq!(kind, FileDialogKind::Folder);
    assert_eq!(options.title, strings::os::SELECT_FOLDER);
    assert_eq!(options.directory.as_deref(), Some(Path::new("/work")));

    app.runtime()
        .resolve_file_dialog(Some("/work/tokyo".into()))
        .unwrap();
    app.settle();
    let picked = FolderChoice::Picked("/work/tokyo".into());
    assert_eq!(notice(&app), format!("{picked:?}"));

    ask(&mut app);
    app.runtime().resolve_file_dialog(None).unwrap();
    app.settle();
    assert_eq!(notice(&app), format!("{:?}", FolderChoice::Cancelled));
}

// ---- GitHub, off the UI thread ----

#[test]
fn github_lists_arrive_as_a_state_change() {
    let mut app = Harness::new();
    app.change(|state| {
        state.os.host.answer(
            "gh",
            "api",
            Ok(r#"[[{"full_name":"ada/tokyo","name":"tokyo"}]]"#),
        );
        super::run(state, github::list_repositories, |state, result| {
            let names: Vec<String> = result
                .map(|repositories| repositories.into_iter().map(|r| r.full_name).collect())
                .unwrap_or_default();
            state.shell.notice = Some(names.join(","));
        });
    });
    assert_eq!(notice(&app), "ada/tokyo");

    app.change(|state| {
        super::run(
            state,
            |host| github::list_work(host, Path::new("/work/tokyo")),
            |state, result| {
                state.shell.notice = result
                    .err()
                    .map(|error| strings::os::github_problem(&error));
            },
        );
    });
    assert_eq!(notice(&app), strings::os::GITHUB_TOOL_MISSING);
}
