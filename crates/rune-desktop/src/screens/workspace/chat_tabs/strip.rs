//! The strip: the open file's tab, one tab per chat, then the closed-chats
//! menu and the button for a new chat.
//!
//! It is a real tab list. The arrow keys move along it and show the tab
//! they land on; each tab's mark and queue count are part of its name, so
//! they are heard as well as seen.
//!
//! A tab is marked as the Electron app marks it: a dot when its agent
//! waits on an answer, a red one when it stopped and will not go on by
//! itself, a quieter one when a turn ended unseen, and nothing while the
//! agent works.
//!
//! A tab is one compact shell, as in the Electron app: its title, cut short
//! when it is long, and its close button inside it at the end. The button
//! shows once the pointer or the keyboard reaches the tab, and always on
//! the tab on show. To a screen reader the title is the tab and the button
//! is a button after it: a button inside a tab would not be reachable.

use rune::{El, FocusGroupAxis, FocusGroupMove, Tx, col, el, icon, row};
use rune_kit::ControlSize;

use super::super::{ChatSummary, composer};
use super::super::model::Pane;
use super::update::{Msg, update};
use super::{closed_menu, model};
use crate::domain::chat::TabMark;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::theme::{Motion, Rgba, Theme, radius, size, space, typography};
use crate::ui::{self, Ui, icons, label};

/// What a tab in the strip shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    File,
    Chat(ChatId),
    Subagent(ChatId, String),
}

fn send(msg: Msg) -> impl Fn(&mut AppState) + 'static {
    move |app| update(app, msg.clone())
}

#[must_use]
pub fn file_tab_key(workspace: WorkspaceId) -> String {
    format!("chat-tab-file-{}", workspace.0)
}

pub fn view(app: &AppState, ui: &mut Ui, pane: &Pane<'_>) -> El {
    let workspace = pane.facts.id;
    let name = &pane.facts.name;
    let file_showing = model::file_showing(app, workspace, name);
    let shown = model::selected(app, workspace)
        .map(|chat| chat.id)
        .filter(|_| !file_showing);

    let mut order = Vec::new();
    let mut slots = Vec::new();
    let mut active = String::new();
    if let Some(file) = &app.screens.workspace.file_tab.tab(name).open {
        order.push(Target::File);
        slots.push(file_tab(ui, workspace, &file.path, file_showing));
        if file_showing {
            active = file_tab_key(workspace);
        }
    }
    for chat in model::open_chats(app, workspace) {
        let subagents = app.screens.workspace.chat_tabs.subagents.get(&chat.id);
        let in_front = subagents.and_then(|subagents| subagents.showing.as_deref());
        let on_chat = shown == Some(chat.id);
        let showing = on_chat && in_front.is_none();
        order.push(Target::Chat(chat.id));
        slots.push(chat_tab(app, ui, workspace, chat, showing));
        if showing {
            active = model::tab_key(chat.id);
        }
        for (row, task) in subagents.iter().flat_map(|subagents| &subagents.open) {
            let showing = on_chat && in_front == Some(row.as_str());
            order.push(Target::Subagent(chat.id, row.clone()));
            slots.push(subagent_tab(ui, chat.id, row, task, showing));
            if showing {
                active = model::subagent_key(row);
            }
        }
    }
    let list = row()
        .items_center()
        .children(slots)
        .role("tablist")
        .label(copy::TABS_LABEL)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(true)
        .focus_group_active(active)
        // Arrow keys move along the tabs and show the one they land on.
        .on_focus_group_move(move |app: &mut AppState, moved: FocusGroupMove, _: &mut Tx| {
            match order.get(moved.index) {
                Some(Target::File) => update(app, Msg::ShowFile(workspace)),
                Some(Target::Chat(chat)) => update(
                    app,
                    Msg::Select {
                        workspace,
                        chat: *chat,
                    },
                ),
                Some(Target::Subagent(chat, row)) => update(
                    app,
                    Msg::ShowSubagent {
                        chat: *chat,
                        row: row.clone(),
                    },
                ),
                None => {}
            }
        })
        .key(format!("chat-tabs-{}", workspace.0));
    // More tabs than fit scroll sideways; the two buttons stay put.
    let scroller = row()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .items_center()
        .scroll_x()
        .child(list)
        .key(format!("chat-tabs-scroll-{}", workspace.0));
    let new_chat = ui::icon_button(&icons::PLUS, copy::NEW_CHAT)
        .on_press(send(Msg::New {
            workspace,
            agent: None,
        }))
        .build(&ui.kit)
        .key(format!("chat-new-{}", workspace.0));
    row()
        .w_full()
        .h(size::CHAT_TAB_BAR)
        .items_center()
        .gap(space::XS)
        .pl(space::MD)
        .pr(space::SM)
        .child(scroller)
        .child(closed_menu::view(app, ui, workspace))
        .child(new_chat)
        .border_sides([0.0, 0.0, size::BORDER, 0.0], ui.theme.border.hairline.into())
        .key(format!("chat-strip-{}", workspace.0))
}

