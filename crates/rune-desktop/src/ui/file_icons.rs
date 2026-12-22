//! File and folder icons by name: the Material icon theme, so a file tree
//! here looks like the one in the editor people came from.
//!
//! The icons and the naming rules are data in `assets/file-icons/`, built
//! from the `material-icon-theme` package by the script beside them (MIT;
//! the licence is alongside). They are read once, on first use.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::Icon;

use super::icons;

const ICONS: &str = include_str!("../../assets/file-icons/icons.tsv");
const NAMES: &str = include_str!("../../assets/file-icons/names.tsv");

const FILE: &str = "file";
const FOLDER: &str = "folder";
const OPEN_SUFFIX: &str = "-open";
/// Keeps these icons' names apart from the app's own and the kit's.
const NAME_PREFIX: &str = "file-icon-";

type Rules = HashMap<&'static str, &'static str>;

struct Catalog {
    icons: HashMap<&'static str, Icon>,
    file_names: Rules,
    extensions: Rules,
    folders: Rules,
    open_folders: Rules,
}

impl Catalog {
    fn load() -> Self {
        let icons = ICONS
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(id, svg)| {
                // One small allocation per icon, once, for the life of the
                // app: Rune keys its icon cache by a static name.
                let name: &'static str = format!("{NAME_PREFIX}{id}").leak();
                (id, Icon::svg(name, svg))
            })
            .collect();
        let mut catalog = Self {
            icons,
            file_names: Rules::new(),
            extensions: Rules::new(),
            folders: Rules::new(),
            open_folders: Rules::new(),
        };
        for line in NAMES.lines() {
            let mut fields = line.split('\t');
            let (Some(kind), Some(name), Some(icon)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            let rules = match kind {
                "f" => &mut catalog.file_names,
                "e" => &mut catalog.extensions,
                "d" => &mut catalog.folders,
                "o" => &mut catalog.open_folders,
                _ => continue,
            };
            rules.insert(name, icon);
        }
        catalog
    }

    fn icon(&'static self, id: &str) -> Option<&'static Icon> {
        self.icons.get(id)
    }
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(Catalog::load)
}

/// The last part of a path, lower-cased, as the rules are written.
fn base_name(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_lowercase()
}

/// The id of the icon for a file: its whole name if that has a rule, else
/// its longest extension that has one (`d.ts` before `ts`), else a plain page.
fn file_icon_id(catalog: &Catalog, name: &str) -> &'static str {
    if let Some(icon) = catalog.file_names.get(name) {
        return icon;
    }
    name.match_indices('.')
        .filter_map(|(dot, _)| name.get(dot + 1..))
        .find_map(|extension| catalog.extensions.get(extension).copied())
        .unwrap_or(FILE)
}

/// The icon for a file, from its name or path.
#[must_use]
pub fn file_icon(path: &str) -> &'static Icon {
    let catalog = catalog();
    let id = file_icon_id(catalog, &base_name(path));
    catalog
        .icon(id)
        .or_else(|| catalog.icon(FILE))
        .unwrap_or(&icons::FILE)
}

/// The icon for a folder, open or closed, from its name or path.
#[must_use]
pub fn folder_icon(path: &str, open: bool) -> &'static Icon {
    let catalog = catalog();
    let name = base_name(path);
    let closed = catalog
        .folders
        .get(name.as_str())
        .copied()
        .unwrap_or(FOLDER);
    let found = if open {
        catalog
            .open_folders
            .get(name.as_str())
            .and_then(|id| catalog.icon(id))
            .or_else(|| catalog.icon(&format!("{closed}{OPEN_SUFFIX}")))
            .or_else(|| catalog.icon(&format!("{FOLDER}{OPEN_SUFFIX}")))
    } else {
        catalog.icon(closed).or_else(|| catalog.icon(FOLDER))
    };
    found.unwrap_or(&icons::FOLDER)
}

#[cfg(test)]
mod tests {
    use super::{NAME_PREFIX, catalog, file_icon, folder_icon};

    fn id(icon: &rune::Icon) -> &str {
        icon.name.trim_start_matches(NAME_PREFIX)
    }

    #[test]
    fn a_whole_file_name_wins_over_its_extension() {
        assert_eq!(id(file_icon("package.json")), "nodejs");
        assert_eq!(id(file_icon("src/data.json")), "json");
        assert_eq!(id(file_icon("Dockerfile")), "docker");
    }

    #[test]
    fn the_longest_extension_with_a_rule_wins() {
        assert_eq!(id(file_icon("types/index.d.ts")), "typescript-def");
        assert_eq!(id(file_icon("index.ts")), "typescript");
        assert_eq!(id(file_icon("archive.backup.rs")), "rust");
    }

    #[test]
    fn names_are_matched_without_regard_to_case_or_path() {
        assert_eq!(id(file_icon("/tmp/README.MD")), id(file_icon("readme.md")));
        assert_eq!(id(file_icon("C:\\work\\Main.RS")), "rust");
    }

    #[test]
    fn an_unknown_file_gets_the_plain_page() {
        assert_eq!(id(file_icon("notes.zzzunknown")), "file");
        assert_eq!(id(file_icon("LICENSE-of-nothing")), "file");
        assert_eq!(id(file_icon("")), "file");
    }

    #[test]
    fn folders_have_a_closed_and_an_open_icon() {
        assert_eq!(id(folder_icon("src", false)), "folder-src");
        assert_eq!(id(folder_icon("src/", true)), "folder-src-open");
        assert_eq!(id(folder_icon("my-stuff", false)), "folder");
        assert_eq!(id(folder_icon("my-stuff", true)), "folder-open");
    }

    #[test]
    fn every_rule_points_at_an_icon_that_exists() {
        let catalog = catalog();
        let rules = [
            &catalog.file_names,
            &catalog.extensions,
            &catalog.folders,
            &catalog.open_folders,
        ];
        let missing: Vec<_> = rules
            .iter()
            .flat_map(|rules| rules.iter())
            .filter(|(_, icon)| !catalog.icons.contains_key(**icon))
            .take(5)
            .collect();
        assert!(missing.is_empty(), "rules with no icon: {missing:?}");
        assert!(catalog.icons.len() > 1000);
    }
}
