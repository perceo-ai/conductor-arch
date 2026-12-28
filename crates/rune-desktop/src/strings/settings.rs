//! The settings screen: its section list, search, and the General,
//! Repository behavior and Advanced sections.
//!
//! Words used here and nowhere else in the app differ: a place the app
//! connects to is a "machine", a project is a "repository".

pub const TITLE: &str = "Settings";
pub const SECTIONS: &str = "Settings sections";
pub const OPEN_USAGE: &str = "See what your agents used";

pub const GENERAL: &str = "General";
pub const APPEARANCE: &str = "Appearance";
pub const MACHINES: &str = "Machines";
pub const AGENTS: &str = "Agents";
pub const USAGE: &str = "Usage";
pub const REPOSITORY: &str = "Repository behavior";
pub const ADVANCED: &str = "Advanced";

pub const GENERAL_DETAIL: &str = "Your default agent, sounds and shortcuts on this computer.";
pub const REPOSITORY_DETAIL: &str =
    "Prompts, commands and git behavior for every repository, or for one.";
pub const ADVANCED_DETAIL: &str = "Updates and repair.";

pub const SEARCH_LABEL: &str = "Search settings";
pub const SEARCH_PLACEHOLDER: &str = "Search settings";
pub const CLEAR_SEARCH: &str = "Clear search";
pub const RESULTS: &str = "Search results";
pub const NO_RESULTS: &str = "No settings match";
pub const NO_RESULTS_DETAIL: &str = "Try a shorter word, or the name of a section.";

/// The heading over search results: `3 settings match`.
#[must_use]
pub fn results(count: usize) -> String {
    if count == 1 {
        "1 setting matches".to_owned()
    } else {
        format!("{count} settings match")
    }
}

/// What a search result says about where its row lives.
#[must_use]
pub fn result_in(section: &str) -> String {
    format!("In {section}")
}

/// A failure with its reason: `The settings could not be loaded: <reason>`.
#[must_use]
pub fn because(what: &str, reason: &str) -> String {
    format!("{what}: {reason}")
}

pub const LOADING: &str = "Loading…";
pub const RETRY: &str = "Try again";

/// The General section.
pub mod general {
    pub const CHATS: &str = "New chats";
    pub const AGENT: &str = "Default agent and model";
    pub const AGENT_DETAIL: &str = "The agent and model a new chat starts with.";
    pub const AGENT_PLACEHOLDER: &str = "Choose an agent and model";
    pub const AGENTS_FAILED: &str = "The list of agents could not be loaded";
    pub const NO_AGENTS: &str = "No agent is ready to use on this machine.";

    pub const LIMITS: &str = "Usage limits";
    pub const ALWAYS_CONTINUE: &str = "Continue chats after a usage limit";
    pub const ALWAYS_CONTINUE_DETAIL: &str = "When a limit stops a chat, let the agent continue after the reset without asking you. You can still stop each chat from continuing.";
    pub const ALWAYS_CONTINUE_FAILED: &str =
        "This could not be read. Archductor's background service may need an update.";
    pub const ALWAYS_CONTINUE_NOT_SAVED: &str = "The setting was not changed";

    pub const SOUNDS: &str = "Sounds";
    pub const TURN_SOUND: &str = "Sound when a chat finishes";
    pub const TURN_SOUND_DETAIL: &str =
        "Play a chime when a chat and all of its helpers stop working.";
    pub const QUIET: &str = "Quiet for the chat on screen";
    pub const QUIET_DETAIL: &str =
        "Skip the chime for the chat you are looking at. Other chats still ring.";

    pub const POWER: &str = "Power";
    pub const KEEP_AWAKE: &str = "Keep this Mac awake while agents work";
    pub const KEEP_AWAKE_DETAIL: &str = "For the Mac your agents run on. The screen can still turn off, and closing the lid still puts it to sleep.";
    pub const KEEP_AWAKE_UNSUPPORTED: &str = "Not available on this system";
    pub const KEEP_AWAKE_FAILED: &str =
        "This could not be read. Archductor's background service may need an update.";
    pub const KEEP_AWAKE_NOT_SAVED: &str = "The setting was not changed";

