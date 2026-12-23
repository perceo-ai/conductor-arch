//! Readiness: whether the connected machine has what an agent needs (the
//! GitHub tool, one signed-in agent, and on macOS the right to read the
//! folders repositories live in).
//!
//! The same report feeds three things: the card on the setup page, the
//! setup gate the shell draws above every screen ([`gate`]), and the
//! file-access card ([`file_access`]). [`poll`] asks for it once when the
//! app starts and once after each machine switch, so the gate appears
//! without anyone opening the setup page.

pub mod file_access;
pub mod gate;
mod links;
mod view;

#[cfg(test)]
pub(super) mod tests;

use std::path::PathBuf;

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::doctor::{SetupReport, SetupRow, SetupRowState};
use archductor_core::file_access::FileAccessState;
use rune::{El, Tx};

use super::fetched::{Fetched, fetch};
use crate::expect_response;
use crate::state::AppState;
use crate::ui::Ui;

pub use links::Kind;

/// Where one requirement stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowState {
    Ready,
    /// Installed, but something is left to do: sign in, grant access.
    Action,
    Missing,
}

/// What the app can do about a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAction {
    GrantFileAccess,
    /// An action a newer daemon names and this build does not know. The row
    /// still shows; it only has no button.
    Unknown,
}

/// One requirement, typed where it arrives so no view reads the wire names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub detail: String,
    pub state: RowState,
    pub required: bool,
    pub kind: Kind,
    pub action: Option<RowAction>,
}

/// A folder the machine's background service is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeniedRoot {
    pub path: PathBuf,
    /// Whether a repository already added lives in it.
    pub registered: bool,
}

/// The machine's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub rows: Vec<Row>,
    pub denied: Vec<DeniedRoot>,
    pub feedback: String,
    pub complete: bool,
    /// Why the machine could not re-read its own environment, when it tried.
    pub refresh_error: Option<String>,
}

impl Report {
    fn decode(report: SetupReport) -> Self {
        Self {
            rows: report.rows.into_iter().map(decode_row).collect(),
            denied: report
                .file_access
                .into_iter()
                .filter(|probe| probe.state == FileAccessState::Denied)
                .map(|probe| DeniedRoot {
                    path: probe.root,
                    registered: probe.registered,
                })
                .collect(),
            feedback: report.feedback,
            complete: report.complete,
            refresh_error: report.refresh_error,
        }
    }

    /// Whether denied folders are the only thing outstanding. Agents still
    /// work then, so the gate this raises can be put off.
    #[must_use]
    pub fn file_access_only(&self) -> bool {
        !self.denied.is_empty()
            && self.rows.iter().all(|row| {
                row.state == RowState::Ready || row.action == Some(RowAction::GrantFileAccess)
            })
    }
}

fn decode_row(row: SetupRow) -> Row {
    let action = row.action.as_deref().map(|action| {
        if action == GRANT_FILE_ACCESS {
            RowAction::GrantFileAccess
        } else {
            RowAction::Unknown
        }
    });
    Row {
        kind: links::kind(
            &row.name,
            row.provider_key.as_deref(),
            action == Some(RowAction::GrantFileAccess),
        ),
        name: row.name,
        detail: row.detail,
        state: match row.state {
            SetupRowState::Ready => RowState::Ready,
            SetupRowState::Action => RowState::Action,
            SetupRowState::Missing => RowState::Missing,
        },
        required: row.required,
        action,
    }
}

/// The daemon's name for the one row action there is today.
const GRANT_FILE_ACCESS: &str = "grant_file_access";

/// Which form the setup gate takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateKind {
    /// This computer is missing a tool or a sign-in.
    Local,
    /// Only folder permission is outstanding. Can be put off.
    FileAccess,
    /// Another machine is not ready; this computer may be.
    Remote,
}

#[derive(Default)]
pub struct State {
    pub report: Fetched<Report>,
    /// The person chose "Not now" on a gate that allows it. Lasts for this
    /// run (and this machine): the readiness card keeps saying what is
    /// outstanding in the meantime.
    pub dismissed: bool,
    pub file_access: file_access::State,
}

impl State {
    /// The gate to draw, if any. No answer, or a failed read, is not a
    /// reason to block the app: only a report that says "not ready" is.
    #[must_use]
    pub fn gate(&self, remote: bool) -> Option<GateKind> {
        let report = self.report.value()?;
        let file_access_only = report.file_access_only();
        if report.complete && !file_access_only {
            return None;
        }
        if file_access_only && self.dismissed {
            return None;
        }
        Some(if remote {
            GateKind::Remote
        } else if file_access_only {
            GateKind::FileAccess
        } else {
            GateKind::Local
        })
    }
}

/// Read the report as the machine last knew it.
pub fn load(app: &mut AppState) {
    check(app, false);
}

/// The one "Check again": have the machine look afresh.
pub fn recheck(app: &mut AppState) {
    check(app, true);
}

fn check(app: &mut AppState, recheck: bool) {
    fetch(
        app,
        |app| &mut app.screens.host_setup.readiness.report,
        ArchcarRequest::GetSetupReadiness { recheck },
        |response| {
            expect_response!(
                response,
                ArchcarResponse::SetupReadiness { report } => Report::decode(report)
            )
        },
    );
}

/// Put the gate off for this run. Only the file-access gate offers this.
pub fn not_now(app: &mut AppState) {
    app.screens.host_setup.readiness.dismissed = true;
}

/// The frame hook. Asks for the first report (a machine switch resets this
/// state, so "first" covers the new machine too), then runs the file-access
/// card's waits. Costs two field reads when there is nothing to do.
pub fn poll(app: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    if app.screens.host_setup.readiness.report.is_untouched() {
        check(app, false);
    }
    file_access::poll(app, clock, tx)
}

/// The readiness card.
pub fn view(app: &AppState, ui: &mut Ui) -> El {
    view::card(app, ui)
}
