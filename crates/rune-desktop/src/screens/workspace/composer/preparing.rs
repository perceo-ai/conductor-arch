//! Why a new workspace's first message is still waiting: the workspace is
//! being made, its setup script runs, or it could not be made.

use archductor_core::workspace_start::WorkspacePreparing;
use rune::{El, col, icon, row};
use rune_kit::Spinner;

use super::keys;
use super::model::Target;
use crate::state::AppState;
use crate::strings::composer as copy;
use crate::theme::{radius, size, space, typography};
use crate::ui::{self, Ui, icons};

pub fn view(app: &AppState, ui: &Ui, target: &Target) -> Option<El> {
    let workspace = target.workspace_id?;
    let facts = app
        .inventory
        .workspaces()
        .iter()
        .find(|facts| facts.id == workspace)?;
    let theme = &ui.theme;
    let (title, detail) = match facts.preparing.as_ref()? {
        WorkspacePreparing::Creating => (copy::CREATING, copy::CREATING_DETAIL.to_owned()),
        WorkspacePreparing::SettingUp => (copy::SETTING_UP, copy::SETTING_UP_DETAIL.to_owned()),
        WorkspacePreparing::Failed { reason, has_files } => (
            if *has_files { copy::NOT_FINISHED } else { copy::NOT_CREATED },
            copy::not_created(reason.as_deref(), *has_files),
        ),
    };
    let failed = matches!(facts.preparing, Some(WorkspacePreparing::Failed { .. }));
    let mark = if failed {
        icon(&icons::ALERT, size::ICON).color(theme.tint.negative.foreground.into())
    } else {
        Spinner::new().size(size::ICON).build(&ui.kit)
    };
    let fill = if failed { theme.tint.negative.background } else { theme.surface.muted };
    Some(
        row()
            .key(keys::control(target.thread_id, keys::PREPARING))
            .role(if failed { "alert" } else { "status" })
            .w_full()
            .items_center()
            .gap(space::MD)
            .px(space::LG)
            .py(space::MD)
            .radius(radius::MD)
            .fill(fill.into())
            .child(mark)
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(space::HAIR)
                    .child(ui::label(title, typography::SMALL_STRONG, theme.text.heading))
                    .child(ui::label(&detail, typography::SMALL, theme.text.body).wrap()),
            ),
    )
}
