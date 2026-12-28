//! Where a link or a file name in a chat goes when it is pressed.
//!
//! Every link in agent output goes through the app's one link policy
//! (`os::open::follow_link`). A file marker in a sent message is this
//! module's own: it carries a file name and nothing else, so the file is
//! found when the name is pressed, not guessed when it is drawn.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use rune::{PillStyle, Tx};

use super::super::file_tab;
use crate::domain::chat::card::marker::{self, Source};
use crate::domain::text::base_name;
use crate::domain::pull_request::PullRequestLinks;
use crate::domain::{ChatId, GitStateKind};
use crate::expect_response;
use crate::os;
use crate::state::AppState;
use crate::strings::chat_cards as copy;
use crate::theme::{Theme, radius, size};
use crate::ui::{self, overlay};
use crate::ui::toast::Toast;

/// The scheme a file marker's link carries. It never leaves the app: the
/// link policy would refuse it.
const FILE_SCHEME: &str = "archductor-file:";

/// The link a file marker named `name` becomes.
#[must_use]
pub fn file_href(name: &str) -> String {
    format!("{FILE_SCHEME}{name}")
}

/// Whether `href` is a file marker's link.
#[must_use]
pub fn is_file_href(href: &str) -> bool {
    href.starts_with(FILE_SCHEME)
}

/// What a link says it will do, for its tooltip. A file marker has no
/// address worth showing, and a pull request says how it is doing.
#[must_use]
pub fn help(href: &str, pull_requests: &PullRequestLinks) -> Option<String> {
    if is_file_href(href) {
        return Some(copy::OPEN_FILE.to_owned());
    }
    let found = pull_requests.find(href)?;
    Some(copy::pull_request(found.number, GitStateKind::of_pull_request(found)))
}

/// How a link to a pull request the app knows is drawn: with the icon and
/// the colour the sidebar has for it. Any other link stays a link.
#[must_use]
pub fn pill(theme: &Theme, href: &str, pull_requests: &PullRequestLinks) -> Option<PillStyle> {
    let kind = GitStateKind::of_pull_request(pull_requests.find(href)?);
    let (icon, color) = ui::git_paint(theme, kind);
    let style = PillStyle::new()
        .bg(theme.surface.raised.into())
        .fg(color.into())
        .icon(icon)
        .ring(theme.border.strong.into(), size::BORDER)
        .radius(radius::SM);
    Some(style)
}

/// The workspace chat `thread_id` belongs to, by name.
fn workspace_of(app: &AppState, thread_id: i64) -> Option<String> {
    let chat = ChatId(thread_id);
    let (workspace, _) = app
        .screens
        .workspace
        .chats
        .iter()
        .find(|(_, chats)| chats.threads.iter().any(|thread| thread.id == chat))?;
    app.inventory
        .workspaces()
        .iter()
        .find(|facts| facts.id == *workspace)
        .map(|facts| facts.name.clone())
}

/// A link in chat `thread_id` was pressed.
pub fn follow(app: &mut AppState, tx: &mut Tx, thread_id: i64, href: &str) {
    let workspace = workspace_of(app, thread_id);
    if let Some(name) = href.strip_prefix(FILE_SCHEME) {
        if let Some(workspace) = workspace {
            open_named(app, thread_id, workspace, name);
        }
        return;
    }
    let folder = workspace
        .as_deref()
        .and_then(|name| app.inventory.workspace_summary(name))
        .map(|summary| summary.path.clone());
    let link = os::open::follow_link(app, tx, href, folder.as_deref());
    if let (Some(link), Some(workspace)) = (link, workspace) {
        open(app, workspace, link.path);
    }
}

fn open(app: &mut AppState, workspace: String, path: String) {
    file_tab::update(app, file_tab::Msg::Open { workspace, path });
}

/// Open the file a marker names: a saved attachment by its known place, any
/// other by the one file in the workspace with that name.
fn open_named(app: &mut AppState, thread_id: i64, workspace: String, name: &str) {
    match marker::source(name) {
        None => {}
        Some(Source::Attachment) => {
            open(app, workspace, marker::attachment_path(thread_id, name));
        }
        Some(Source::Workspace) => {
            let name = name.to_owned();
            let request = ArchcarRequest::ListWorkspaceFiles {
                workspace: workspace.clone(),
            };
            app.daemon.request(request, move |app, response| {
                let files = response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::WorkspaceFiles { files, .. } => files)
                });
                match files {
                    Ok(files) => match unique(&files, &name) {
                        Ok(path) => open(app, workspace, path),
                        Err(problem) => overlay::toast(app, Toast::warning(&problem)),
                    },
                    Err(error) => overlay::toast(
                        app,
                        Toast::error(copy::FILE_OPEN_FAILED).detail(&error.to_string()),
                    ),
                }
            });
        }
    }
}

/// The one path in `files` whose file name is `name`, or what to tell the
/// reader instead.
fn unique(files: &[String], name: &str) -> Result<String, String> {
    let mut matches = files.iter().filter(|path| base_name(path) == name);
    match (matches.next(), matches.next()) {
        (Some(path), None) => Ok(path.clone()),
        (None, _) => Err(copy::file_not_found(name)),
        (Some(_), Some(_)) => Err(copy::file_ambiguous(name)),
    }
}

#[cfg(test)]
mod tests {
    use super::unique;

    #[test]
    fn a_file_name_opens_only_when_one_file_has_it() {
        let files = ["src/a.rs".to_owned(), "tests/a.rs".to_owned(), "b.rs".to_owned()];
        assert_eq!(unique(&files, "b.rs"), Ok("b.rs".to_owned()));
        assert!(unique(&files, "a.rs").is_err());
        assert!(unique(&files, "c.rs").is_err());
    }
}
