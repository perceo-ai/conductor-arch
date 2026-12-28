//! Each thing the workspace-actions dialog can do: the request it sends, the
//! field it needs, whether it asks first, and what it says when done.

use archductor_core::archcar::protocol::ArchcarRequest;

use super::{Form, Msg, update};
use crate::strings::dialogs::workspace_actions as copy;
use crate::ui::prompt::Prompt;

/// The part of the dialog an action belongs to. A refusal is shown there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Name,
    Branch,
    Links,
    Agent,
    Remove,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Rename,
    Duplicate,
    CreateBranch,
    CheckoutBranch,
    RenameBranch,
    DeleteBranch,
    Link,
    /// Unlink the folder of the named workspace.
    Unlink(String),
    SetAgent,
    Archive,
    Restore,
    Delete,
}

/// A field that failed its check before anything was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    RenameBlank,
    RenameUnchanged,
    DuplicateBlank,
    BranchBlank,
    /// Nothing is picked where a choice is needed. The button is off in
    /// that state, so this is only reached by a stale press.
    NothingPicked,
}

fn typed(edit: &rune::TextEdit, blank: Invalid) -> Result<String, Invalid> {
    let value = edit.text.trim();
    if value.is_empty() {
        Err(blank)
    } else {
        Ok(value.to_owned())
    }
}

impl Action {
    #[must_use]
    pub const fn section(&self) -> Section {
        match self {
            Self::Rename | Self::Duplicate => Section::Name,
            Self::CreateBranch | Self::CheckoutBranch | Self::RenameBranch | Self::DeleteBranch => {
                Section::Branch
            }
            Self::Link | Self::Unlink(_) => Section::Links,
            Self::SetAgent => Section::Agent,
            Self::Archive | Self::Restore | Self::Delete => Section::Remove,
        }
    }

    /// The request this action sends, or the field that stops it.
    pub fn request(&self, form: &Form) -> Result<ArchcarRequest, Invalid> {
        let workspace = form.workspace.clone();
        let branch = || typed(&form.branch, Invalid::BranchBlank);
        Ok(match self {
            Self::Rename => {
                let new_name = typed(&form.rename, Invalid::RenameBlank)?;
                if new_name == form.workspace {
                    return Err(Invalid::RenameUnchanged);
                }
                ArchcarRequest::RenameWorkspace {
                    workspace,
                    new_name,
                }
            }
            Self::Duplicate => ArchcarRequest::DuplicateWorkspace {
                workspace,
                new_name: typed(&form.duplicate, Invalid::DuplicateBlank)?,
                branch: None,
            },
            Self::CreateBranch => ArchcarRequest::CreateBranch {
                workspace,
                branch: branch()?,
            },
            Self::CheckoutBranch => ArchcarRequest::CheckoutBranch {
                workspace,
                branch: branch()?,
            },
            Self::RenameBranch => ArchcarRequest::RenameWorkspaceBranch {
                workspace,
                new_branch: branch()?,
            },
            Self::DeleteBranch => ArchcarRequest::DeleteBranch {
                workspace,
                branch: branch()?,
            },
            Self::Link => ArchcarRequest::LinkWorkspaceDirectory {
                workspace,
                target: form.link_target.clone().ok_or(Invalid::NothingPicked)?,
            },
            Self::Unlink(target) => ArchcarRequest::UnlinkWorkspaceDirectory {
                workspace,
                target: target.clone(),
            },
            Self::SetAgent => ArchcarRequest::SetDefaultAgentProvider {
                workspace,
                provider: form.agent.clone().ok_or(Invalid::NothingPicked)?,
            },
            Self::Archive => ArchcarRequest::ArchiveWorkspace {
                workspace,
                remove_worktree: false,
            },
            Self::Restore => ArchcarRequest::RestoreWorkspace { workspace },
            // Delete means the files and the branch go too. A record-only
            // delete would leave a worktree nothing points at.
            Self::Delete => ArchcarRequest::DeleteWorkspace {
                workspace,
                remove_worktree: true,
                delete_branch: true,
            },
        })
    }

    /// The question to ask before sending, for actions that hide or discard
    /// something. Electron's dialog archived and deleted on one click while
    /// the context menu asked first.
    #[must_use]
    pub fn confirmation(&self, form: &Form) -> Option<Prompt> {
        let action = self.clone();
        let confirmed = move |app: &mut crate::state::AppState| {
            update(app, Msg::Confirmed(action.clone()));
        };
        match self {
            Self::Archive => Some(
                Prompt::confirm(
                    &copy::archive_title(&form.workspace),
                    copy::ARCHIVE_DETAIL,
                    copy::ARCHIVE_CONFIRM,
                    confirmed,
                )
                .start_on_cancel(),
            ),
            Self::Delete => Some(
                Prompt::confirm(
                    &copy::delete_title(&form.workspace),
                    copy::DELETE_WARNING,
                    copy::DELETE_CONFIRM,
                    confirmed,
                )
                .destructive(),
            ),
            Self::DeleteBranch => Some(
                Prompt::confirm(
                    &copy::delete_branch_title(form.branch.text.trim()),
                    copy::DELETE_BRANCH_DETAIL,
                    copy::DELETE_BRANCH_CONFIRM,
                    confirmed,
                )
                .destructive(),
            ),
            _ => None,
        }
    }

    /// Whether the dialog closes when the action succeeds: the workspace it
    /// was opened for has a new name, a twin, or is gone from the sidebar.
    #[must_use]
    pub const fn closes(&self) -> bool {
        matches!(
            self,
            Self::Rename | Self::Duplicate | Self::Archive | Self::Restore | Self::Delete
        )
    }

    /// What the toast says when it worked.
    #[must_use]
    pub const fn done(&self) -> &'static str {
        match self {
            Self::Rename => copy::RENAMED,
            Self::Duplicate => copy::DUPLICATED,
            Self::CreateBranch => copy::BRANCH_CREATED,
            Self::CheckoutBranch => copy::BRANCH_CHECKED_OUT,
            Self::RenameBranch => copy::BRANCH_RENAMED,
            Self::DeleteBranch => copy::BRANCH_DELETED,
            Self::Link => copy::LINKED,
            Self::Unlink(_) => copy::UNLINKED,
            Self::SetAgent => copy::AGENT_SET,
            Self::Archive => copy::ARCHIVED,
            Self::Restore => copy::RESTORED,
            Self::Delete => copy::DELETED,
        }
    }

    /// Tidy the form after success, for actions that leave the dialog open.
    pub fn clear(&self, form: &mut Form) {
        match self {
            // The branch it named is gone; leaving the name would invite
            // deleting it twice.
            Self::DeleteBranch => form.branch = rune::TextEdit::new(""),
            Self::Link => form.link_target = None,
            _ => {}
        }
    }
}

impl Invalid {
    /// The section whose field is wrong, and what to say under it.
    #[must_use]
    pub const fn words(self) -> &'static str {
        match self {
            Self::RenameBlank | Self::DuplicateBlank | Self::NothingPicked => copy::NAME_NEEDED,
            Self::RenameUnchanged => copy::SAME_NAME,
            Self::BranchBlank => copy::BRANCH_NEEDED,
        }
    }
}
