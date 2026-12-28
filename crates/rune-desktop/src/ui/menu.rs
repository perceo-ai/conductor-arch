//! The one menu. A [`Menu`] drops from a trigger; [`context`] opens the same
//! menu where a row was right-clicked (or under it, from the Menu key or
//! Shift+F10). Both take focus when they open, move with the arrow keys and
//! by typing, close on Escape or an outside press, and give focus back.
//! An [`Item`] can carry a menu of its own ([`Item::context`]), opened the
//! same two ways.

use std::rc::Rc;

use rune::{El, Icon, PointerPress, Tx};
use rune_kit::{Kit, Placement};

use super::Ui;
use super::overlay::{self, Action, CONTEXT_MENU_KEY, Msg};
use crate::state::AppState;

/// What an item's own menu holds, asked for when it opens.
type Context = Rc<dyn Fn(&AppState) -> Vec<Entry>>;

/// One row of a menu.
pub enum Entry {
    Item(Item),
    Separator,
    /// A quiet label above a group of items.
    Heading(String),
}

/// How a menu item reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ItemTone {
    #[default]
    Normal,
    /// Removes or discards something.
    Destructive,
}

/// Something a person can choose from a menu.
pub struct Item {
    key: String,
    label: String,
    icon: Option<&'static Icon>,
    description: Option<String>,
    shortcut: Option<String>,
    tone: ItemTone,
    disabled: bool,
    checked: Option<bool>,
    action: Action,
    copies: Option<Rc<str>>,
    context: Option<Context>,
    /// The entries of the submenu beside it; empty for a plain item.
    submenu: Vec<Entry>,
}

impl Item {
    /// `key` names the item inside its menu: the element is keyed
    /// `<menu key>-<key>`.
    pub fn new(key: &str, label: &str, run: impl Fn(&mut AppState) + 'static) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            icon: None,
            description: None,
            shortcut: None,
            tone: ItemTone::Normal,
            disabled: false,
            checked: None,
            action: overlay::action(run),
            copies: None,
            context: None,
            submenu: Vec::new(),
        }
    }

    /// An item of a [`context`] menu with a submenu beside it, for what is
    /// chosen too seldom to be in the menu itself.
    #[must_use]
    pub fn submenu(key: &str, label: &str, entries: Vec<Entry>) -> Self {
        let mut item = Self::new(key, label, |_| {});
        item.submenu = entries;
        item
    }

    /// Give the item a menu of its own: what can be done to the thing the
    /// item names, without choosing it first. A right-click on the item
    /// opens it, and so do the Menu key and Shift+F10 while the item has
    /// focus. It takes the place of the menu the item is in. `entries` is
    /// asked for the items each time; returning none opens nothing.
    #[must_use]
    pub fn context(mut self, entries: impl Fn(&AppState) -> Vec<Entry> + 'static) -> Self {
        self.context = Some(Rc::new(entries));
        self
    }

    /// Put `text` on the clipboard when chosen, before the item's own
    /// action runs.
    #[must_use]
    pub fn copies(mut self, text: String) -> Self {
        self.copies = Some(text.into());
        self
    }

    #[must_use]
    pub const fn icon(mut self, icon: &'static Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A second, quieter line under the label. It wraps.
    #[must_use]
    pub fn description(mut self, text: &str) -> Self {
        self.description = Some(text.to_owned());
        self
    }

    /// The keys that do the same thing, shown at the trailing edge.
    #[must_use]
    pub fn shortcut(mut self, shortcut: &str) -> Self {
        self.shortcut = Some(shortcut.to_owned());
        self
    }

    #[must_use]
    pub const fn destructive(mut self) -> Self {
        self.tone = ItemTone::Destructive;
        self
    }

    /// Shown but not choosable.
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draw a check mark when `on`; leaves room for one when not.
    #[must_use]
    pub const fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    /// `open` is the item of this menu whose submenu shows.
    fn into_kit(self, menu_key: &str, open: Option<&str>) -> rune_kit::MenuItem {
        if !self.submenu.is_empty() {
            return self.into_kit_submenu(menu_key, open);
        }
        let owner = menu_key.to_owned();
        let action = self.action;
        let copies = self.copies;
        let item = rune_kit::MenuItem::new(self.label)
            .key(format!("{menu_key}-{}", self.key))
            .danger(self.tone == ItemTone::Destructive)
            .aria_disabled(self.disabled)
            .on_select_tx(move |app: &mut AppState, tx: &mut Tx| {
                overlay::update(app, Msg::Close(owner.clone()));
                if let Some(text) = &copies {
                    tx.copy(text.to_string());
                }
                action(app);
            });
        let item = match self.icon {
            Some(icon) => item.icon(icon),
            None => item,
        };
        let item = match self.description {
            Some(text) => item.description(text).wrap(true),
            None => item,
        };
        let item = match self.shortcut {
            Some(shortcut) => item.shortcut(shortcut),
            None => item,
        };
        match self.checked {
            Some(on) => item.checked(on),
            None => item,
        }
    }

    fn into_kit_submenu(self, menu_key: &str, open: Option<&str>) -> rune_kit::MenuItem {
        let shows = open == Some(self.key.as_str());
        let entries = self
            .submenu
            .into_iter()
            .map(|entry| entry.into_kit(menu_key))
            .collect();
        let key = self.key.clone();
        let item = rune_kit::MenuItem::new(self.label)
            .key(format!("{menu_key}-{}", self.key))
            .aria_disabled(self.disabled)
            .submenu(entries, shows)
            .on_submenu(move |app: &mut AppState, open| {
                overlay::update(app, Msg::Submenu(open.then(|| key.clone())));
            });
        match self.icon {
            Some(icon) => item.icon(icon),
            None => item,
        }
    }
}