    pub const KEYBOARD: &str = "Keyboard";
    pub const CHANGED: &str = "Changed";

    /// The heading over one group of shortcut rows: `Keyboard: chat`.
    #[must_use]
    pub fn shortcuts_for(group: &str) -> String {
        format!("{KEYBOARD}: {}", group.to_lowercase())
    }

    /// The reset button on one shortcut row.
    #[must_use]
    pub fn reset(command: &str) -> String {
        format!("Reset shortcut for {command}")
    }

    /// Why a shortcut was refused: another command has the keys.
    #[must_use]
    pub fn taken(keys: &str, command: &str) -> String {
        format!("{keys} is already used by “{command}”.")
    }

    /// Why a shortcut was refused, when nothing more is known.
    #[must_use]
    pub fn refused(keys: &str) -> String {
        format!("{keys} cannot be used as a shortcut.")
    }

    /// Said aloud after a shortcut changes.
    #[must_use]
    pub fn rebound(command: &str, keys: Option<&str>) -> String {
        match keys {
            Some(keys) => format!("{command} is now {keys}"),
            None => format!("{command} has no shortcut now"),
        }
    }
}

/// The Repository behavior section.
pub mod repository {
    pub const SCOPE: &str = "Settings for";
    pub const GLOBAL: &str = "Every repository";
    pub const LAYER: &str = "Where to save";
    pub const LAYER_SHARED: &str = "Shared";
    pub const LAYER_LOCAL: &str = "Only me";
    pub const GLOBAL_HINT: &str = "These apply to every repository that does not set its own.";
    pub const SHARED_HINT: &str = "Saved in the repository, so everyone who works on it gets them.";
    pub const LOCAL_HINT: &str = "Saved on this machine only. These win over the shared settings.";

    pub const PROMPTS: &str = "Prompts";
    pub const COMMANDS: &str = "Commands";
    pub const WORKSPACES: &str = "New workspaces";
    pub const GIT: &str = "Git behavior";
    pub const PACKS: &str = "Prompt packs";

    pub const GENERAL_PROMPT: &str = "General instructions";
    pub const GENERAL_PROMPT_DETAIL: &str = "Added to the start of the first message of a chat.";
    pub const GENERAL_PROMPT_EXAMPLE: &str = "Such as prefer small, reviewable changes";
    pub const REVIEW_PROMPT: &str = "Code review instructions";
    pub const REVIEW_PROMPT_DETAIL: &str = "Used when an agent reviews changes.";

    pub const SETUP: &str = "Setup command";
    pub const SETUP_DETAIL: &str = "Run when a workspace is prepared.";
    pub const SETUP_EXAMPLE: &str = "Such as pnpm install";
    pub const RUN: &str = "Run command";
    pub const RUN_DETAIL: &str = "Starts the project in a workspace.";
    pub const RUN_EXAMPLE: &str = "Such as pnpm dev";
    pub const RUN_MODE: &str = "Run commands at the same time";
    pub const RUN_MODE_DETAIL: &str =
        "Whether more than one workspace may run its command at once.";
    pub const RUN_TOGETHER: &str = "At the same time";
    pub const RUN_ONE: &str = "One at a time";
    pub const TEST: &str = "Test command";
    pub const TEST_EXAMPLE: &str = "Such as cargo test";
    pub const LINT: &str = "Lint command";
    pub const TYPECHECK: &str = "Type check command";
    pub const BUILD: &str = "Build command";
    pub const CHECK_DETAIL: &str = "Offered as a check on a workspace.";

