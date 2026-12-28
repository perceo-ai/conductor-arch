//! What the palette lists, and in what order.

use std::ops::Range;

use crate::commands::{self, COMMANDS, CommandId};
use crate::domain::fuzzy;
use crate::screens::settings::Section;
use crate::shell::sidebar::model::{SidebarInput, SidebarModel};
use crate::state::AppState;
use crate::strings::palette as copy;

/// How many files are offered, best matches first. Every file is searched; a
/// list this long is already past what a person reads.
pub(super) const FILES_SHOWN: usize = 100;

/// What a matched hint costs against a matched title, so a workspace found
/// by its repository's name ranks below anything found by its own.
const HINT_PENALTY: u32 = 100_000;

/// How much closer a match counts for having been run from the palette
/// before: ten letters skipped. Enough to win between two like results, and
/// not enough to beat a plain match with a scattered one.
const RECENT_HEAD_START: u32 = 10_000;

/// What running a result does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    Command(CommandId),
    Workspace(String),
    Archductor(i64),
    /// An open chat of a workspace.
    Chat {
        workspace: String,
        chat: i64,
    },
    /// A page of the settings screen.
    Settings(Section),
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
    /// The parts of `title` that match the query, as ranges of bytes.
    pub marks: Vec<Range<usize>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub entries: Vec<Entry>,
    /// The highlighted entry. Meaningless when there are none.
    pub cursor: usize,
    /// How many files were searched, when the workspace has more.
    pub files_cut: Option<usize>,
}

impl Entry {
    fn new(target: Target, title: String, hint: String) -> Self {
        Self {
            target,
            title,
            hint,
            keys: None,
            recent: false,
            marks: Vec::new(),
        }
    }

    /// Whether this is listed only once something is typed: a chat, a
    /// settings page or a file. Listed unasked, they would bury the rest.
    const fn only_searched(&self) -> bool {
        matches!(
            self.target,
            Target::Chat { .. } | Target::Settings(_) | Target::File { .. }
        )
    }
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
                .filter(|entry| entry.recent || !entry.only_searched())
                .collect();
            // Stable, so everything not recent keeps its listed order.
            entries.sort_by_key(|entry| recency(entry).unwrap_or(usize::MAX));
            entries
        } else {
            let asked = PullRequestQuery::parse(query);
            let mut ranked: Vec<(u32, Entry)> = everything(app)
                .filter_map(|entry| {
                    by_pull_request(app, asked.as_ref(), &entry)
                        .or_else(|| Some((rank(query, &entry)?, entry)))
                })
                .chain(files(app, query))
                .map(|(rank, entry)| {
                    let recent = recency(&entry).is_some();
                    let head_start = if recent { RECENT_HEAD_START } else { 0 };
                    let entry = Entry {
                        recent,
                        marks: fuzzy::marks(query, &entry.title),
                        ..entry
                    };
                    (rank.saturating_sub(head_start), entry)
                })
                .collect();
            ranked.sort_by_key(|(rank, entry)| (*rank, recency(entry).unwrap_or(usize::MAX)));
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

/// A pull request typed or pasted into the search: `#318`, `318`, or its
/// link.
struct PullRequestQuery<'a> {
    number: i64,
    /// The link up to its number, when a link was pasted. Two repositories
    /// can each have a pull request 318.
    link: Option<&'a str>,
}

impl<'a> PullRequestQuery<'a> {
    fn parse(query: &'a str) -> Option<Self> {
        const PULL: &str = "/pull/";
        let (link, number) = match query.find(PULL) {
            Some(at) => {
                let (link, rest) = query.split_at(at + PULL.len());
                // A link can go on to a tab or a comment of the pull request.
                let digits = rest
                    .find(|c: char| !c.is_ascii_digit())
                    .unwrap_or(rest.len());
                (Some(link), rest.get(..digits)?)
            }
            None => (None, query.strip_prefix('#').unwrap_or(query)),
        };
        let number = number.parse().ok().filter(|number| *number > 0)?;
        Some(Self { number, link })
    }

    fn is(&self, number: i64, url: Option<&str>) -> bool {
        let same_place = match (self.link, url) {
            (Some(link), Some(url)) => url
                .strip_prefix(link)
                .is_some_and(|rest| rest.parse() == Ok(number)),
            _ => true,
        };
        self.number == number && same_place
    }
}

/// `entry` as the best match, when it is the workspace of the pull request
/// that was asked for.
fn by_pull_request(
    app: &AppState,
    asked: Option<&PullRequestQuery<'_>>,
    entry: &Entry,
) -> Option<(u32, Entry)> {
    let asked = asked?;
    let Target::Workspace(name) = &entry.target else {
        return None;
    };
    let summary = app.inventory.workspace_summary(name)?;
    let number = summary.pull_request_number?;
    if !asked.is(number, summary.pull_request_url.as_deref()) {
        return None;
    }
    let entry = Entry {
        hint: copy::pull_request(number, &entry.hint),
        ..entry.clone()
    };
    Some((0, entry))
}

fn rank(query: &str, entry: &Entry) -> Option<u32> {
    fuzzy::score(query, &entry.title).or_else(|| {
        fuzzy::score(query, &entry.hint).map(|score| score.saturating_add(HINT_PENALTY))
    })
}

/// Every result but the files, unfiltered: commands in table order, then
/// workspaces in sidebar order, then Archductors, settings pages and chats.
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
            keys: commands::keymap::keycaps(&app.prefs.keymap, command.id),
            ..Entry::new(
                Target::Command(command.id),
                command.label.to_owned(),
                command.group.title().to_owned(),
            )
        });
    let mut workspaces = Vec::new();
    let mut chats = Vec::new();
    for group in sidebar.groups {
        for row in group.rows {
            let open = app.screens.archductor.catalog.chats(&row.name);
            // A chat nobody has named has nothing to be found by.
            for chat in open.iter().filter(|chat| !chat.title.is_empty()) {
                let target = Target::Chat {
                    workspace: row.name.clone(),
                    chat: chat.id,
                };
                chats.push(Entry::new(target, chat.title.clone(), row.title.clone()));
            }
            let target = Target::Workspace(row.name);
            workspaces.push(Entry::new(target, row.title, group.name.clone()));
        }
    }
    let archductors = sidebar.archductors.into_iter().map(|row| {
        let target = Target::Archductor(row.id);
        Entry::new(target, row.name, copy::ARCHDUCTOR.to_owned())
    });
    let settings = Section::ALL.into_iter().map(|section| {
        let title = section.title().to_owned();
        Entry::new(Target::Settings(section), title, copy::SETTINGS.to_owned())
    });
    commands
        .chain(workspaces)
        .chain(archductors)
        .chain(settings)
        .chain(chats)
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
            let target = Target::File {
                workspace: workspace.to_owned(),
                path: path.clone(),
            };
            (rank, Entry::new(target, path, copy::FILE.to_owned()))
        })
        .collect()
}