impl From<Item> for Entry {
    fn from(item: Item) -> Self {
        Self::Item(item)
    }
}

fn fill(
    menu: rune_kit::Menu,
    key: &str,
    entries: Vec<Entry>,
    submenu: Option<&str>,
) -> rune_kit::Menu {
    entries.into_iter().fold(menu, |menu, entry| match entry {
        Entry::Item(item) => menu.item(item.into_kit(key, submenu)),
        Entry::Separator => menu.separator(),
        Entry::Heading(text) => menu.group_label(text),
    })
}

/// A menu that drops from a trigger.
pub struct Menu {
    key: String,
    label: String,
    entries: Vec<Entry>,
    placement: Placement,
    on_open: Option<Action>,
}

impl Menu {
    /// `label` is what a screen reader calls the menu.
    #[must_use]
    pub fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            entries: Vec::new(),
            placement: Placement::BottomStart,
            on_open: None,
        }
    }

    /// Run this as the menu opens, before it shows: to read what it lists.
    #[must_use]
    pub fn on_open(mut self, run: impl Fn(&mut AppState) + 'static) -> Self {
        self.on_open = Some(overlay::action(run));
        self
    }

    #[must_use]
    pub fn entry(mut self, entry: impl Into<Entry>) -> Self {
        self.entries.push(entry.into());
        self
    }

    #[must_use]
    pub fn entries(mut self, entries: impl IntoIterator<Item = Entry>) -> Self {
        self.entries.extend(entries);
        self
    }

    /// Where the menu sits against its trigger. It flips to stay inside the
    /// window either way.
    #[must_use]
    pub const fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// Returns the trigger, wired to open the menu; the open menu goes to
    /// the overlay layer. `trigger` is a button; it is keyed `<key>-button`
    /// and gets focus back when the menu closes. Press `<key>-trigger`, the
    /// wrapper around it, to open the menu.
    pub fn build(self, app: &AppState, ui: &mut Ui, trigger: El) -> El {
        let button = format!("{}-button", self.key);
        let contexts = self.contexts();
        let (key, on_open) = (self.key.clone(), self.on_open);
        let toggle = move |app: &mut AppState| {
            if let Some(run) = &on_open
                && !app.overlays.is_open(&key)
            {
                run(app);
            }
            overlay::update(app, Msg::TogglePopup(key.clone()));
        };
        let menu = rune_kit::Menu::new(&self.key)
            .label(self.label)
            .trigger(trigger.key(button.clone()))
            .focus_return(button.clone())
            .placement(self.placement)
            .open(app.overlays.is_open(&self.key))
            .on_toggle(toggle)
            .on_close(overlay::close(&self.key));
        let drawn = ui.overlays.len();
        let trigger = fill(menu, &self.key, self.entries, None).build(&ui.kit, &mut ui.overlays);
        // The kit draws the rows, and they take no handler of their own.
        // The open menu's surface, the last thing the kit put in the overlay
        // layer, hears a secondary press on any of them.
        if !contexts.is_empty()
            && ui.overlays.len() > drawn
            && let Some(surface) = ui.overlays.pop()
        {
            ui.overlays.push(with_contexts(surface, contexts, button));
        }
        trigger
    }

    /// The trigger of the menu under `key`, for a view that cannot reach the
    /// overlay layer (a row of a virtual list). Pair it with
    /// [`Self::overlay`], drawn under the same key where the layer is.
    /// `trigger` is keyed as in [`Self::build`].
    pub fn trigger(key: &str, app: &AppState, kit: &Kit, trigger: El) -> El {
        rune_kit::Menu::new(key)
            .trigger(trigger.key(format!("{key}-button")))
            .open(app.overlays.is_open(key))
            .on_toggle(overlay::toggle(key))
            .build_trigger(kit)
    }

    /// Draw the menu, when it is open, for a trigger made by
    /// [`Self::trigger`]. Its items cannot have a menu of their own.
    pub fn overlay(self, app: &AppState, ui: &mut Ui) {
        let menu = rune_kit::Menu::new(&self.key)
            .label(self.label)
            .focus_return(format!("{}-button", self.key))
            .placement(self.placement)
            .open(app.overlays.is_open(&self.key))
            .on_close(overlay::close(&self.key));
        fill(menu, &self.key, self.entries, None).build_overlay(&ui.kit, &mut ui.overlays);
    }

    /// The items with a menu of their own: element key, label, entries.
    fn contexts(&self) -> Vec<(String, String, Context)> {
        self.entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Item(item) => item.context.clone().map(|context| {
                    (
                        format!("{}-{}", self.key, item.key),
                        item.label.clone(),
                        context,
                    )
                }),
                Entry::Separator | Entry::Heading(_) => None,
            })
            .collect()
    }
}

