//! The dock's frame: the tab bar, a notice or a question when there is one,
//! and the body of the tab that is showing.

use rune::{El, Icon, LiveRegion, Tx, col, icon, row, spacer};
use rune_kit::headless::{TabItem, Tabs};
use rune_kit::{Button, ButtonVariant};

use super::console;
use super::scripts::ScriptKind;
use super::seams::{Notice, NoticeTone};
use super::state::{Dock, Tab, Terminal, TerminalId};
use super::update::{Msg, update};
use super::{console_view, surface};
use crate::state::AppState;
use crate::strings::terminal as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};

const SETUP_TAB_KEY: &str = "dock-tab-setup";
const KEEP_OPEN_KEY: &str = "dock-keep-open";

/// A press handler that sends the message `make` builds.
pub(super) fn act(make: impl Fn() -> Msg + 'static) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, make())
}

/// The key of a terminal's tab: where focus goes when it leaves the terminal.
pub(super) fn tab_key(id: TerminalId) -> String {
    format!("dock-tab-terminal-{}", id.0)
}

/// The dock for `workspace`: its tab bar alone when collapsed.
#[must_use]
pub fn view(app: &AppState, ui: &Ui, workspace: &str) -> El {
    let state = &app.screens.workspace.terminal;
    let expanded = app.prefs.window.terminal_dock_open;
    let fresh = Dock::default();
    let dock = state.dock(workspace).unwrap_or(&fresh);
    let theme = &ui.theme;
    let frame = col()
        .key("terminal-dock")
        .role("region")
        .label(copy::DOCK)
        .w_full()
        .fill(theme.surface.panel.into())
        .border_sides([size::BORDER, 0.0, 0.0, 0.0], theme.border.hairline.into())
        .child(bar(app, ui, workspace, dock, expanded));
    if !expanded {
        return frame.h(size::DOCK_BAR);
    }
    let mut frame = frame.h(size::DOCK);
    if let Some(notice) = &dock.notice {
        frame = frame.child(notice_line(ui, workspace, notice));
    }
    if let Some(terminal) = dock.closing.and_then(|id| dock.terminal(id)) {
        frame = frame.child(close_question(ui, workspace, terminal));
    }
    frame.child(body(app, ui, workspace, dock))
}

fn bar(app: &AppState, ui: &Ui, workspace: &str, dock: &Dock, expanded: bool) -> El {
    let owner = workspace.to_owned();
    let new_terminal = ui::icon_button(
        &icons::PLUS,
        if dock.can_open_terminal() {
            copy::NEW_TERMINAL
        } else {
            copy::TERMINAL_LIMIT
        },
    )
    .disabled(!dock.can_open_terminal())
    .on_press(move |app: &mut AppState, tx: &mut Tx| {
        update(
            app,
            Msg::OpenTerminal {
                workspace: owner.clone(),
            },
        );
        // Typing can start at once: keys are held until the shell is up.
        let opened = app.screens.workspace.terminal.dock(&owner).map(|dock| dock.tab);
        if let Some(Tab::Terminal(id)) = opened {
            tx.focus_when_shown(surface::screen_key(id), true);
        }
    })
    .build(&ui.kit)
    .key("dock-new-terminal");
    let (glyph, label) = if expanded {
        (&icons::CHEVRON_DOWN, copy::COLLAPSE)
    } else {
        (&icons::CHEVRON_UP, copy::EXPAND)
    };
    let toggle = ui::icon_button(glyph, label)
        .on_press(act(move || Msg::SetExpanded(!expanded)))
        .build(&ui.kit)
        .key("dock-toggle");
    row()
        .key("dock-bar")
        .w_full()
        .h(size::DOCK_BAR)
        .center()
        .gap(space::XS)
        .px(space::MD)
        .child(tabs(app, ui, workspace, dock, expanded))
        .child(new_terminal)
        .child(spacer())
        .child(toggle)
}

/// One tab's place in the list: the name the daemon-free id is built from,
/// and how it is drawn.
struct TabLook {
    tab: Tab,
    id: String,
    key: String,
    label: String,
    glyph: &'static Icon,
    /// The terminal's number, when the tab can be closed.
    closes: Option<(TerminalId, usize)>,
    live: bool,
}

fn looks(app: &AppState, workspace: &str, dock: &Dock) -> Vec<TabLook> {
    let script = |tab, id: &str, label: &str, glyph, live| TabLook {
        tab,
        id: id.to_owned(),
        key: format!("dock-tab-{id}"),
        label: label.to_owned(),
        glyph,
        closes: None,
        live,
    };
    let mut looks = vec![
        script(Tab::Setup, "setup", copy::SETUP, &icons::BOLT, false),
        script(
            Tab::Run,
            "run",
            copy::RUN,
            &icons::PLAY,
            console::run_is_live(app, workspace),
        ),
    ];
    looks.extend(dock.terminals.iter().map(|terminal| TabLook {
        tab: Tab::Terminal(terminal.id),
        id: terminal.id.0.to_string(),
        key: tab_key(terminal.id),
        label: copy::terminal(terminal.number),
        glyph: &icons::TERMINAL,
        closes: Some((terminal.id, terminal.number)),
        live: false,
    }));
    looks
}

fn tab_for(id: &str) -> Tab {
    match id {
        "setup" => Tab::Setup,
        "run" => Tab::Run,
        number => number
            .parse()
            .map_or(Tab::Setup, |number| Tab::Terminal(TerminalId(number))),
    }
}

