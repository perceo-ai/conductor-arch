//! The dock's state: one [`Dock`] per workspace that has shown one.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;
use std::rc::Rc;

use rune::GridRow;
use rune_kit::AnsiLog;

use super::input::InputQueue;
use super::limits::MAX_TERMINALS;
use super::screen::Screen;
use super::scripts::{Pending, RunScript, Runnable, ScriptKind};
use super::seams::Notice;

/// Names one terminal tab for as long as the tab exists. Never shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TerminalId(pub u32);

/// The tab the dock is showing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Setup,
    Run,
    Terminal(TerminalId),
}

/// The size of a terminal in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub rows: u16,
    pub cols: u16,
}

/// Where a terminal's shell is in its life.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Phase {
    /// The daemon has been asked for a shell and has not announced one.
    #[default]
    Starting,
    Running,
    /// The shell ended, with its exit code unless a signal killed it.
    Exited(Option<i32>),
    /// The shell never started. Holds the daemon's reason.
    Failed(String),
}

impl Phase {
    /// Whether closing the tab would stop something.
    #[must_use]
    pub const fn is_live(&self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }
}

/// One screen read at a time, and one more queued behind it however many
/// "screen changed" events arrive meanwhile.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScreenSync {
    pub in_flight: bool,
    pub stale: bool,
}

pub struct Terminal {
    pub id: TerminalId,
    /// The number in "Terminal 2": the lowest one free when the tab opened.
    pub number: usize,
    /// The shell's session in the daemon, once it has started.
    pub session: Option<i64>,
    pub screen: Screen,
    /// `screen` as grid rows, brought up to date on each change. See
    /// [`surface::redraw`](super::surface::redraw).
    pub drawn: Vec<Rc<GridRow>>,
    /// The rows near what the dock shows of this terminal, which are the
    /// ones that draw. Every row, until the dock has said where it is
    /// scrolled to. See [`surface::near`](super::surface::near).
    pub near: Range<usize>,
    pub sync: ScreenSync,
    pub input: InputQueue,
    pub phase: Phase,
    /// The size the daemon was last told, so it is told only on change.
    pub told_size: Option<GridSize>,
}

/// The request an agent can be given to write a script. A console shows it
/// until the script has produced output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Prompt {
    #[default]
    Loading,
    Ready(String),
    /// It could not be read. Holds the reason.
    Unavailable(String),
}

impl Prompt {
    /// The prompt's text, or nothing while there is none.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Ready(text) => text,
            Self::Loading | Self::Unavailable(_) => "",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Console {
    pub prompt: Prompt,
}

/// The run script's latest output.
#[derive(Default)]
pub struct RunLog {
    /// The log as the daemon sent it; kept to tell when it changes.
    pub text: String,
    /// The same, parsed once for drawing.
    pub parsed: AnsiLog,
    pub in_flight: bool,
    /// When to read the log again, in seconds on the app's clock. Set only
    /// while the run script is live.
    pub next_poll: Option<f64>,
}

/// Who a shell on its way is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Waiting {
    Tab(TerminalId),
    /// The tab was closed before its shell arrived.
    Closed,
}

/// What became of a newly announced shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attached {
    Tab(TerminalId),
    /// Its tab is gone: the shell should be stopped.
    Unwanted,
}

/// One workspace's dock.
#[derive(Default)]
pub struct Dock {
    pub tab: Tab,
    pub terminals: Vec<Terminal>,
    /// Shells the daemon has been asked for but not yet announced, oldest
    /// first. See [`Dock::attach`].
    awaiting_session: VecDeque<Waiting>,
    next_id: u32,
    pub setup: Console,
    pub run: Console,
    pub scripts: Vec<RunScript>,
    /// Whether the repository's settings give a setup script, as the daemon
    /// last said.
    pub setup_configured: bool,
    pub log: RunLog,
    pub pending: Option<Pending>,
    pub notice: Option<Notice>,
    /// The terminal the person asked to close and has not yet confirmed.
    pub closing: Option<TerminalId>,
    /// The size of the terminal area as last measured.
    pub size: Option<GridSize>,
}

