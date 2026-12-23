//! Search over the sections and every row in them. A result opens its
//! section and scrolls to its row.
//!
//! The index is built from the same tables the sections draw from, so a
//! row cannot be on the page and missing from search.

use rune::{El, col};
use rune_kit::shell::SidebarRow;

use super::{Section, advanced, appearance, general, jump, repository};
use crate::screens::host_setup;
use crate::strings::settings as copy;
use crate::theme::{space, typography};
use crate::ui::{Ui, empty_state, icons, label};

/// One thing search can find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub section: Section,
    /// The row's id, or `None` for the section itself.
    pub row: Option<&'static str>,
    pub title: &'static str,
    pub detail: &'static str,
}

impl Entry {
    #[must_use]
    pub const fn row(section: Section, id: &'static str, title: &'static str, detail: &'static str) -> Self {
        Self {
            section,
            row: Some(id),
            title,
            detail,
        }
    }
}

/// Everything search looks through: each section, then its rows.
#[must_use]
pub fn index() -> Vec<Entry> {
    let mut entries = Vec::new();
    for section in Section::ALL {
        entries.push(Entry {
            section,
            row: None,
            title: section.title(),
            detail: "",
        });
        match section {
            Section::General => entries.extend(general::entries()),
            Section::Repository => entries.extend(repository::entries()),
            Section::Advanced => entries.extend(advanced::entries()),
            Section::Appearance => entries.extend(appearance::entries()),
            Section::Machines | Section::Agents | Section::Usage => {}
        }
        // A card is found by what it is called and is for, and opens the
        // section it is in.
        let cards = section.host().map_or(&[][..], host_setup::Section::topics);
        entries.extend(cards.iter().map(|(title, detail)| Entry {
            section,
            row: None,
            title,
            detail,
        }));
        if section == Section::Advanced {
            let (title, detail) = host_setup::Section::UPDATE_TOPIC;
            entries.push(Entry { section, row: None, title, detail });
        }
    }
    entries
}

/// The entries whose title or description contains every word of `query`,
/// ignoring case. Title matches come first.
#[must_use]
pub fn find(query: &str) -> Vec<Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let has_all = |text: &str| {
        let text = text.to_lowercase();
        words.iter().all(|word| text.contains(word.as_str()))
    };
    let (in_title, elsewhere): (Vec<Entry>, Vec<Entry>) = index()
        .into_iter()
        .filter(|entry| {
            has_all(&[entry.title, entry.detail, entry.section.title()].join("\n"))
        })
        .partition(|entry| has_all(entry.title));
    in_title.into_iter().chain(elsewhere).collect()
}

/// The key of the result at `index`.
#[must_use]
pub fn result_key(index: usize) -> String {
    format!("settings-result-{index}")
}

pub fn results(ui: &Ui, query: &str) -> El {
    let found = find(query);
    if found.is_empty() {
        return empty_state(ui, &icons::SEARCH, copy::NO_RESULTS, copy::NO_RESULTS_DETAIL)
            .key("settings-no-results");
    }
    let count = label(
        &copy::results(found.len()),
        typography::SMALL,
        ui.theme.text.label,
    )
    .role("status")
    .live_region(rune::LiveRegion::Polite)
    .key("settings-result-count");
    let rows = found.iter().enumerate().map(|(index, entry)| {
        SidebarRow::new(entry.title)
            .icon(entry.section.icon())
            .subtitle(match entry.row {
                Some(_) => copy::result_in(entry.section.title()),
                None => entry.section.title().to_owned(),
            })
            .on_select(jump(entry.section, entry.row))
            .build(&ui.kit)
            .key(result_key(index))
    });
    col()
        .w_full()
        .gap(space::MD)
        .child(count)
        .child(
            col()
                .w_full()
                .role("list")
                .label(copy::RESULTS)
                .children(rows.collect::<Vec<El>>())
                .key("settings-results"),
        )
}