fn tabs(app: &AppState, ui: &Ui, workspace: &str, dock: &Dock, expanded: bool) -> El {
    let looks = looks(app, workspace, dock);
    // A collapsed dock shows no tab's body, so no tab reads as selected.
    let selected = looks
        .iter()
        .position(|look| look.tab == dock.tab)
        .filter(|_| expanded);
    let owner = workspace.to_owned();
    let mut list = Tabs::new("dock-tabs")
        .label(copy::TABS)
        .tablist(row().center().gap(space::HAIR))
        .selected_opt(selected)
        .on_select(move |app: &mut AppState, _: usize, id: &str| {
            let msg = Msg::Select {
                workspace: owner.clone(),
                tab: tab_for(id),
            };
            update(app, msg);
        });
    for (index, look) in looks.iter().enumerate() {
        let trigger = tab(ui, workspace, look, selected == Some(index));
        list = list.tab(TabItem::new(look.id.clone(), look.label.clone()).trigger(trigger));
    }
    list.build_tablist()
}

fn tab(ui: &Ui, workspace: &str, look: &TabLook, selected: bool) -> El {
    let theme = &ui.theme;
    let ink = if selected {
        theme.text.heading
    } else {
        theme.text.label
    };
    let mut tab = row()
        .key(look.key.clone())
        .center()
        .gap(space::SM)
        .h(size::DOCK_TAB)
        .px(space::MD)
        .radius(radius::SM)
        .hover(theme.overlay.hover.into())
        .child(icon(look.glyph, size::ICON_SM).color(ink.into()))
        .child(ui::label(&look.label, typography::SMALL_STRONG, ink));
    if selected {
        tab = tab.fill(theme.overlay.selected.into());
    }
    if look.live {
        tab = tab.description(copy::RUNNING_HELP).child(
            rune::el()
                .w(size::DOT)
                .h(size::DOT)
                .radius(radius::PILL)
                .fill(theme.status.success.into()),
        );
    }
    let Some((id, number)) = look.closes else {
        return tab;
    };
    let owner = workspace.to_owned();
    tab.child(
        ui::icon_button(&icons::X, &copy::close(number))
            .on_press(move |app: &mut AppState, tx: &mut Tx| {
                let workspace = owner.clone();
                update(app, Msg::Close { workspace, id });
                // Focus follows the answer: the question's safe choice, or
                // the tab the dock fell back to.
                let asking = app
                    .screens
                    .workspace
                    .terminal
                    .dock(&owner)
                    .is_some_and(|dock| dock.closing.is_some());
                tx.focus_when_shown(if asking { KEEP_OPEN_KEY } else { SETUP_TAB_KEY }, true);
            })
            .build(&ui.kit)
            .key(format!("dock-close-terminal-{}", id.0)),
    )
}

// replace with WP-02 toasts
fn notice_line(ui: &Ui, workspace: &str, notice: &Notice) -> El {
    let theme = &ui.theme;
    let (tint, role, live) = match notice.tone {
        NoticeTone::Info => (theme.tint.info, "status", LiveRegion::Polite),
        NoticeTone::Problem => (theme.tint.negative, "alert", LiveRegion::Assertive),
    };
    let owner = workspace.to_owned();
    row()
        .key("dock-notice")
        .w_full()
        .center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::XS)
        .fill(tint.background.into())
        .child(
            ui::label(&notice.text, typography::SMALL, tint.foreground)
                .wrap()
                .grow(1.0)
                .role(role)
                .live_region(live),
        )
        .child(
            ui::icon_button(&icons::X, copy::DISMISS)
                .on_press(act(move || Msg::DismissNotice {
                    workspace: owner.clone(),
                }))
                .build(&ui.kit)
                .key("dock-notice-dismiss"),
        )
}

// replace with WP-02 confirm dialog
fn close_question(ui: &Ui, workspace: &str, terminal: &Terminal) -> El {
    let theme = &ui.theme;
    let question = copy::confirm_close(terminal.number);
    let id = terminal.id;
    let (keep, close) = (workspace.to_owned(), workspace.to_owned());
    row()
        .key("dock-confirm-close")
        .role("group")
        .label(question.clone())
        .w_full()
        .center()
        .gap(space::MD)
        .px(space::LG)
        .py(space::SM)
        .fill(theme.tint.warning.background.into())
        .child(
            ui::label(&question, typography::SMALL, theme.tint.warning.foreground)
                .wrap()
                .grow(1.0),
        )
        .child(
            Button::new(copy::KEEP_OPEN)
                .variant(ButtonVariant::Ghost)
                .on_press(move |app: &mut AppState, tx: &mut Tx| {
                    let workspace = keep.clone();
                    update(app, Msg::KeepOpen { workspace });
                    tx.focus_when_shown(tab_key(id), true);
                })
                .build(&ui.kit)
                .key(KEEP_OPEN_KEY),
        )
        .child(
            Button::new(copy::CLOSE_TERMINAL)
                .variant(ButtonVariant::Danger)
                .on_press(move |app: &mut AppState, tx: &mut Tx| {
                    let workspace = close.clone();
                    update(app, Msg::ConfirmClose { workspace });
                    tx.focus_when_shown(SETUP_TAB_KEY, true);
                })
                .build(&ui.kit)
                .key("dock-confirm-close-yes"),
        )
}

fn body(app: &AppState, ui: &Ui, workspace: &str, dock: &Dock) -> El {
    let shown = match dock.tab {
        Tab::Terminal(id) => dock.terminal(id),
        Tab::Setup | Tab::Run => None,
    };
    match (shown, dock.tab) {
        (Some(terminal), _) => surface::view(ui, workspace, dock, terminal),
        (None, Tab::Run) => console_view::view(app, ui, workspace, dock, ScriptKind::Run),
        (None, _) => console_view::view(app, ui, workspace, dock, ScriptKind::Setup),
    }
}