impl Dock {
    #[must_use]
    pub const fn console(&self, kind: ScriptKind) -> &Console {
        match kind {
            ScriptKind::Setup => &self.setup,
            ScriptKind::Run => &self.run,
        }
    }

    pub const fn console_mut(&mut self, kind: ScriptKind) -> &mut Console {
        match kind {
            ScriptKind::Setup => &mut self.setup,
            ScriptKind::Run => &mut self.run,
        }
    }

    /// Whether the repository's settings give this script. A console with
    /// one runs it; a console without one offers the prompt to write it.
    /// A run script only counts when it can run from this machine: a
    /// repository whose run scripts are all cloud-only has none here.
    #[must_use]
    pub fn has_script(&self, kind: ScriptKind) -> bool {
        match kind {
            ScriptKind::Setup => self.setup_configured,
            ScriptKind::Run => self
                .scripts
                .iter()
                .any(|script| !matches!(script.runnable, Runnable::NotHere(_))),
        }
    }

    #[must_use]
    pub fn can_open_terminal(&self) -> bool {
        self.terminals.len() < MAX_TERMINALS
    }

    #[must_use]
    pub fn terminal(&self, id: TerminalId) -> Option<&Terminal> {
        self.terminals.iter().find(|terminal| terminal.id == id)
    }

    pub fn terminal_mut(&mut self, id: TerminalId) -> Option<&mut Terminal> {
        self.terminals.iter_mut().find(|terminal| terminal.id == id)
    }

    pub fn terminal_for_session(&mut self, session: i64) -> Option<&mut Terminal> {
        self.terminals
            .iter_mut()
            .find(|terminal| terminal.session == Some(session))
    }

    /// Add a tab that is waiting for its shell, and show it. `None` at the
    /// limit.
    pub fn open_terminal(&mut self, scrollback: usize) -> Option<TerminalId> {
        if !self.can_open_terminal() {
            return None;
        }
        let id = TerminalId(self.next_id);
        self.next_id += 1;
        // At most `MAX_TERMINALS` numbers are taken, so one up to that is free.
        let number = (1..=MAX_TERMINALS)
            .find(|number| self.terminals.iter().all(|open| open.number != *number))?;
        let at = self
            .terminals
            .iter()
            .position(|open| open.number > number)
            .unwrap_or(self.terminals.len());
        self.terminals.insert(
            at,
            Terminal {
                id,
                number,
                session: None,
                screen: Screen::new(scrollback),
                drawn: Vec::new(),
                near: 0..usize::MAX,
                sync: ScreenSync::default(),
                input: InputQueue::default(),
                phase: Phase::Starting,
                told_size: None,
            },
        );
        self.awaiting_session.push_back(Waiting::Tab(id));
        self.tab = Tab::Terminal(id);
        Some(id)
    }

    /// Give a newly announced shell to whoever asked for it.
    ///
    /// This is a guess. `spawn_session` does not answer with the session it
    /// starts, and the `session_started` event names only the workspace, so
    /// the request that has waited longest takes it. Two windows opening
    /// terminals in one workspace at the same moment can cross over. The fix
    /// is the daemon's (see `docs/rune/CLEANUP.md` §3); until then the guess
    /// lives here and nowhere else.
    pub fn attach(&mut self, session: i64) -> Option<Attached> {
        match self.awaiting_session.pop_front()? {
            Waiting::Closed => Some(Attached::Unwanted),
            Waiting::Tab(id) => {
                let terminal = self.terminal_mut(id)?;
                terminal.session = Some(session);
                terminal.phase = Phase::Running;
                Some(Attached::Tab(id))
            }
        }
    }

