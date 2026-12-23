use archductor_core::workspace_intel::ContextAttachment;
use rune::{El, Icon, col, icon, row};
use rune_kit::{Button, ButtonVariant};

use super::super::{Read, chrome};
use super::{Msg, State, update};
use crate::domain::context::{ContextKind, ContextSource};
use crate::state::AppState;
use crate::strings::context as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Select, StatusTone, Ui, icons, label};

fn send(workspace: &str, msg: Msg) -> impl Fn(&mut AppState) + Clone + 'static {
    let workspace = workspace.to_owned();
    move |app| update(app, &workspace, msg.clone())
}

fn kind_look(kind: &ContextKind) -> (&'static Icon, &str) {
    match kind {
        ContextKind::Note => (&icons::FILE_TEXT, copy::NOTE),
        ContextKind::File => (&icons::FILE, copy::FILE),
        ContextKind::Summary => (&icons::BRAIN, copy::SUMMARY),
        ContextKind::ContextPack => (&icons::PAPERCLIP, copy::CONTEXT_PACK),
        ContextKind::Memory => (&icons::CLOUD, copy::MEMORY),
        ContextKind::Unknown(name) => (&icons::PAPERCLIP, name),
    }
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let state = &app.screens.workspace.panels.of(workspace).context;
    let body = match state.list.read() {
        Read::Loading => chrome::loading(ui, "context-loading"),
        Read::Failed(reason) => chrome::failed(ui, "context-failed", reason, send(workspace, Msg::Load)),
        Read::Ready { value, stale } => {
            // Only what was added here is shown; other sources are not
            // connected yet.
            let rows: Vec<El> = value
                .iter()
                .filter(|attachment| ContextSource::parse(&attachment.source) == ContextSource::Local)
                .map(|attachment| attachment_row(ui, state, workspace, attachment))
                .collect();
            let list = if rows.is_empty() {
                chrome::empty(ui, "context-empty", &icons::PAPERCLIP, copy::EMPTY, copy::EMPTY_DETAIL)
            } else {
                chrome::list("context", copy::LIST, rows)
            };
            let notice =
                stale.map(|reason| chrome::stale(ui, "context-stale", reason, send(workspace, Msg::Load)));
            col().w_full().gap(space::LG).children(notice).child(list)
        }
    };
    let busy = if state.removing {
        copy::REMOVING
    } else {
        copy::ADDING
    };
    let head = vec![
        label(copy::DETAIL, typography::SMALL, ui.theme.text.label).wrap(),
        add_form(app, ui, state, workspace),
        chrome::feedback(ui, "context-feedback", &state.action, busy),
    ];
    chrome::panel("panel-context", head, body)
}

fn add_form(app: &AppState, ui: &mut Ui, state: &State, workspace: &str) -> El {
    let name = workspace.to_owned();
    let kind = Select::new("context-kind", copy::KIND)
        .choices(ContextKind::CHOICES.iter().map(|kind| (kind.wire(), kind_look(kind).1)))
        .current(Some(state.kind.wire()))
        .build(app, ui, move |app, id| {
            update(app, &name, Msg::Kind(ContextKind::parse(id)));
        });
    let field = chrome::text_field(
        ui,
        &state.draft,
        copy::NEW,
        copy::PLACEHOLDER,
        chrome::lens(workspace, |panels| Some(&mut panels.context.draft)),
        send(workspace, Msg::Add { pinned: false }),
    )
    .key("context-draft");
    let ready = !state.draft.text.trim().is_empty() && !state.action.is_busy();
    let add = Button::new(copy::ADD)
        .variant(ButtonVariant::Neutral)
        .disabled(!ready)
        .on_press(send(workspace, Msg::Add { pinned: false }))
        .build(&ui.kit)
        .key("context-add");
    let add_pinned = chrome::action_button(ui, copy::ADD_PINNED, ready, send(workspace, Msg::Add { pinned: true }))
        .key("context-add-pinned");
    col()
        .w_full()
        .gap(space::MD)
        .child(
            row()
                .w_full()
                .items_center()
                .gap(space::MD)
                .child(kind)
                .child(col().grow(1.0).shrink().min_w(0.0).child(field)),
        )
        .child(row().gap(space::MD).child(add).child(add_pinned))
}

fn attachment_row(ui: &Ui, state: &State, workspace: &str, attachment: &ContextAttachment) -> El {
    let theme = &ui.theme;
    let id = attachment.id;
    let kind = ContextKind::parse(&attachment.kind);
    let (glyph, name) = kind_look(&kind);
    let pinned = attachment
        .pinned
        .then(|| ui::status_pill_with(ui, StatusTone::Active, &icons::PIN, copy::PINNED));
    let remove = ui::danger_icon_button(&icons::X, &copy::remove(&attachment.body_or_ref))
        .disabled(state.action.is_busy())
        .on_press(send(workspace, Msg::AskRemove(id)))
        .build(&ui.kit)
        .key(format!("context-{id}-remove"));
    row()
        .w_full()
        .gap(space::MD)
        .role("listitem")
        .label(&attachment.body_or_ref)
        .child(col().pt(space::HAIR).child(icon(glyph, size::ICON).color(theme.text.faint.into())))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::XS)
                .child(
                    row()
                        .items_center()
                        .gap(space::MD)
                        .child(label(name, typography::CAPTION_STRONG, theme.text.label))
                        .children(pinned),
                )
                .child(label(&attachment.body_or_ref, typography::BODY, theme.text.body).wrap()),
        )
        .child(remove)
        .key(format!("context-{id}"))
}
