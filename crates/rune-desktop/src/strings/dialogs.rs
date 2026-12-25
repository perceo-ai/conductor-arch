//! Copy for the repository and workspace dialogs (WP-20): add repository,
//! new workspace, workspace actions, new background task.
//!
//! One word per thing: "repository" (never "project" or "repo"), "pull
//! request" (never "PR"), "machine" for whatever the app is connected to.

/// Words every dialog here uses.
pub const WORKING: &str = "Working…";
pub const BROWSE: &str = "Browse…";
pub const RELOAD: &str = "Reload";
pub const AGENT: &str = "Agent";
pub const MODEL: &str = "Model";
pub const NO_AGENTS: &str = "No agents are set up on this machine yet";
pub const LOADING_AGENTS: &str = "Loading agents…";
pub const PROBLEM: &str = "That did not work";

/// Why a folder cannot be browsed for: it is on another machine.
#[must_use]
pub fn path_on_machine(machine: &str) -> String {
    format!("This folder is on {machine}, not this computer, so type its path.")
}

/// Shown when a daemon answer lands after its dialog was closed.
#[must_use]
pub fn failed_after_close(what: &str, reason: &str) -> String {
    format!("{what} did not finish: {reason}")
}

pub mod add_repository {
    pub const TITLE: &str = "Add repository";
    pub const DETAIL: &str = "Use a repository already on disk, or clone one from GitHub.";
    pub const SOURCE: &str = "Where the repository is";
    pub const LOCAL: &str = "On disk";
    pub const CLONE: &str = "From GitHub";

    pub const PATH: &str = "Repository folder";
    pub const PATH_PLACEHOLDER: &str = "/home/you/code/repository";
    pub const PATH_NEEDED: &str = "Enter the repository's folder";
    pub const PICK_REPOSITORY: &str = "Select repository folder";

    pub const NAME: &str = "Name";
    pub const NAME_PLACEHOLDER: &str = "Taken from the folder";
    pub const NAME_HELP: &str = "Optional. What Archductor calls this repository.";

    pub const REPOSITORY: &str = "Repository";
    pub const SEARCH: &str = "Search repositories";
    pub const SEARCH_PLACEHOLDER: &str = "Search repositories…";
    pub const LOADING: &str = "Loading your repositories…";
    pub const NONE: &str = "You have no repositories on GitHub yet";
    pub const NO_MATCH: &str = "No repository matches that search";
    pub const REPOSITORY_NEEDED: &str = "Select a repository to clone";

    pub const DESTINATION: &str = "Clone into";
    pub const DESTINATION_PLACEHOLDER: &str = "/home/you/code";
    pub const DESTINATION_NEEDED: &str = "Choose a folder to clone into";
    pub const PICK_DESTINATION: &str = "Choose destination folder";

    pub const ADD: &str = "Add repository";
    pub const CLONE_AND_ADD: &str = "Clone and add";
    pub const ADDED: &str = "Repository added";
    pub const WHAT: &str = "Adding the repository";

    /// Why the GitHub list is off while another machine is connected.
    #[must_use]
    pub fn clone_needs_this_computer(machine: &str) -> String {
        format!(
            "Your GitHub repositories are listed from this computer, but Archductor is \
             connected to {machine}. Switch to this machine to clone from the list."
        )
    }

    /// Where the clone will land: "Clones into /home/you/code/tokyo".
    #[must_use]
    pub fn clones_into(destination: &str) -> String {
        format!("Clones into {destination}")
    }
}

/// Reading GitHub through the tool on this computer.
pub mod github {
    use crate::os::github::GithubError;

    pub const NOT_INSTALLED: &str = "GitHub's command-line tool is not installed on this computer. Install it, sign in, then reload.";
    pub const UNREADABLE: &str =
        "GitHub sent an answer this version does not understand. Update Archductor.";