/// Open the menu of the item the press was on. A press with the pointer
/// gives its item the focus first, and the Menu key and Shift+F10 act on
/// the item that has it, so the item with focus is the one meant. Focus
/// goes back to `opener` when that menu closes.
fn with_contexts(surface: El, contexts: Vec<(String, String, Context)>, opener: String) -> El {
    surface.on_secondary_press(move |app: &mut AppState, at: PointerPress, tx: &mut Tx| {
        let Some((_, label, entries)) = tx
            .focused()
            .and_then(|focused| contexts.iter().find(|(key, ..)| key == focused))
        else {
            return;
        };
        let menu = ContextMenu::new(label, at, entries(app)).opener(&opener);
        overlay::update(app, Msg::OpenContextMenu(menu));
    })
}

/// A menu waiting to be drawn at a point: what [`context`] opens.
pub struct ContextMenu {
    label: String,
    entries: Vec<Entry>,
    at: PointerPress,
    opener: Option<String>,
    /// The item whose submenu shows.
    submenu: Option<String>,
}

impl ContextMenu {
    #[must_use]
    pub fn new(label: &str, at: PointerPress, entries: Vec<Entry>) -> Self {
        Self {
            label: label.to_owned(),
            entries,
            at,
            opener: None,
            submenu: None,
        }
    }

    /// The key of the element focus goes back to when the menu closes.
    #[must_use]
    pub fn opener(mut self, key: &str) -> Self {
        self.opener = Some(key.to_owned());
        self
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Show the submenu of the item with this key, or none.
    pub(super) fn show_submenu(&mut self, item: Option<String>) {
        self.submenu = item;
    }
}

/// Give `target` a context menu. `entries` is asked for the items each time
/// the menu opens, so they reflect the state at that moment; returning none
/// opens nothing. `opener` is `target`'s key, which gets focus back.
///
/// A right-click opens the menu at the pointer. The Menu key and Shift+F10
/// open it at the focused element.
pub fn context(
    target: El,
    opener: &str,
    label: &str,
    entries: impl Fn(&AppState) -> Vec<Entry> + 'static,
) -> El {
    let opener = opener.to_owned();
    let label = label.to_owned();
    target.on_secondary_press(move |app: &mut AppState, at: PointerPress, _: &mut Tx| {
        let menu = ContextMenu::new(&label, at, entries(app)).opener(&opener);
        overlay::update(app, Msg::OpenContextMenu(menu));
    })
}

/// Draw the open context menu into the overlay layer. The entries are moved
/// out of the state for this frame's elements and rebuilt by the opener the
/// next time the menu opens, so the host takes them by value from a clone
/// of the action handles.
pub(super) fn draw_context(menu: &ContextMenu, ui: &mut Ui) {
    let built = rune_kit::Menu::new(CONTEXT_MENU_KEY)
        .label(menu.label.clone())
        .at(menu.at.x, menu.at.y)
        .open(true)
        .on_close(overlay::close(CONTEXT_MENU_KEY));
    let built = match &menu.opener {
        Some(opener) => built.focus_return(opener.clone()),
        None => built,
    };
    let entries = menu.entries.iter().map(Entry::duplicate).collect();
    fill(built, CONTEXT_MENU_KEY, entries, menu.submenu.as_deref())
        .build_overlay(&ui.kit, &mut ui.overlays);
}

impl Entry {
    /// The entry as a row of a submenu, which has no submenus itself.
    fn into_kit(self, menu_key: &str) -> rune_kit::MenuEntry {
        match self {
            Self::Item(item) => rune_kit::MenuEntry::item(item.into_kit(menu_key, None)),
            Self::Separator => rune_kit::MenuEntry::Separator,
            Self::Heading(text) => rune_kit::MenuEntry::Label(text),
        }
    }

    /// A second handle on the same entry. Actions are shared, not copied.
    fn duplicate(&self) -> Self {
        match self {
            Self::Item(item) => Self::Item(Item {
                key: item.key.clone(),
                label: item.label.clone(),
                icon: item.icon,
                description: item.description.clone(),
                shortcut: item.shortcut.clone(),
                tone: item.tone,
                disabled: item.disabled,
                checked: item.checked,
                action: item.action.clone(),
                copies: item.copies.clone(),
                context: item.context.clone(),
                submenu: item.submenu.iter().map(Self::duplicate).collect(),
            }),
            Self::Separator => Self::Separator,
            Self::Heading(text) => Self::Heading(text.clone()),
        }
    }
}
