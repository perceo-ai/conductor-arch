//! Stand-ins for work packages that have not landed yet. Each is named for
//! what replaces it, and nothing outside this file knows it is a stand-in.
//!
//! - [`DiffText`], [`read_diff`], [`diff_view`]: the Diff view. replace with
//!   WP-15 `diff_viewer` (PR #344), which draws real hunks with folds and
//!   takes the scope a file was opened under. Until then the file's diff
//!   against the base branch is shown as coloured text.
//! - [`is_save`]: the save shortcut. replace with WP-04's `save` command
//!   (PR #340), which people can rebind.

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse, WorkspaceChangeScope};
use rune::{El, KeyEvent, ScrollSpec, col};
use rune_kit::CodeView;

use super::super::Fetch;
use super::{Msg, update};
use crate::expect_response;
use crate::state::AppState;
use crate::strings::files as copy;
use crate::theme::{space, typography};
use crate::ui::{self, Ui, icons};

/// The grammar that colours a unified diff.
const DIFF_GRAMMAR: &str = "diff";

/// One file's diff, as text.
#[derive(Default)]
pub struct DiffText {
    pub load: Fetch<String>,
}

/// Read `path`'s changes against the base branch.
pub fn read_diff(app: &mut AppState, workspace: &str, path: &str) {
    let request = ArchcarRequest::GetWorkspaceDiff {
        workspace: workspace.to_owned(),
        path: Some(path.to_owned()),
        scope: WorkspaceChangeScope::All,
    };
    let (workspace, path) = (workspace.to_owned(), path.to_owned());
    app.daemon.request(request, move |app, response| {
        let result = response.and_then(|response| {
            expect_response!(response, ArchcarResponse::WorkspaceDiff { diff, .. } => diff)
        });
        update(
            app,
            Msg::DiffLoaded {
                workspace,
                path,
                result,
            },
        );
    });
}

pub fn diff_view(ui: &Ui, diff: &DiffText) -> El {
    let theme = &ui.theme;
    match &diff.load {
        Fetch::Loading => ui::label(copy::DIFF_LOADING, typography::SMALL, theme.text.faint)
            .px(space::LG)
            .py(space::MD)
            .role("status")
            .key("file-diff-loading"),
        Fetch::Failed(reason) => col()
            .w_full()
            .px(space::LG)
            .py(space::MD)
            .gap(space::SM)
            .child(ui::label(
                copy::DIFF_FAILED,
                typography::BODY_STRONG,
                theme.text.heading,
            ))
            .child(ui::label(reason, typography::SMALL, theme.text.label).wrap())
            .role("alert")
            .key("file-diff-failed"),
        Fetch::Ready(text) if text.trim().is_empty() => {
            ui::empty_state(ui, &icons::CIRCLE_CHECK, copy::NO_DIFF, copy::NO_DIFF_DETAIL)
                .key("file-diff-none")
        }
        Fetch::Ready(text) => col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec { stick_bottom: false })
            .child(
                CodeView::new(text)
                    .language(DIFF_GRAMMAR)
                    .syntax_theme(ui::syntax_theme(ui))
                    .style(typography::CODE.into())
                    .line_numbers(false)
                    .plain()
                    .label(copy::DIFF_LABEL)
                    .key("file-diff")
                    .build(&ui.kit),
            ),
    }
}

/// Whether a key press in the editor means "save": the primary modifier
/// with S, and nothing else held.
#[must_use]
pub fn is_save(event: &KeyEvent) -> bool {
    event.is_command('s') && !event.mods.shift && !event.mods.alt
}