    /// Why a GitHub list could not be loaded, and what to do next.
    #[must_use]
    pub fn problem(error: &GithubError) -> String {
        match error {
            GithubError::NotInstalled => NOT_INSTALLED.to_owned(),
            GithubError::Unreadable => UNREADABLE.to_owned(),
            GithubError::Failed { detail } => {
                let detail = detail.trim();
                if detail.is_empty() {
                    "GitHub could not be reached. Check that you are signed in to GitHub's \
                     command-line tool, then reload."
                        .to_owned()
                } else {
                    format!(
                        "GitHub could not be reached: {detail}. Check that you are signed in \
                         to GitHub's command-line tool, then reload."
                    )
                }
            }
        }
    }
}

pub mod new_workspace {
    pub const TITLE: &str = "New workspace";
    pub const SOURCE: &str = "Start from";
    pub const WHAT: &str = "Creating the workspace";

    pub const PROMPT: &str = "Prompt";
    pub const PROMPT_DETAIL: &str = "Describe the task and let the agent name the workspace.";
    pub const BRANCH: &str = "Branch";
    pub const BRANCH_DETAIL: &str = "Name the workspace and choose the branch it starts from.";
    pub const GITHUB: &str = "GitHub";
    pub const GITHUB_DETAIL: &str = "Start from an open issue or pull request.";
    pub const LINEAR: &str = "Linear";
    pub const LINEAR_DETAIL: &str = "Start from a Linear issue.";

    pub const READY: &str = "Ready";
    pub const NOT_CHECKED: &str = "Not checked";
    pub const CHECKING: &str = "Checking";
    pub const SETUP_NEEDED: &str = "Setup needed";
    pub const UNAVAILABLE: &str = "Unavailable";

    pub const TASK: &str = "Task";
    pub const TASK_PLACEHOLDER: &str = "Describe the task…";
    pub const TASK_HELP: &str = "Optional. Sent to the agent as the first message. The workspace and branch are named for you.";
    pub const FIRST_MESSAGE_NOT_SENT: &str =
        "The workspace was created, but the first message was not sent. Send it from the chat.";

    pub const NAME: &str = "Workspace name";
    pub const NAME_PLACEHOLDER: &str = "auth-refactor";
    pub const BRANCH_NAME: &str = "Branch name";
    pub const BRANCH_PLACEHOLDER: &str = "you/auth-refactor";
    pub const BASE: &str = "Base branch";
    pub const BASE_PLACEHOLDER: &str = "The repository's default branch";
    pub const BASE_HELP: &str = "Leave any of these blank and Archductor chooses. The base is fetched from the remote first.";
    pub const PICK_BASE: &str = "Choose a branch";

    pub const WORK: &str = "Open issues and pull requests";
    pub const SEARCH: &str = "Search issues and pull requests";
    pub const SEARCH_PLACEHOLDER: &str = "Search by title or number…";
    pub const LOADING: &str = "Loading issues and pull requests…";
    pub const NONE: &str = "No open issues or pull requests";
    pub const NO_MATCH: &str = "Nothing matches that search";
    pub const WORK_NEEDED: &str = "Select an issue or pull request";
    pub const NO_FOLDER: &str =
        "This repository has no folder on record, so its issues cannot be listed.";

    pub const ISSUE_ID: &str = "Linear issue";
    pub const ISSUE_PLACEHOLDER: &str = "ENG-123";
    pub const ISSUE_NEEDED: &str = "Enter the issue's identifier";
    pub const LINEAR_HELP: &str = "Needs a Linear key where Archductor's background service runs.";

    pub const SUMMARY: &str = "What will be created";
    pub const ROW_WORKSPACE: &str = "Workspace";
    pub const ROW_BRANCH: &str = "Branch";
    pub const ROW_BASE: &str = "Base";
    pub const ROW_FIRST_MESSAGE: &str = "First message";
    pub const ROW_FROM: &str = "From";
    pub const NAMED_FOR_YOU: &str = "Named for you";
    pub const DEFAULT_BRANCH: &str = "The default branch, fetched from the remote";
    pub const NO_FIRST_MESSAGE: &str = "None";
    pub const NOTHING_SELECTED: &str = "Nothing selected yet";

