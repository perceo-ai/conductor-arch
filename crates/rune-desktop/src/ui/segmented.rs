//! The one segmented control, and the tab strip built on it. Both are a row
//! of choices with exactly one current; the arrow keys move between them.

use rune::{El, Icon, Tx};
use rune_kit::SegmentedControl;

use super::Ui;
use crate::state::AppState;

/// A row of mutually exclusive choices.
pub struct Segments {
    key: String,
    label: String,
    options: Vec<(String, Option<&'static Icon>)>,
    selected: Option<usize>,
    tabs: bool,
    icon_only: bool,
    fit: bool,
}

impl Segments {
    /// A segmented control: a compact switch between a few modes. `label`
    /// is what a screen reader calls the group.
    #[must_use]
    pub fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            options: Vec::new(),
            selected: None,
            tabs: false,
            icon_only: false,
            fit: false,
        }
    }

    /// A tab strip: the same control, announced as tabs, for switching the
    /// view below it.
    #[must_use]
    pub fn tabs(key: &str, label: &str) -> Self {
        Self {
            tabs: true,
            ..Self::new(key, label)
        }
    }

    #[must_use]
    pub fn option(mut self, label: &str) -> Self {
        self.options.push((label.to_owned(), None));
        self
    }

    #[must_use]
    pub fn icon_option(mut self, label: &str, icon: &'static Icon) -> Self {
        self.options.push((label.to_owned(), Some(icon)));
        self
    }

    /// Show only the icons. Each label stays as the segment's name and
    /// tooltip, so every option needs an icon.
    #[must_use]
    pub const fn icon_only(mut self) -> Self {
        self.icon_only = true;
        self
    }

    /// Make every segment as wide as the longest label needs, so a long
    /// word is not cut short. A tab strip always does.
    #[must_use]
    pub const fn fit(mut self) -> Self {
        self.fit = true;
        self
    }

    #[must_use]
    pub const fn selected(mut self, index: usize) -> Self {
        self.selected = Some(index);
        self
    }

    /// Segments are keyed `<key>-<index>`.
    pub fn build(self, ui: &Ui, on_pick: impl Fn(&mut AppState, usize) + Clone + 'static) -> El {
        let labels: Vec<&str> = self
            .options
            .iter()
            .map(|(label, _)| label.as_str())
            .collect();
        let icons: Vec<Option<&'static Icon>> =
            self.options.iter().map(|(_, icon)| *icon).collect();
        let control = SegmentedControl::new(&labels, self.selected)
            .key(&self.key)
            .label(&self.label)
            .icons(&icons)
            .icon_only(self.icon_only)
            .on_pick(move |app: &mut AppState, index, _: &mut Tx| on_pick(app, index));
        let control = (0..labels.len()).fold(control, |control, index| {
            let control = control.segment_key(index, format!("{}-{index}", self.key));
            match (self.icon_only, labels.get(index)) {
                (true, Some(label)) => control.help(index, *label),
                _ => control,
            }
        });
        if self.tabs {
            control.as_tabs().fit().build(&ui.kit)
        } else if self.fit {
            control.fit().build(&ui.kit)
        } else {
            control.build(&ui.kit)
        }
    }
}