    /// How many shells the daemon has been asked for and not yet announced.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.awaiting_session.len()
    }

    /// The oldest request for a shell failed: nothing will be announced for
    /// it. Only called when it is the one request waiting, because the
    /// daemon's failure does not say which request it is about.
    pub fn start_failed(&mut self, reason: String) {
        if let Some(Waiting::Tab(id)) = self.awaiting_session.pop_front()
            && let Some(terminal) = self.terminal_mut(id)
        {
            terminal.phase = Phase::Failed(reason);
        }
    }

    /// Drop a tab. If it was showing, show Setup, as the Electron dock did.
    pub fn remove_terminal(&mut self, id: TerminalId) -> Option<Terminal> {
        let at = self.terminals.iter().position(|open| open.id == id)?;
        // A shell is still on its way for a tab closed this early. Keep its
        // place in the queue, so the shell is stopped when it arrives
        // instead of being handed to the next tab or left running unseen.
        for waiting in &mut self.awaiting_session {
            if *waiting == Waiting::Tab(id) {
                *waiting = Waiting::Closed;
            }
        }
        if self.tab == Tab::Terminal(id) {
            self.tab = Tab::Setup;
        }
        if self.closing == Some(id) {
            self.closing = None;
        }
        Some(self.terminals.remove(at))
    }
}

/// A terminal with something on its screen, for what offers its output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Output<'a> {
    pub id: TerminalId,
    pub number: usize,
    pub last_line: &'a str,
}

/// Every dock, by workspace name.
#[derive(Default)]
pub struct State {
    docks: BTreeMap<String, Dock>,
}

impl State {
    #[must_use]
    pub fn dock(&self, workspace: &str) -> Option<&Dock> {
        self.docks.get(workspace)
    }

    pub fn dock_mut(&mut self, workspace: &str) -> &mut Dock {
        self.docks.entry(workspace.to_owned()).or_default()
    }

    /// The dock, if this workspace has one already.
    pub fn existing_mut(&mut self, workspace: &str) -> Option<&mut Dock> {
        self.docks.get_mut(workspace)
    }

    /// Every dock with its workspace's name.
    pub fn docks_mut(&mut self) -> impl Iterator<Item = (&String, &mut Dock)> {
        self.docks.iter_mut()
    }

    /// The workspace and terminal a session belongs to.
    #[must_use]
    pub fn find_session(&self, session: i64) -> Option<(String, TerminalId)> {
        self.docks.iter().find_map(|(workspace, dock)| {
            dock.terminals
                .iter()
                .find(|terminal| terminal.session == Some(session))
                .map(|terminal| (workspace.clone(), terminal.id))
        })
    }