    /// The title of the chat a first message opens.
    pub const FIRST_CHAT: &str = "New chat";

    pub const START: &str = "Start workspace";
    pub const CREATE: &str = "Create workspace";
    pub const CREATING: &str = "Creating…";
    pub const CREATED: &str = "Workspace created";

    /// What a screen reader says after a source's name: "Ready. Start from…".
    #[must_use]
    pub fn source_description(readiness: &str, detail: &str) -> String {
        format!("{readiness}. {detail}")
    }

    /// The summary line for a first message: who gets it.
    #[must_use]
    pub fn sent_to(agent: &str) -> String {
        format!("Sent to {agent}")
    }

    /// Who a first message goes to when the model is known too: "Claude ·
    /// Opus 5.6".
    #[must_use]
    pub fn agent_and_model(agent: &str, model: &str) -> String {
        format!("{agent} · {model}")
    }

    /// An issue's title in the list: "Issue #12 · Fix the retry loop".
    #[must_use]
    pub fn issue(number: u64, title: &str) -> String {
        format!("Issue #{number} · {title}")
    }

    /// A pull request's title in the list.
    #[must_use]
    pub fn pull_request(number: u64, title: &str) -> String {
        format!("Pull request #{number} · {title}")
    }

    #[must_use]
    pub fn issue_short(number: u64) -> String {
        format!("Issue #{number}")
    }

    #[must_use]
    pub fn pull_request_short(number: u64) -> String {
        format!("Pull request #{number}")
    }

    /// Why GitHub's list is off while another machine is connected.
    #[must_use]
    pub fn github_needs_this_computer(machine: &str) -> String {
        format!(
            "Issues and pull requests are listed from this computer, but Archductor is \
             connected to {machine}. Switch to this machine to start from one."
        )
    }

    /// The dialog's description: which repository the workspace is for.
    #[must_use]
    pub fn detail(repository: &str) -> String {
        format!("A new workspace in {repository}.")
    }
}

pub mod workspace_actions {
    pub const NAME_SECTION: &str = "Name";
    pub const RENAME_TO: &str = "Rename to";
    pub const RENAME: &str = "Rename";
    pub const DUPLICATE_AS: &str = "Duplicate as";
    pub const DUPLICATE: &str = "Duplicate";
    pub const NAME_NEEDED: &str = "Enter a name";
    pub const SAME_NAME: &str = "That is already its name";
    pub const RENAMED: &str = "Workspace renamed";
    pub const DUPLICATED: &str = "Workspace duplicated";

    pub const BRANCH_SECTION: &str = "Branch";
    pub const BRANCH: &str = "Branch name";
    pub const BRANCH_PLACEHOLDER: &str = "you/auth-refactor";
    pub const BRANCH_NEEDED: &str = "Enter a branch name";
    pub const CREATE: &str = "Create";
    pub const CHECKOUT: &str = "Check out";
    pub const RENAME_BRANCH: &str = "Rename branch";
    pub const DELETE_BRANCH: &str = "Delete branch";
    pub const BRANCH_CREATED: &str = "Branch created";
    pub const BRANCH_CHECKED_OUT: &str = "Branch checked out";
    pub const BRANCH_RENAMED: &str = "Branch renamed";
    pub const BRANCH_DELETED: &str = "Branch deleted";
    pub const DELETE_BRANCH_CONFIRM: &str = "Delete branch";

    pub const LINKS_SECTION: &str = "Linked folders";
    pub const LINKS_DETAIL: &str =
        "Give this workspace's agents the folder of another workspace to read.";
    pub const LINK_TARGET: &str = "Workspace to link";
    pub const LINK_PLACEHOLDER: &str = "Choose a workspace";
    pub const LINK: &str = "Link";
    pub const UNLINK: &str = "Unlink";
    pub const NO_LINKS: &str = "No folders linked";
    pub const NO_OTHERS: &str = "There are no other workspaces to link";
    pub const LINKED: &str = "Folder linked";
    pub const UNLINKED: &str = "Folder unlinked";
    pub const LINKS_NOT_LOADED: &str = "The linked folders could not be loaded";

