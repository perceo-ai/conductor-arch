//! The setup and run scripts, as typed values: which script a console is
//! for, where a configured script can run, and which actions a console
//! offers right now.

use archductor_core::archcar::protocol::ArchcarRunScript;

/// Which of the two workspace scripts a console is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ScriptKind {
    /// Prepares a new workspace: runs once and ends.
    Setup,
    /// Runs the project: stays up until stopped.
    Run,
}

impl ScriptKind {
    /// The name the daemon knows this kind by.
    #[must_use]
    pub const fn wire(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Run => "run",
        }
    }
}

/// Where a configured run script may run. The protocol sends a list of
/// free strings; it is read once, here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    Local,
    LocalAndCloud,
    CloudOnly,
    Nowhere,
}

impl Availability {
    fn parse(available_in: &[String]) -> Self {
        let has = |place: &str| available_in.iter().any(|name| name == place);
        match (available_in.is_empty(), has("local"), has("cloud")) {
            // An older repository file lists nowhere and means "here".
            (true, ..) | (_, true, false) => Self::Local,
            (_, true, true) => Self::LocalAndCloud,
            (_, false, true) => Self::CloudOnly,
            (_, false, false) => Self::Nowhere,
        }
    }
}

/// Whether a configured script can be started from this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Runnable {
    /// The one "Start run" starts.
    Default,
    /// Could run here, but is not the default.
    Here,
    /// Cannot run here, with the daemon's reason when it gave one.
    NotHere(Option<String>),
}

/// One configured run script, as the Run console lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunScript {
    pub id: String,
    pub availability: Availability,
    pub runnable: Runnable,
}

impl RunScript {
    #[must_use]
    pub fn from_wire(script: &ArchcarRunScript) -> Self {
        let runnable = match (script.runnable_here, script.default) {
            (true, true) => Runnable::Default,
            (true, false) => Runnable::Here,
            (false, _) => Runnable::NotHere(script.unavailable_reason.clone()),
        };
        Self {
            id: script.id.clone(),
            availability: Availability::parse(&script.available_in),
            runnable,
        }
    }
}

/// A start or stop the daemon has not answered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pending {
    Starting(ScriptKind),
    Stopping,
}

/// Which control a console offers: at most one. A console whose script is
/// configured starts it, or stops it while it runs; one with no script
/// offers its prompt to a chat instead. None is offered while a request is
/// in flight: a control that cannot act is worse than an absent one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actions {
    pub start: bool,
    pub stop: bool,
    pub add_prompt_to_chat: bool,
}

impl Actions {
    #[must_use]
    pub fn of(
        kind: ScriptKind,
        run_live: bool,
        pending: Option<Pending>,
        configured: bool,
        prompt: &str,
    ) -> Self {
        // Only the run script is long-lived. Setup runs once and ends, so
        // its console never offers a stop.
        let stoppable = kind == ScriptKind::Run && run_live;
        let idle = pending.is_none() && !stoppable;
        Self {
            start: idle && configured,
            stop: pending.is_none() && stoppable,
            add_prompt_to_chat: idle && !configured && !prompt.trim().is_empty(),
        }
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::ArchcarRunScript;

    use super::{Actions, Availability, Pending, RunScript, Runnable, ScriptKind};

    fn script(available_in: &[&str], default: bool, runnable_here: bool) -> ArchcarRunScript {
        ArchcarRunScript {
            id: "dev".to_owned(),
            command: "make dev".to_owned(),
            available_in: available_in.iter().map(|&name| name.to_owned()).collect(),
            default,
            icon: None,
            runnable_here,
            unavailable_reason: None,
        }
    }

    #[test]
    fn availability_is_read_from_the_wire_list() {
        let read = |places: &[&str]| RunScript::from_wire(&script(places, false, true)).availability;
        assert_eq!(read(&[]), Availability::Local);
        assert_eq!(read(&["local"]), Availability::Local);
        assert_eq!(read(&["cloud", "local"]), Availability::LocalAndCloud);
        assert_eq!(read(&["cloud"]), Availability::CloudOnly);
        assert_eq!(read(&["somewhere-new"]), Availability::Nowhere);
    }

    #[test]
    fn runnable_says_which_script_start_runs() {
        let read = |default, here| RunScript::from_wire(&script(&[], default, here)).runnable;
        assert_eq!(read(true, true), Runnable::Default);
        assert_eq!(read(false, true), Runnable::Here);
        assert_eq!(read(true, false), Runnable::NotHere(None));
        let blocked = ArchcarRunScript {
            unavailable_reason: Some("Needs Docker".to_owned()),
            ..script(&["cloud"], false, false)
        };
        assert_eq!(
            RunScript::from_wire(&blocked).runnable,
            Runnable::NotHere(Some("Needs Docker".to_owned()))
        );
    }

    #[test]
    fn start_and_stop_are_never_offered_together() {
        let idle = Actions::of(ScriptKind::Run, false, None, true, "");
        assert!(idle.start && !idle.stop);
        let live = Actions::of(ScriptKind::Run, true, None, true, "");
        assert!(!live.start && live.stop);
        let stopping = Actions::of(ScriptKind::Run, true, Some(Pending::Stopping), true, "");
        assert!(!stopping.start && !stopping.stop);
    }

    #[test]
    fn setup_never_offers_a_stop_and_can_start_beside_a_run() {
        let actions = Actions::of(ScriptKind::Setup, true, None, true, "");
        assert!(actions.start && !actions.stop);
    }

    #[test]
    fn the_prompt_can_go_to_chat_once_it_has_loaded() {
        let of = |prompt| Actions::of(ScriptKind::Setup, false, None, false, prompt);
        assert!(!of("  \n").add_prompt_to_chat);
        assert!(of("Write a script").add_prompt_to_chat);
    }

    #[test]
    fn a_console_offers_one_control_whatever_it_is_doing() {
        let pendings = [
            None,
            Some(Pending::Stopping),
            Some(Pending::Starting(ScriptKind::Setup)),
            Some(Pending::Starting(ScriptKind::Run)),
        ];
        for kind in [ScriptKind::Setup, ScriptKind::Run] {
            for live in [false, true] {
                for pending in pendings {
                    for configured in [false, true] {
                        let actions = Actions::of(kind, live, pending, configured, "Write a script");
                        let offered = [actions.start, actions.stop, actions.add_prompt_to_chat];
                        let count = offered.iter().filter(|&&on| on).count();
                        assert!(count <= 1, "{kind:?} {live} {pending:?} {configured}: {actions:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_script_that_is_configured_runs_and_one_that_is_not_offers_its_prompt() {
        for kind in [ScriptKind::Setup, ScriptKind::Run] {
            let configured = Actions::of(kind, false, None, true, "Write a script");
            assert!(configured.start && !configured.add_prompt_to_chat, "{kind:?}");
            let missing = Actions::of(kind, false, None, false, "Write a script");
            assert!(!missing.start && missing.add_prompt_to_chat, "{kind:?}");
        }
        // A run started before its script was removed can still be stopped.
        let orphan = Actions::of(ScriptKind::Run, true, None, false, "Write a script");
        assert!(orphan.stop && !orphan.add_prompt_to_chat);
    }
}
