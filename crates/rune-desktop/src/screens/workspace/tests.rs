//! The workspace screen through the harness.

/// The chat pane.
mod chat_pane {
    use crate::state::Route;
    use crate::strings::chat as copy;
    use crate::testing::chat::FakeChat;
    use crate::testing::{FakeDaemon, Harness, fixtures};

    fn route() -> Route {
        Route::Workspace {
            name: fixtures::FIRST_WORKSPACE.to_owned(),
        }
    }

    #[test]
    fn renders_its_chat() {
        let chat = FakeChat::conversation(fixtures::FIRST_WORKSPACE, 7, 3);
        let mut harness = Harness::builder().daemon(chat.daemon()).route(route()).start();
        assert!(harness.snapshot("workspace-dark").exists());
        let tree = harness.dump_tree("workspace");
        assert!(tree.find("chat-scroll-7").is_some(), "{:?}", harness.keys());
        harness.assert_accessible();
    }

    #[test]
    fn a_workspace_with_no_chat_says_so() {
        let daemon = FakeDaemon::with_inventory(fixtures::inventory());
        daemon.respond(|request| match request {
            archductor_core::archcar::protocol::ArchcarRequest::ListChatThreads { workspace } => Some(
                archductor_core::archcar::protocol::ArchcarResponse::ChatThreads {
                    workspace: workspace.clone(),
                    threads: Vec::new(),
                },
            ),
            _ => None,
        });
        let mut harness = Harness::builder().daemon(daemon).route(route()).start();
        assert!(harness.has("workspace-no-chat"), "{:?}", harness.keys());
        assert!(harness.has_text(copy::NO_CHAT_TITLE));
        assert!(harness.snapshot("workspace-no-chat-dark").exists());
        harness.assert_accessible();
    }

    #[test]
    fn a_workspace_whose_chats_cannot_be_listed_says_so() {
        // The plain fake daemon has no answer for the list of chats.
        let harness = Harness::builder().route(route()).start();
        assert!(harness.has("workspace-chats-failed"), "{:?}", harness.keys());
        assert!(harness.has_text(copy::LOAD_FAILED_TITLE));
        harness.assert_accessible();
    }
}

/// The terminal dock: pictures, and the element tree as assistive
/// technology reads it.
mod dock {
    use crate::screens::workspace::terminal::tests::{Shell, open_terminal};
    use crate::strings::terminal as copy;
    use crate::testing::Harness;

    /// Draw the same state in both themes.
    fn pictures(name: &str, shell: &Shell, arrange: impl Fn(&mut Harness)) {
        let mut dark = shell.open();
        arrange(&mut dark);
        assert!(dark.snapshot(&format!("terminal-dock-{name}-dark")).exists());
        dark.assert_accessible();
        let mut light = shell.builder().light().start();
        arrange(&mut light);
        assert!(light.snapshot(&format!("terminal-dock-{name}-light")).exists());
        light.assert_accessible();
    }

    #[test]
    fn renders_collapsed() {
        pictures("collapsed", &Shell::new(), |harness| harness.click("dock-toggle"));
    }

    #[test]
    fn renders_the_setup_console() {
        pictures("setup", &Shell::new(), |_| {});
    }

    #[test]
    fn renders_the_run_console_while_running() {
        pictures("run-running", &Shell::new().running(true), |harness| {
            harness.click("dock-tab-run");
        });
    }

    #[test]
    fn renders_a_terminal_with_output() {
        pictures("terminal", &Shell::new(), |harness| {
            open_terminal(harness, 70);
            harness.focus("terminal-0");
        });
    }

    #[test]
    fn renders_six_terminals() {
        pictures("six-terminals", &Shell::new(), |harness| {
            for session in 70..76 {
                open_terminal(harness, session);
            }
        });
    }

    #[test]
    fn renders_the_close_question() {
        pictures("close-question", &Shell::new(), |harness| {
            open_terminal(harness, 70);
            harness.click("dock-close-terminal-0");
        });
    }

    #[test]
    fn the_dock_is_a_tab_list_with_labelled_terminals() {
        let shell = Shell::new();
        let mut harness = shell.open();
        open_terminal(&mut harness, 70);
        open_terminal(&mut harness, 71);
        let tree = harness.dump_tree("terminal-dock");
        let dock = tree.find("terminal-dock").unwrap();
        assert_eq!(dock.name.as_deref(), Some(copy::DOCK));
        let tabs = dock.find("dock-tabs-tablist").unwrap();
        assert_eq!(tabs.role, "tab-list");
        assert_eq!(tabs.name.as_deref(), Some(copy::TABS));
        for (key, name) in [
            ("dock-tab-setup", "Setup"),
            ("dock-tab-run", "Run"),
            ("dock-tab-terminal-0", "Terminal 1"),
            ("dock-tab-terminal-1", "Terminal 2"),
        ] {
            let tab = tabs.find(key).unwrap();
            assert_eq!(tab.role, "tab", "{key}");
            assert_eq!(tab.name.as_deref(), Some(name));
        }
        assert!(tabs.find("dock-tab-terminal-1").unwrap().has_state("selected"));
        assert!(!tabs.find("dock-tab-setup").unwrap().has_state("selected"));
        let close = dock.find("dock-close-terminal-1").unwrap();
        assert_eq!(close.name.as_deref(), Some("Close terminal 2"));
        let screen = dock.find("terminal-1").unwrap();
        assert_eq!(screen.role, "terminal");
        assert_eq!(screen.name.as_deref(), Some("Terminal 2"));
        assert_eq!(screen.description.as_deref(), Some(copy::LEAVE_HINT));
        harness.assert_accessible();
    }
}