fn file_tab(ui: &Ui, workspace: WorkspaceId, path: &str, showing: bool) -> El {
    let name = path.rsplit('/').next().unwrap_or(path);
    let glyph = icon(ui::file_icon(path), size::ICON_SM);
    let shell = Shell {
        key: format!("chat-tab-file-slot-{}", workspace.0),
        tab: file_tab_key(workspace),
        name: copy::file_tab_label(name),
        help: path.to_owned(),
        text: name,
        selected: showing,
        close: Close {
            key: format!("chat-tab-file-close-{}", workspace.0),
            label: copy::CLOSE_FILE.to_owned(),
        },
    };
    shell.build(
        ui,
        (Some(glyph), Vec::new()),
        send(Msg::ShowFile(workspace)),
        send(Msg::CloseFile(workspace)),
    )
}

fn chat_tab(
    app: &AppState,
    ui: &Ui,
    workspace: WorkspaceId,
    chat: &ChatSummary,
    showing: bool,
) -> El {
    let theme = &ui.theme;
    let id = chat.id;
    let title = model::named(&chat.title);
    let mark = model::facts(app, id, showing).mark();
    let queue = model::queued(app, id);
    let dot = mark_color(theme, mark).map(|color| {
        el().size(size::DOT, size::DOT)
            .radius(radius::PILL)
            .fill(color.into())
            .key(format!("chat-tab-mark-{}", id.0))
    });
    // The chat on show has its message right under it.
    let unsent = !showing && composer::has_draft(app, workspace, id);
    let pencil = unsent.then(|| {
        icon(&icons::PENCIL, size::ICON_SM)
            .color(theme.text.faint.into())
            .a11y_hidden()
            .key(format!("chat-tab-unsent-{}", id.0))
    });
    let badge = (queue > 0).then(|| {
        row()
            .px(space::SM)
            .radius(radius::PILL)
            .fill(theme.overlay.hover.into())
            .child(label(&queue.to_string(), typography::MICRO, theme.text.label))
            .key(format!("chat-tab-queue-{}", id.0))
    });
    let shell = Shell {
        key: model::shell_key(id),
        tab: model::tab_key(id),
        name: copy::tab_label(title, mark, queue, unsent),
        help: copy::tab_help(title, chat.agent.display_name(), mark, unsent),
        text: title,
        selected: showing,
        close: Close {
            key: format!("chat-tab-close-{}", id.0),
            label: copy::close_label(title),
        },
    };
    let select = send(Msg::Select {
        workspace,
        chat: id,
    });
    let close = send(Msg::Close {
        workspace,
        chat: id,
    });
    let ends = pencil.into_iter().chain(badge).collect();
    shell.build(ui, (dot, ends), select, close)
}