    /// The terminals of `workspace` that show something, in tab order.
    #[must_use]
    pub fn outputs(&self, workspace: &str) -> Vec<Output<'_>> {
        let terminals = self.dock(workspace).map(|dock| &dock.terminals);
        let shown = terminals.into_iter().flatten().filter_map(|terminal| {
            let written = terminal.screen.rows().filter(|line| !line.trim().is_empty());
            Some(Output {
                id: terminal.id,
                number: terminal.number,
                last_line: written.last()?,
            })
        });
        shown.collect()
    }

    /// The last `lines` lines of a terminal, history included.
    #[must_use]
    pub fn shown(&self, workspace: &str, id: TerminalId, lines: usize) -> Option<String> {
        let screen = &self.dock(workspace)?.terminal(id)?.screen;
        let skipped = screen.len().saturating_sub(lines);
        let rows: Vec<&str> = screen.rows().skip(skipped).map(str::trim_end).collect();
        Some(rows.join("\n"))
    }

    /// Follow a workspace the daemon renamed.
    pub fn rename_workspace(&mut self, old_name: &str, new_name: &str) {
        if let Some(dock) = self.docks.remove(old_name) {
            self.docks.insert(new_name.to_owned(), dock);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Attached, Dock, Phase, Tab};
    use crate::screens::workspace::terminal::limits::MAX_TERMINALS;
    use crate::screens::workspace::terminal::scripts::{
        Availability, RunScript, Runnable, ScriptKind,
    };

    fn script(id: &str, runnable: Runnable) -> RunScript {
        RunScript {
            id: id.to_owned(),
            availability: Availability::CloudOnly,
            runnable,
        }
    }

    #[test]
    fn has_script_run_needs_a_script_that_can_run_here() {
        let mut dock = Dock::default();
        assert!(!dock.has_script(ScriptKind::Run), "no scripts at all");

        dock.scripts = vec![script("cloud", Runnable::NotHere(None))];
        assert!(
            !dock.has_script(ScriptKind::Run),
            "a cloud-only script is not one this machine can run"
        );

        dock.scripts.push(script("local", Runnable::Here));
        assert!(dock.has_script(ScriptKind::Run), "one of them runs here");

        dock.scripts = vec![
            script("cloud", Runnable::NotHere(Some("cloud only".to_owned()))),
            script("main", Runnable::Default),
        ];
        assert!(dock.has_script(ScriptKind::Run), "the default runs here");
    }

    #[test]
    fn terminals_take_the_lowest_free_number_and_stay_in_order() {
        let mut dock = Dock::default();
        let first = dock.open_terminal(10).unwrap();
        let second = dock.open_terminal(10).unwrap();
        let third = dock.open_terminal(10).unwrap();
        dock.remove_terminal(second);
        let fourth = dock.open_terminal(10).unwrap();
        let numbers: Vec<usize> = dock.terminals.iter().map(|open| open.number).collect();
        assert_eq!(numbers, [1, 2, 3]);
        assert_eq!(dock.terminal(fourth).unwrap().number, 2);
        assert_ne!(fourth, second, "ids are never reused");
        assert_eq!(dock.terminal(first).unwrap().number, 1);
        assert_eq!(dock.terminal(third).unwrap().number, 3);
    }

    #[test]
    fn no_more_terminals_open_at_the_limit() {
        let mut dock = Dock::default();
        for _ in 0..MAX_TERMINALS {
            assert!(dock.open_terminal(10).is_some());
        }
        assert!(!dock.can_open_terminal());
        assert!(dock.open_terminal(10).is_none());
    }

    #[test]
    fn sessions_go_to_the_tab_that_has_waited_longest() {
        let mut dock = Dock::default();
        let first = dock.open_terminal(10).unwrap();
        let second = dock.open_terminal(10).unwrap();
        assert_eq!(dock.attach(70), Some(Attached::Tab(first)));
        assert_eq!(dock.attach(71), Some(Attached::Tab(second)));
        assert_eq!(dock.attach(72), None, "nobody is waiting");
        assert_eq!(dock.terminal(second).unwrap().session, Some(71));
        assert_eq!(dock.terminal(second).unwrap().phase, Phase::Running);
    }

    #[test]
    fn a_shell_for_a_tab_closed_early_is_unwanted_not_handed_on() {
        let mut dock = Dock::default();
        let first = dock.open_terminal(10).unwrap();
        let second = dock.open_terminal(10).unwrap();
        dock.remove_terminal(first);
        assert_eq!(dock.attach(70), Some(Attached::Unwanted));
        assert_eq!(dock.attach(71), Some(Attached::Tab(second)));
    }

    #[test]
    fn a_failed_start_is_recorded_on_the_waiting_tab() {
        let mut dock = Dock::default();
        let only = dock.open_terminal(10).unwrap();
        assert_eq!(dock.waiting(), 1);
        dock.start_failed("no shell".to_owned());
        assert_eq!(
            dock.terminal(only).unwrap().phase,
            Phase::Failed("no shell".to_owned())
        );
        assert_eq!(dock.waiting(), 0);
    }

    #[test]
    fn closing_the_shown_tab_falls_back_to_setup() {
        let mut dock = Dock::default();
        let first = dock.open_terminal(10).unwrap();
        let second = dock.open_terminal(10).unwrap();
        dock.remove_terminal(first);
        assert_eq!(dock.tab, Tab::Terminal(second));
        dock.remove_terminal(second);
        assert_eq!(dock.tab, Tab::Setup);
    }
}
