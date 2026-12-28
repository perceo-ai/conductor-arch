//! What can be watched: the open workspaces, by repository, and each one's
//! open chats. The workspaces are the inventory's; the chats are read when a
//! picker opens.

use std::collections::HashMap;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use crate::daemon::{DaemonError, Transport};
use crate::domain::Stage;
use crate::domain::workspace::WorkspaceFacts;
use crate::expect_response;
use crate::state::{AppState, Inventory};

/// One open chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRef {
    pub id: i64,
    /// Empty when the chat was never named.
    pub title: String,
}

/// One read of every watchable workspace's chats.
#[derive(Debug, Default)]
pub struct Listed {
    chats: HashMap<String, Vec<ChatRef>>,
    /// A workspace's chats could not be listed.
    incomplete: bool,
}

/// The chats of each watchable workspace, by workspace name.
#[derive(Debug, Default)]
pub struct Catalog {
    asked: u64,
    pub loading: bool,
    /// Some workspace's chats could not be listed, so its row stands alone.
    pub incomplete: bool,
    chats: HashMap<String, Vec<ChatRef>>,
}

impl Catalog {
    #[must_use]
    pub fn chats(&self, workspace: &str) -> &[ChatRef] {
        self.chats.get(workspace).map_or(&[], Vec::as_slice)
    }

    /// The title of a chat, when it is known and has one.
    #[must_use]
    pub fn title(&self, workspace: &str, thread_id: i64) -> Option<&str> {
        self.chats(workspace)
            .iter()
            .find(|chat| chat.id == thread_id)
            .map(|chat| chat.title.as_str())
            .filter(|title| !title.is_empty())
    }

    #[cfg(test)]
    #[must_use]
    pub fn with(chats: &[(&str, &[(i64, &str)])]) -> Self {
        Self {
            chats: chats
                .iter()
                .map(|(workspace, chats)| {
                    let chats = chats
                        .iter()
                        .map(|(id, title)| ChatRef {
                            id: *id,
                            title: (*title).to_owned(),
                        })
                        .collect();
                    ((*workspace).to_owned(), chats)
                })
                .collect(),
            ..Self::default()
        }
    }
}

/// The workspaces an Archductor can watch: every one that is not archived
/// or on its way out.
pub fn watchable(inventory: &Inventory) -> impl Iterator<Item = &WorkspaceFacts> {
    inventory
        .workspaces()
        .iter()
        .filter(|facts| Stage::of(facts).is_some_and(|stage| !stage.is_archived()))
}

/// Read the chats again. An older read still in flight is ignored when it
/// lands.
pub fn load(app: &mut AppState) {
    let workspaces: Vec<String> = watchable(&app.inventory)
        .map(|facts| facts.name.clone())
        .collect();
    let catalog = &mut app.screens.archductor.catalog;
    catalog.asked += 1;
    catalog.loading = true;
    let asked = catalog.asked;
    app.daemon.clone().run(
        move |transport| Ok(read(transport, &workspaces)),
        move |app, listed| loaded(app, asked, listed),
    );
}

fn read(transport: &dyn Transport, workspaces: &[String]) -> Listed {
    let mut listed = Listed::default();
    for workspace in workspaces {
        let threads = transport
            .send(ArchcarRequest::ListChatThreads {
                workspace: workspace.clone(),
            })
            .and_then(|response| {
                expect_response!(response, ArchcarResponse::ChatThreads { threads, .. } => threads)
            });
        match threads {
            Ok(threads) => {
                let chats = threads
                    .into_iter()
                    .filter(|thread| {
                        thread.archived_at.is_none() && !SessionKind::new(&thread.provider).is_shell()
                    })
                    .map(|thread| ChatRef {
                        id: thread.id,
                        title: thread.title,
                    })
                    .collect();
                listed.chats.insert(workspace.clone(), chats);
            }
            Err(_) => listed.incomplete = true,
        }
    }
    listed
}

fn loaded(app: &mut AppState, asked: u64, listed: Result<Listed, DaemonError>) {
    let catalog = &mut app.screens.archductor.catalog;
    if catalog.asked != asked {
        return;
    }
    catalog.loading = false;
    // `Err` is only ever "the app moved to another machine": nothing to keep.
    if let Ok(listed) = listed {
        catalog.chats = listed.chats;
        catalog.incomplete = listed.incomplete;
    }
}

/// One repository's workspaces in the picker.
#[derive(Debug, PartialEq, Eq)]
pub struct Group<'a> {
    pub repository: &'a str,
    pub workspaces: Vec<WorkspaceRow<'a>>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WorkspaceRow<'a> {
    pub name: &'a str,
    /// Every open chat it has, whatever the filter shows.
    pub total_chats: usize,
    /// The chats the filter keeps.
    pub chats: Vec<&'a ChatRef>,
}

/// The picker's rows for `filter`. A repository or workspace that matches
/// keeps all its chats; otherwise only the chats that match are kept, and a
/// workspace with none is left out.
#[must_use]
pub fn groups<'a>(inventory: &'a Inventory, catalog: &'a Catalog, filter: &str) -> Vec<Group<'a>> {
    let needle = filter.trim().to_lowercase();
    let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);
    let mut groups: Vec<Group<'a>> = inventory
        .repositories()
        .iter()
        .map(|repository| Group {
            repository: repository.name.as_str(),
            workspaces: Vec::new(),
        })
        .collect();
    for facts in watchable(inventory) {
        let every = catalog.chats(&facts.name);
        let whole = matches(&facts.repository) || matches(&facts.name);
        let chats: Vec<&ChatRef> = every
            .iter()
            .filter(|chat| whole || matches(&chat.title))
            .collect();
        if !whole && chats.is_empty() {
            continue;
        }
        let row = WorkspaceRow {
            name: facts.name.as_str(),
            total_chats: every.len(),
            chats,
        };
        match groups
            .iter_mut()
            .find(|group| group.repository == facts.repository)
        {
            Some(group) => group.workspaces.push(row),
            None => groups.push(Group {
                repository: facts.repository.as_str(),
                workspaces: vec![row],
            }),
        }
    }
    groups.retain(|group| !group.workspaces.is_empty());
    groups
}