/// A subagent's tab, after the tab of the chat it works for.
fn subagent_tab(ui: &Ui, chat: ChatId, row: &str, task: &str, showing: bool) -> El {
    let shell = Shell {
        key: format!("chat-tab-subagent-slot-{row}"),
        tab: model::subagent_key(row),
        name: copy::subagent_tab_label(task),
        help: copy::subagent_tab_label(task),
        text: task,
        selected: showing,
        close: Close {
            key: format!("chat-tab-subagent-close-{row}"),
            label: copy::close_label(task),
        },
    };
    let glyph = icon(&icons::USERS, size::ICON_SM);
    let row = row.to_owned();
    shell.build(
        ui,
        (Some(glyph), Vec::new()),
        send(Msg::ShowSubagent { chat, row: row.clone() }),
        send(Msg::CloseSubagent { chat, row }),
    )
}

/// A mark is a colour and, in the tab's name, a word. Work under way has
/// no dot, as in the Electron app; the tab's name still says it.
fn mark_color(theme: &Theme, mark: TabMark) -> Option<Rgba> {
    match mark {
        TabMark::None | TabMark::Working => None,
        TabMark::NeedsInput => Some(theme.status.warning),
        TabMark::Stopped(_) => Some(theme.status.error),
        TabMark::Finished => Some(theme.text.faint),
    }
}

/// A tab's close button: its key and what it is called.
struct Close {
    key: String,
    label: String,
}

/// One tab's shell: what the file tab and a chat's tab have in common.
struct Shell<'a> {
    /// The shell's own key.
    key: String,
    /// The key of the tab inside it.
    tab: String,
    /// What a screen reader says.
    name: String,
    /// What resting on the tab shows.
    help: String,
    text: &'a str,
    selected: bool,
    close: Close,
}

impl Shell<'_> {
    /// `ends` is what stands before the title and after it.
    fn build(
        self,
        ui: &Ui,
        ends: (Option<El>, Vec<El>),
        on_press: impl Fn(&mut AppState) + 'static,
        on_close: impl Fn(&mut AppState) + 'static,
    ) -> El {
        let theme = &ui.theme;
        let (lead, trail) = ends;
        let ink = if self.selected {
            theme.text.heading
        } else {
            theme.text.label
        };
        let text = label(self.text, typography::BODY, ink)
            .truncate()
            .shrink()
            .min_w(0.0);
        let tab = row()
            .h_full()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .items_center()
            .gap(space::XS)
            .pl(space::SM)
            .children(lead)
            .child(text)
            .children(trail)
            .role("tab")
            .label(self.name)
            .help(self.help)
            .a11y_selected(self.selected)
            .focusable(true)
            .press_fill(theme.overlay.selected.into())
            .on_press(on_press)
            .key(self.tab);
        let close = ui::icon_button(&icons::X, &self.close.label)
            // The small glyph in a full-size button: the Electron app's
            // button was 18 points, under the 24 a pointer target needs.
            .control_size(ControlSize::Small)
            .side(size::ICON_BUTTON)
            .on_press(on_close)
            .build(&ui.kit)
            .focus_group_item(false)
            .key(self.close.key);
        // Out of the way until the tab is pointed at, reached with the
        // keyboard, or on show.
        let close = row().items_center().pl(space::HAIR).pr(space::XS).child(close);
        let close = if self.selected {
            close.opacity(Motion::QUIET_OPACITY)
        } else {
            close.group_opacity(0.0, Motion::QUIET_OPACITY)
        };
        // The rule under the tab on show. Every tab keeps its place, so
        // showing another one moves no title.
        let rule = el().w_full().h(size::CHAT_TAB_RULE).radius(radius::XS);
        let rule = if self.selected {
            rule.fill(theme.accent.fill.into())
        } else {
            rule
        };
        let shell = col()
            .h(size::CHAT_TAB_BAR)
            .max_w(size::CHAT_TAB_MAX)
            .pt(size::CHAT_TAB_RULE)
            .child(
                row()
                    .grow(1.0)
                    .min_h(0.0)
                    .items_center()
                    .child(tab)
                    .child(close),
            )
            .child(row().w_full().px(space::SM).child(rule))
            .hover_group();
        let shell = if self.selected {
            shell
        } else {
            shell.hover(theme.overlay.hover.into())
        };
        shell.key(self.key)
    }
}
