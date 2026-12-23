//! The strip: the open file's tab, one tab per chat, then the closed-chats
//! menu and the button for a new chat.
//!
//! It is a real tab list. The arrow keys move along it and show the tab
//! they land on; each tab's mark and queue count are part of its name, so
//! they are heard as well as seen. A tab's close button sits beside the
//! tab, not inside it.

use rune::{El, FocusGroupAxis, FocusGroupMove, Tx, el, icon, row};

use super::super::ChatSummary;
use super::super::model::Pane;
use super::update::{Msg, update};
use super::{closed_menu, model};
use crate::domain::chat::TabMark;
use crate::domain::{ChatId, WorkspaceId};
use crate::state::AppState;
use crate::strings::chat_tabs as copy;
use crate::theme::{Rgba, Theme, radius, size, space, typography};
use crate::ui::{self, Ui, icons, label};

/// What a tab in the strip shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    File,
    Chat(ChatId),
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
        let showing = shown == Some(chat.id);
        order.push(Target::Chat(chat.id));
        slots.push(chat_tab(app, ui, workspace, chat, showing));
        if showing {
            active = model::tab_key(chat.id);
        }
    }
    let list = row()
        .items_center()
        .gap(space::HAIR)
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
        .px(space::SM)
        .child(scroller)
        .child(closed_menu::view(app, ui, workspace))
        .child(new_chat)
        .border_sides([0.0, 0.0, size::BORDER, 0.0], ui.theme.border.hairline.into())
        .key(format!("chat-strip-{}", workspace.0))
}

fn file_tab(ui: &Ui, workspace: WorkspaceId, path: &str, showing: bool) -> El {
    let name = path.rsplit('/').next().unwrap_or(path);
    let glyph = icon(ui::file_icon(path), size::ICON_SM);
    let face = Face {
        key: file_tab_key(workspace),
        name: copy::file_tab_label(name),
        help: path.to_owned(),
        text: name,
        selected: showing,
    };
    let tab = face.build(&ui.theme, Some(glyph), None, send(Msg::ShowFile(workspace)));
    let close = ui::icon_button(&icons::X, copy::CLOSE_FILE)
        .on_press(send(Msg::CloseFile(workspace)))
        .build(&ui.kit)
        .focus_group_item(false)
        .key(format!("chat-tab-file-close-{}", workspace.0));
    row()
        .items_center()
        .child(tab)
        .child(close)
        .key(format!("chat-tab-file-slot-{}", workspace.0))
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
    let badge = (queue > 0).then(|| {
        row()
            .px(space::SM)
            .radius(radius::PILL)
            .fill(theme.overlay.hover.into())
            .child(label(&queue.to_string(), typography::MICRO, theme.text.label))
            .key(format!("chat-tab-queue-{}", id.0))
    });
    let face = Face {
        key: model::tab_key(id),
        name: copy::tab_label(title, mark, queue),
        help: copy::tab_help(title, chat.agent.display_name(), mark),
        text: title,
        selected: showing,
    };
    let select = send(Msg::Select {
        workspace,
        chat: id,
    });
    let tab = face.build(theme, dot, badge, select);
    let close = ui::icon_button(&icons::X, &copy::close_label(title))
        .on_press(send(Msg::Close {
            workspace,
            chat: id,
        }))
        .build(&ui.kit)
        .focus_group_item(false)
        .key(format!("chat-tab-close-{}", id.0));
    row()
        .items_center()
        .child(tab)
        .child(close)
        .key(format!("chat-tab-slot-{}", id.0))
}

/// A mark is a colour and, in the tab's name, a word.
fn mark_color(theme: &Theme, mark: TabMark) -> Option<Rgba> {
    match mark {
        TabMark::None => None,
        TabMark::Working => Some(theme.accent.fill),
        TabMark::NeedsInput => Some(theme.status.warning),
        TabMark::Finished => Some(theme.text.faint),
    }
}

/// One tab's face: what the file tab and a chat's tab have in common.
struct Face<'a> {
    key: String,
    /// What a screen reader says.
    name: String,
    /// What resting on the tab shows.
    help: String,
    text: &'a str,
    selected: bool,
}

impl Face<'_> {
    fn build(
        self,
        theme: &Theme,
        lead: Option<El>,
        trail: Option<El>,
        on_press: impl Fn(&mut AppState) + 'static,
    ) -> El {
        let (ink, style) = if self.selected {
            (theme.text.heading, typography::SMALL_STRONG)
        } else {
            (theme.text.label, typography::SMALL)
        };
        let text = label(self.text, style, ink).truncate().shrink().min_w(0.0);
        let face = row()
            .h(size::ICON_BUTTON)
            .min_w(size::CHAT_TAB_MIN)
            .max_w(size::CHAT_TAB_MAX)
            .items_center()
            .gap(space::SM)
            .px(space::MD)
            .radius(radius::SM)
            .children(lead)
            .child(text)
            .children(trail);
        let face = if self.selected {
            face.fill(theme.overlay.selected.into())
        } else {
            face.hover(theme.overlay.hover.into())
        };
        face.role("tab")
            .label(self.name)
            .help(self.help)
            .a11y_selected(self.selected)
            .focusable(true)
            .on_press(on_press)
            .key(self.key)
    }
}