    pub const BASE_BRANCH: &str = "Base branch";
    pub const BASE_BRANCH_DETAIL: &str = "The branch new workspaces start from.";
    pub const BASE_BRANCH_EXAMPLE: &str = "Such as main";
    pub const BRANCH_PREFIX: &str = "Branch prefix";
    pub const BRANCH_PREFIX_DETAIL: &str = "Put in front of the name of each new branch.";
    pub const BRANCH_PREFIX_EXAMPLE: &str = "Such as your name";
    pub const PARENT: &str = "Workspace folder";
    pub const PARENT_DETAIL: &str = "Where new workspaces are created.";
    pub const PARENT_EXAMPLE: &str = "Such as /path/to/workspaces";
    pub const PORTS: &str = "Ports per workspace";
    pub const PORTS_DETAIL: &str = "How many ports each workspace reserves.";
    pub const PORTS_EXAMPLE: &str = "Such as 10";
    pub const FIRST_TAB: &str = "First tab shown";
    pub const FIRST_TAB_DETAIL: &str = "The side panel tab a workspace opens on.";
    pub const TAB_CHATS: &str = "Chats";
    pub const TAB_CHANGES: &str = "Changes";
    pub const TAB_REVIEW: &str = "Review";
    pub const TAB_CHECKS: &str = "Checks";
    pub const TAB_TODOS: &str = "Todos";
    pub const TAB_PROCESSES: &str = "Processes";
    pub const TAB_TERMINAL: &str = "Terminal";
    pub const TAB_CHECKPOINTS: &str = "Checkpoints";

    pub const DELETE_BRANCH: &str = "Delete the branch when archiving";
    pub const DELETE_BRANCH_DETAIL: &str = "Archiving a workspace also deletes its local branch.";
    pub const ARCHIVE_ON_MERGE: &str = "Archive when merged";
    pub const ARCHIVE_ON_MERGE_DETAIL: &str =
        "Archive a workspace once its pull request is merged.";
    pub const PUSH_SETUP: &str = "Set the remote on first push";
    pub const PUSH_SETUP_DETAIL: &str =
        "The first push from a workspace also sets where the branch pushes to.";

    pub const ACTIVE_PACK: &str = "Active prompt pack";
    pub const ACTIVE_PACK_DETAIL: &str =
        "The set of prompts this repository uses. Switching applies at once.";
    pub const PACK_FAILED: &str = "The prompt pack could not be switched";

    /// Said after a prompt pack is switched.
    #[must_use]
    pub fn pack_switched(pack: &str) -> String {
        format!("Now using the prompt pack “{pack}”")
    }

    // Where a row's value comes from.
    pub const SET_HERE: &str = "Set here";
    pub const FROM_SHARED: &str = "From the shared settings";
    pub const FROM_GLOBAL: &str = "From every repository";
    pub const BUILT_IN: &str = "Not set";
    pub const NOT_SAVED: &str = "Not saved yet";
    pub const UNREADABLE: &str = "Set in the settings file in a way this page cannot change";
    pub const NOT_A_NUMBER: &str = "Enter a whole number";

    /// The reset button on one row.
    #[must_use]
    pub fn reset(title: &str) -> String {
        format!("Clear {title}")
    }

    pub const SAVE: &str = "Save";
    pub const SAVING: &str = "Saving…";
    pub const DISCARD: &str = "Discard";
    pub const SAVED: &str = "Settings saved";
    pub const SAVE_FAILED: &str = "The settings could not be saved";
    pub const NOTHING_TO_SAVE: &str = "No changes";
    pub const FIX_FIRST: &str = "Fix the marked rows before saving";
    pub const LOAD_FAILED: &str = "These settings could not be loaded";
    pub const FILE_UNREADABLE: &str = "The settings file could not be read";

    /// The line beside Save: `2 changes not saved`.
    #[must_use]
    pub fn unsaved(count: usize) -> String {
        if count == 1 {
            "1 change not saved".to_owned()
        } else {
            format!("{count} changes not saved")
        }
    }

    pub const DISCARD_TITLE: &str = "Discard your changes?";
    pub const DISCARD_MESSAGE: &str = "The changes you have not saved will be lost.";
    pub const DISCARD_CONFIRM: &str = "Discard changes";
}

