use archductor_core::archcar::protocol::ArchcarTimelineEvent;
use rune::{El, Icon, col, icon, row};

use super::super::{Read, chrome};
use super::{Msg, update};
use crate::domain::context::TimelineArea;
use crate::state::AppState;
use crate::strings::timeline as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui, icons, label};

const fn area(area: TimelineArea) -> (&'static Icon, &'static str) {
    match area {
        TimelineArea::Workspace => (&icons::FOLDER, copy::WORKSPACE),
        TimelineArea::Session => (&icons::MESSAGE_CIRCLE, copy::SESSION),
        TimelineArea::Task => (&icons::CIRCLE_CHECK, copy::TASK),
        TimelineArea::PullRequest => (&icons::GIT_PULL_REQUEST, copy::PULL_REQUEST),
        TimelineArea::Branch => (&icons::GIT_BRANCH, copy::BRANCH),
        TimelineArea::Commit => (&icons::GIT_MERGE, copy::COMMIT),
        TimelineArea::Changes => (&icons::GIT_COMPARE, copy::CHANGES),
        TimelineArea::Checks => (&icons::GAUGE, copy::CHECKS),
        TimelineArea::Checkpoint => (&icons::HISTORY, copy::CHECKPOINT),
        TimelineArea::Other => (&icons::CIRCLE_DOT, copy::OTHER),
    }
}

pub fn view(app: &AppState, ui: &mut Ui, workspace: &str) -> El {
    let state = &app.screens.workspace.panels.of(workspace).timeline;
    let reload = {
        let workspace = workspace.to_owned();
        move |app: &mut AppState| update(app, &workspace, Msg::Load)
    };
    let body = match state.events.read() {
        Read::Loading => chrome::loading(ui, "timeline-loading"),
        Read::Failed(reason) => chrome::failed(ui, "timeline-failed", reason, reload),
        Read::Ready { value, stale } => {
            let list = if value.is_empty() {
                chrome::empty(ui, "timeline-empty", &icons::HISTORY, copy::EMPTY, copy::EMPTY_DETAIL)
            } else {
                chrome::list("timeline", copy::LIST, value.iter().map(|event| event_row(ui, event)).collect())
            };
            let notice = stale.map(|reason| chrome::stale(ui, "timeline-stale", reason, reload));
            col().w_full().gap(space::LG).children(notice).child(list)
        }
    };
    chrome::panel("panel-timeline", Vec::new(), body)
}

fn event_row(ui: &Ui, event: &ArchcarTimelineEvent) -> El {
    let theme = &ui.theme;
    let (glyph, name) = area(TimelineArea::of(&event.kind));
    row()
        .w_full()
        .gap(space::MD)
        .role("listitem")
        .label(copy::row(name, &event.summary))
        .child(col().pt(space::HAIR).child(icon(glyph, size::ICON).color(theme.text.faint.into())))
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(space::HAIR)
                .child(label(name, typography::CAPTION_STRONG, theme.text.label))
                .child(label(&event.summary, typography::BODY, theme.text.body).wrap()),
        )
        .child(ui::timestamp(ui, &event.created_at))
        .key(format!("timeline-event-{}", event.id))
}
