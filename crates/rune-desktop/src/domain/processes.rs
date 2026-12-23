//! What a workspace has run, read out of the daemon's text.
//!
//! `get_workspace_processes` answers with one preformatted block written
//! for a terminal (`workspace_processes_text` in core's archcar server):
//! four titled sections, each a list of
//! `#<id> [<command> ]<status> pid=<n> exit=<code|-> started=<seconds> log=<path>`
//! lines or one sentence saying there are none. This is the one place that
//! text is read; the daemon should send rows (`docs/rune/CLEANUP.md` §5).

/// Which list a process belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessKind {
    Setup,
    Run,
    Check,
    Session,
}

impl ProcessKind {
    /// The section title the daemon writes.
    fn from_title(line: &str) -> Option<Self> {
        match line {
            "Setups" => Some(Self::Setup),
            "Runs" => Some(Self::Run),
            "Checks" => Some(Self::Check),
            "Sessions" => Some(Self::Session),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessStatus {
    Running,
    Stopped,
    Exited,
    /// A status this build does not know, kept as the daemon sent it.
    Unknown(String),
}

impl ProcessStatus {
    fn parse(wire: &str) -> Self {
        match wire {
            "running" => Self::Running,
            "stopped" => Self::Stopped,
            "exited" => Self::Exited,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

/// One process the daemon started for the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub id: i64,
    /// What was run. Only agent sessions say.
    pub command: Option<String>,
    pub status: ProcessStatus,
    pub pid: u32,
    pub exit_code: Option<i32>,
    /// When it started, as the daemon sent it.
    pub started_at: String,
    pub log_path: String,
}

/// One section of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessGroup {
    pub kind: ProcessKind,
    pub processes: Vec<Process>,
    /// Why the daemon could not list this section, when it could not.
    pub problem: Option<String>,
    /// Lines that were not understood, kept so nothing is hidden.
    pub unread: Vec<String>,
}

/// Everything the daemon listed, in its order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessList {
    pub groups: Vec<ProcessGroup>,
}

impl ProcessList {
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut groups: Vec<ProcessGroup> = Vec::new();
        for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
            if let Some(kind) = ProcessKind::from_title(line) {
                groups.push(ProcessGroup {
                    kind,
                    processes: Vec::new(),
                    problem: None,
                    unread: Vec::new(),
                });
                continue;
            }
            let Some(group) = groups.last_mut() else {
                continue;
            };
            if let Some(reason) = line.strip_prefix("Could not read: ") {
                group.problem = Some(reason.to_owned());
            } else if let Some(process) = parse_process(line) {
                group.processes.push(process);
            } else if line.starts_with('#') {
                group.unread.push(line.to_owned());
            }
            // Anything else is the section's "none recorded" sentence.
        }
        Self { groups }
    }

    /// Whether nothing at all was listed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.iter().all(|group| {
            group.processes.is_empty() && group.problem.is_none() && group.unread.is_empty()
        })
    }

    /// Whether a run script is running now.
    #[must_use]
    pub fn run_is_running(&self) -> bool {
        self.groups
            .iter()
            .filter(|group| group.kind == ProcessKind::Run)
            .flat_map(|group| &group.processes)
            .any(|process| process.status == ProcessStatus::Running)
    }
}

/// The `pid=… exit=… started=… log=…` tail of a line.
fn parse_tail(tail: &str) -> Option<(u32, Option<i32>, &str, &str)> {
    let rest = tail.strip_prefix("pid=")?;
    let (pid, rest) = rest.split_once(" exit=")?;
    let (exit, rest) = rest.split_once(" started=")?;
    let (started, log) = rest.split_once(" log=")?;
    let exit_code = if exit == "-" {
        None
    } else {
        Some(exit.parse().ok()?)
    };
    Some((pid.parse().ok()?, exit_code, started, log))
}

fn parse_process(line: &str) -> Option<Process> {
    let (id, rest) = line.strip_prefix('#')?.split_once(' ')?;
    let id = id.parse().ok()?;
    // A command may hold anything, so the tail is found by where it reads
    // whole, not by the first `pid=`.
    let (head, (pid, exit_code, started_at, log_path)) =
        rest.match_indices("pid=").find_map(|(at, _)| {
            let tail = parse_tail(rest.get(at..)?)?;
            Some((rest.get(..at)?.trim_end(), tail))
        })?;
    let (command, status) = match head.rsplit_once(' ') {
        Some((command, status)) => (Some(command.to_owned()), status),
        None => (None, head),
    };
    Some(Process {
        id,
        command,
        status: ProcessStatus::parse(status),
        pid,
        exit_code,
        started_at: started_at.to_owned(),
        log_path: log_path.to_owned(),
    })
}