/// The Advanced section.
pub mod advanced {
    pub const UPDATES: &str = "Updates";
    pub const APP_UPDATES: &str = "App updates";
    pub const CHECK: &str = "Check for updates";
    pub const CHECKING: &str = "Checking…";
    pub const UP_TO_DATE: &str = "Archductor is up to date.";
    pub const CHECK_FAILED: &str = "Could not check for updates";
    pub const NEVER_CHECKED: &str =
        "The background service has not looked for a newer version yet. Try again in a moment.";

    /// The line under "App updates".
    #[must_use]
    pub fn version(version: &str) -> String {
        format!("You have version {version}.")
    }

    /// The same line when this copy does not update itself: the version,
    /// then why.
    #[must_use]
    pub fn version_and_why(version: &str, why: &str) -> String {
        format!("{} {why}", self::version(version))
    }

    /// A newer version exists.
    #[must_use]
    pub fn available(version: &str) -> String {
        format!("Version {version} is available.")
    }

    pub const STORAGE: &str = "Storage";
    pub const DISK: &str = "Disk space";
    pub const DISK_FREE_UP: &str = "Free up space";
    pub const DISK_CLEANING: &str = "Cleaning up…";
    pub const DISK_WAITING: &str = "Waiting for agents to finish…";
    pub const DISK_COMPACTING: &str = "Compacting…";
    pub const DISK_FAILED: &str = "Space could not be freed";
    pub const DISK_UNREAD: &str =
        "Could not read how much space is used. The machine may need a newer Archductor.";

    /// The line under "Disk space".
    #[must_use]
    pub fn disk_detail(conversations: u64, logs: u64) -> String {
        format!(
            "Conversations take {} and logs {} on the machine your agents run on. Old logs \
             and answered questions of archived and deleted workspaces go after 30 days; conversations are always kept.",
            super::super::files::size(conversations),
            super::super::files::size(logs)
        )
    }

    pub const DISK_ASK: &str = "Free up space?";

    /// There can be millions, so the digits are grouped.
    fn raw_copies(count: u64) -> String {
        let number = super::super::achievements::number(i64::try_from(count).unwrap_or(i64::MAX));
        let noun = if count == 1 { "raw copy" } else { "raw copies" };
        format!("{number} {noun}")
    }

    /// Exactly what the button deletes, said before it does.
    #[must_use]
    pub fn disk_plan(plan: &archductor_core::disk_care::DiskCarePlan) -> String {
        let number = |count: u64| usize::try_from(count).unwrap_or(usize::MAX);
        format!(
            "This deletes what is older than {} days: {} of programs that have ended ({}), {} \
             that your chats keep a record of, and about {} of agent messages that nothing \
             shows. Active workspaces are included. Every message, attachment, draft, file and \
             branch is kept. For a moment a message may not go out; send it again then.",
            plan.older_than_days,
            super::super::count(number(plan.logs), "log", "logs"),
            super::super::files::size(plan.log_bytes),
            super::super::count(
                number(plan.questions),
                "answered question",
                "answered questions"
            ),
            raw_copies(plan.raw_copies),
        )
    }

    #[must_use]
    pub fn disk_freed(bytes: u64) -> String {
        if bytes == 0 {
            return "There was nothing to free up.".to_owned();
        }
        format!("Freed {}.", super::super::files::size(bytes))
    }

    pub const REPAIR: &str = "Repair";
    pub const RECOVERY: &str = "Finish interrupted work";
    pub const RECOVERY_DETAIL: &str = "Picks up workspace setup, archiving and cleanup that stopped \
         halfway, for example after a crash.";
    pub const RECOVER: &str = "Check now";
    pub const RECOVERING: &str = "Checking…";
    pub const NOTHING_TO_RECOVER: &str = "Nothing was left unfinished.";
    pub const RECOVERY_FAILED: &str = "The check could not be run";

    /// What the recovery check did.
    #[must_use]
    pub fn recovered(jobs: usize, processes: usize) -> String {
        let jobs = super::super::count(jobs, "job", "jobs");
        let processes = super::super::count(processes, "process", "processes");
        format!("Finished {jobs} and tidied up {processes}.")
    }
}