    pub const AGENT_SECTION: &str = "Default agent";
    pub const AGENT_DETAIL: &str = "The agent a new chat in this workspace starts with.";
    pub const AGENT_PLACEHOLDER: &str = "Choose an agent";
    pub const SET_DEFAULT: &str = "Set as default";
    pub const AGENT_SET: &str = "Default agent changed";
    pub const REDUCED: &str = "Reduced features";

    pub const REMOVE_SECTION: &str = "Archive or delete";
    pub const ARCHIVE: &str = "Archive";
    pub const ARCHIVE_DETAIL: &str = "Hides the workspace. Its chats, branch and files stay, and you can restore it from the history page.";
    pub const ARCHIVED: &str = "Workspace archived";
    pub const RESTORE: &str = "Restore";
    pub const RESTORE_DETAIL: &str = "Brings the workspace back to the sidebar.";
    pub const RESTORED: &str = "Workspace restored";
    pub const DELETE: &str = "Delete";
    pub const DELETE_DETAIL: &str = "Removes the workspace's files from disk, with any changes not yet committed, and deletes its branch.";
    pub const DELETED: &str = "Workspace deleted";
    pub const DELETE_CONFIRM: &str = "Delete workspace";
    pub const ARCHIVE_CONFIRM: &str = "Archive workspace";
    pub const WHAT: &str = "Changing the workspace";

    #[must_use]
    pub fn title(workspace: &str) -> String {
        format!("Workspace: {workspace}")
    }

    #[must_use]
    pub fn copy_name(workspace: &str) -> String {
        format!("{workspace}-copy")
    }

    #[must_use]
    pub fn unlink(target: &str) -> String {
        format!("Unlink {target}")
    }

    #[must_use]
    pub fn archive_title(workspace: &str) -> String {
        format!("Archive {workspace}?")
    }

    #[must_use]
    pub fn delete_title(workspace: &str) -> String {
        format!("Delete {workspace}?")
    }

    #[must_use]
    pub fn delete_branch_title(branch: &str) -> String {
        format!("Delete branch {branch}?")
    }

    pub const DELETE_BRANCH_DETAIL: &str =
        "Commits that are only on this branch will be lost. This cannot be undone.";
    pub const DELETE_WARNING: &str = "Its files are removed from disk, with any changes not yet committed, and its branch is deleted. This cannot be undone.";

    /// An agent's name with a note when it runs with fewer features.
    #[must_use]
    pub fn agent(name: &str, reduced: bool) -> String {
        if reduced {
            format!("{name} ({})", REDUCED.to_lowercase())
        } else {
            name.to_owned()
        }
    }
}

pub mod background_task {
    pub const TITLE: &str = "New background task";
    pub const TASK: &str = "Task for the agent";
    pub const TASK_PLACEHOLDER: &str = "Describe the change…";
    pub const TASK_HELP: &str = "A workspace and branch are created for it.";
    pub const TASK_NEEDED: &str = "Describe the task";
    pub const EXTRA: &str = "Extra agents";
    pub const EXTRA_HELP: &str = "Each one runs its own agent session on the same task.";
    pub const RUN_CHECKS: &str = "Run the repository's checks";
    pub const OPEN_PULL_REQUEST: &str = "Commit, push and open a pull request";
    pub const OPEN_PULL_REQUEST_HELP: &str = "Uses the GitHub sign-in on the agent's machine.";
    pub const DRAFT: &str = "Open it as a draft";
    pub const AFTER: &str = "When the agent finishes";
    pub const START: &str = "Start in background";
    pub const STARTING: &str = "Starting…";
    pub const STARTED: &str = "Background task started";
    pub const WHAT: &str = "Starting the background task";

    #[must_use]
    pub fn detail(repository: &str) -> String {
        format!("An agent works on it in {repository} while you do something else.")
    }

    /// The checkbox for running one more agent: "Also run Claude".
    #[must_use]
    pub fn also_run(agent: &str) -> String {
        format!("Also run {agent}")
    }
}
