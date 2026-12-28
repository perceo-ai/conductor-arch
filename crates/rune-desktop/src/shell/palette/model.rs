//! What the palette lists, and in what order.

use crate::commands::{self, COMMANDS, CommandId};
use crate::domain::fuzzy;
use crate::shell::sidebar::model::{SidebarInput, SidebarModel};
use crate::state::AppState;
use crate::strings::palette as copy;

/// How many files are offered, best matches first. Every file is searched; a
/// list this long is already past what a person reads.
pub(super) const FILES_SHOWN: usize = 100;

/// What a matched hint costs against a matched title, so a workspace found
/// by its repository's name ranks below anything found by its own.
const HINT_PENALTY: u32 = 100_000;

/// What running a result does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Command(CommandId),
    Workspace(String),
    Archductor(i64),
    /// A file of the workspace on screen, by its path in the workspace.
    File {
        workspace: String,
        path: String,
    },
}

/// One result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub target: Target,
    pub title: String,
    /// Where it belongs: a command's group, a workspace's repository.
    pub hint: String,
    /// The command's shortcut as key caps, when it has one.
    pub keys: Option<Vec<String>>,
    /// Whether it was run from the palette earlier this session.
    pub recent: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub entries: Vec<Entry>,
    /// The highlighted entry. Meaningless when there are none.
    pub cursor: usize,
    /// How many files were searched, when the workspace has more.
    pub files_cut: Option<usize>,
}

impl Model {
    #[must_use]
    pub fn build(app: &AppState) -> Self {
        let palette = &app.shell.palette;
        let query = palette.query.text.trim();
        let recents = palette.recents();
        let recency = |entry: &Entry| recents.iter().position(|have| *have == entry.target);
        let entries: Vec<Entry> = if query.is_empty() {
            let mut entries: Vec<Entry> = everything(app)
                .map(|entry| Entry {
                    recent: recency(&entry).is_some(),
                    ..entry
                })
                .collect();
            // Stable, so everything not recent keeps its listed order.
            entries.sort_by_key(|entry| recency(entry).unwrap_or(usize::MAX));
            entries
        } else {
            // Files are found only by searching: listed unasked, they would
            // bury the commands.
            let mut ranked: Vec<(u32, Entry)> = everything(app)
                .filter_map(|entry| Some((rank(query, &entry)?, entry)))
                .chain(files(app, query))
                .collect();
            ranked.sort_by_key(|(rank, _)| *rank);
            ranked.into_iter().map(|(_, entry)| entry).collect()
        };
        let cursor = palette.cursor().min(entries.len().saturating_sub(1));
        let files_cut = app
            .nav
            .workspace()
            .map(|workspace| app.screens.workspace.files.listing(workspace))
            .filter(|listing| listing.truncated && !query.is_empty())
            .map(|listing| listing.paths.len());
        Self {
            entries,
            cursor,
            files_cut,
        }
    }
}

fn rank(query: &str, entry: &Entry) -> Option<u32> {
    fuzzy::score(query, &entry.title).or_else(|| {
        fuzzy::score(query, &entry.hint).map(|score| score.saturating_add(HINT_PENALTY))
    })
}

/// Every result, unfiltered: commands in table order, then workspaces in
/// sidebar order, then Archductors.
fn everything(app: &AppState) -> impl Iterator<Item = Entry> {
    let sidebar = SidebarModel::build(SidebarInput {
        inventory: &app.inventory,
        route: app.nav.current(),
        pinned: &app.prefs.view(&app.daemon.identity()).pinned_workspaces,
    });
    let commands = COMMANDS
        .iter()
        // Offering to open the palette from inside it would be noise.
        .filter(|command| {
            !matches!(
                command.id,
                CommandId::OpenPalette | CommandId::FilterSidebar
            )
        })
        .filter(|command| commands::available(app, command.id))
        .map(|command| Entry {
            target: Target::Command(command.id),
            title: command.label.to_owned(),
            hint: command.group.title().to_owned(),
            keys: commands::keymap::keycaps(&app.prefs.keymap, command.id),
            recent: false,
        })
        .collect::<Vec<_>>();
    let workspaces = sidebar.groups.into_iter().flat_map(|group| {
        let repository = group.name;
        group.rows.into_iter().map(move |row| Entry {
            target: Target::Workspace(row.name),
            title: row.title,
            hint: repository.clone(),
            keys: None,
            recent: false,
        })
    });
    let archductors = sidebar.archductors.into_iter().map(|row| Entry {
        target: Target::Archductor(row.id),
        title: row.name,
        hint: copy::ARCHDUCTOR.to_owned(),
        keys: None,
        recent: false,
    });
    commands.into_iter().chain(workspaces).chain(archductors)
}

/// The files of the workspace on screen that match `query` best, once its
/// list has been read. Only those become entries: a workspace can have many
/// thousands of files, and this runs on every letter typed.
fn files(app: &AppState, query: &str) -> Vec<(u32, Entry)> {
    let Some(workspace) = app.nav.workspace() else {
        return Vec::new();
    };
    let listing = app.screens.workspace.files.listing(workspace);
    let found = listing.found.get(query, || {
        let mut ranked: Vec<(u32, &String)> = listing
            .paths
            .iter()
            .filter_map(|path| Some((fuzzy::score(query, path)?, path)))
            .collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        ranked.truncate(FILES_SHOWN);
        ranked
            .into_iter()
            .map(|(rank, path)| (rank, path.clone()))
            .collect()
    });
    found
        .into_iter()
        .map(|(rank, path)| {
            let entry = Entry {
                target: Target::File {
                    workspace: workspace.to_owned(),
                    path: path.clone(),
                },
                title: path,
                hint: copy::FILE.to_owned(),
                keys: None,
                recent: false,
            };
            (rank, entry)
        })
        .collect()
}