/// A log as plain text: terminal colour and cursor sequences removed.
#[must_use]
pub fn plain_log(log: &str) -> String {
    let mut plain = String::with_capacity(log.len());
    let mut chars = log.chars().peekable();
    while let Some(next) = chars.next() {
        if next != '\u{1b}' {
            if next != '\r' {
                plain.push(next);
            }
            continue;
        }
        // `ESC [ … <letter>` is a control sequence, `ESC (` and `ESC )` pick
        // a character set with one more character, and any other escape is
        // one character long.
        match chars.next() {
            Some('[') => {
                for part in chars.by_ref() {
                    if part.is_ascii_alphabetic() || part == '~' {
                        break;
                    }
                }
            }
            Some('(' | ')') => {
                chars.next();
            }
            _ => {}
        }
    }
    plain
}

/// The last `limit` lines of `text`, and how many came before them.
#[must_use]
pub fn tail_lines(text: &str, limit: usize) -> (Vec<&str>, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let hidden = lines.len().saturating_sub(limit);
    (lines.into_iter().skip(hidden).collect(), hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTING: &str = "Setups\n\
        #1 exited pid=410 exit=0 started=1766400000 log=/state/logs/setup-1.log\n\
        \n\
        Runs\n\
        #4 running pid=4312 exit=- started=1766400100 log=/state/logs/run 4.log\n\
        #3 exited pid=4100 exit=1 started=1766390000 log=/state/logs/run-3.log\n\
        \n\
        Checks\n\
        No check runs recorded.\n\
        \n\
        Sessions\n\
        #9 claude --resume pid=1 exit=- running pid=77 exit=- started=1766400200 log=/l/9.log\n\
        #10 codex parked pid=78 exit=-2 started=1766400300 log=/l/10.log\n";

    #[test]
    fn reads_every_section_the_daemon_writes() {
        let list = ProcessList::parse(LISTING);
        let kinds: Vec<ProcessKind> = list.groups.iter().map(|group| group.kind).collect();
        assert_eq!(
            kinds,
            [
                ProcessKind::Setup,
                ProcessKind::Run,
                ProcessKind::Check,
                ProcessKind::Session
            ]
        );
        let runs = &list.groups[1].processes;
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].status, ProcessStatus::Running);
        assert_eq!(runs[0].exit_code, None);
        assert_eq!(runs[0].log_path, "/state/logs/run 4.log");
        assert_eq!(runs[1].exit_code, Some(1));
        assert_eq!(list.groups[2].processes.len(), 0);
        assert!(list.run_is_running());
        assert!(!list.is_empty());
    }

    #[test]
    fn a_command_may_contain_the_words_the_line_is_split_on() {
        let list = ProcessList::parse(LISTING);
        let sessions = &list.groups[3].processes;
        assert_eq!(
            sessions[0].command.as_deref(),
            Some("claude --resume pid=1 exit=-")
        );
        assert_eq!(sessions[0].pid, 77);
        assert_eq!(sessions[1].command.as_deref(), Some("codex"));
        assert_eq!(
            sessions[1].status,
            ProcessStatus::Unknown("parked".to_owned())
        );
        assert_eq!(sessions[1].exit_code, Some(-2));
    }

    #[test]
    fn a_section_that_failed_and_a_line_not_understood_are_kept() {
        let list = ProcessList::parse("Runs\nCould not read: database is locked\n#x what\n");
        let group = &list.groups[0];
        assert_eq!(group.problem.as_deref(), Some("database is locked"));
        assert_eq!(group.unread, ["#x what"]);
        assert!(!list.is_empty());
        assert!(ProcessList::parse("Runs\nNo runs recorded.\n").is_empty());
    }

    #[test]
    fn a_log_loses_its_colour_codes_and_keeps_its_text() {
        let log = "\u{1b}[32mready\u{1b}[0m in 4ms\r\n\u{1b}[2K\u{1b}(Bdone";
        assert_eq!(plain_log(log), "ready in 4ms\ndone");
        assert_eq!(tail_lines("a\nb\nc", 2), (vec!["b", "c"], 1));
        assert_eq!(tail_lines("a", 2), (vec!["a"], 0));
    }
}
