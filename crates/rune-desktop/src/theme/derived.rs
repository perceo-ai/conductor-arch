//! Colour groups that follow other tokens. Each is one meaning mapped onto
//! a colour that already exists, so a change to the accent, the text ramp
//! or a status colour reaches them without anyone remembering to.
//!
//! In Electron these were literals in feature stylesheets and in TypeScript
//! (`lib/workspaceStatus.ts`), and ignored both the theme and the accent.

use super::accent::AccentTokens;
use super::color::Rgba;
use super::palette::{GitStateHues, StatusColors, Surfaces, TextColors, TierHues};

/// Where a workspace's branch stands, as the sidebar glyph shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GitStateColors {
    /// Nothing to do: no changes, a closed pull request, checks not known.
    pub idle: Rgba,
    /// Committed and pushed, with no pull request yet: your move.
    pub no_pull_request: Rgba,
    /// Work that is only on this machine: uncommitted or unpushed.
    pub local: Rgba,
    /// Checks are running.
    pub running: Rgba,
    /// The base branch has moved on.
    pub behind: Rgba,
    /// A conflict or a failed check: blocking.
    pub failing: Rgba,
    /// Ready to merge.
    pub ready: Rgba,
    pub merged: Rgba,
}

impl GitStateColors {
    pub(super) const fn derive(hues: GitStateHues, text: TextColors, accent: AccentTokens) -> Self {
        Self {
            idle: text.label,
            no_pull_request: hues.no_pull_request,
            local: accent.fill,
            running: hues.running,
            behind: hues.behind,
            failing: hues.failing,
            ready: hues.ready,
            merged: hues.merged,
        }
    }
}

/// Achievement tiers, lowest first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TierColors {
    /// Not earned yet.
    pub none: Rgba,
    pub copper: Rgba,
    pub silver: Rgba,
    pub gold: Rgba,
    pub diamond: Rgba,
    pub olympian: Rgba,
}

impl TierColors {
    pub(super) const fn derive(hues: TierHues, text: TextColors) -> Self {
        Self {
            none: text.label,
            copper: hues.copper,
            silver: text.body,
            gold: hues.gold,
            diamond: hues.diamond,
            olympian: hues.olympian,
        }
    }
}

/// What a workspace is doing, as the Dashboard and History mark it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkspaceStatusColors {
    /// A task is blocked and needs a person.
    pub blocked: Rgba,
    /// An agent session or run script is active.
    pub running: Rgba,
    /// The spinner on a workspace's row while an agent or a script is at
    /// work in it.
    pub working: Rgba,
    /// A pull request is open.
    pub review: Rgba,
    /// There are uncommitted changes.
    pub changes: Rgba,
    /// Nothing in flight.
    pub idle: Rgba,
    pub archived: Rgba,
}

impl WorkspaceStatusColors {
    pub(super) const fn derive(
        status: StatusColors,
        git: GitStateColors,
        text: TextColors,
    ) -> Self {
        Self {
            blocked: status.warning,
            running: status.success,
            working: status.warning,
            review: git.running,
            changes: git.no_pull_request,
            idle: text.label,
            archived: text.faint,
        }
    }
}

/// The terminal's own ground. It follows the mode, which Electron's did not:
/// its terminal stayed dark in the light theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerminalColors {
    pub background: Rgba,
    pub foreground: Rgba,
    pub cursor: Rgba,
    pub selection: Rgba,
}

impl TerminalColors {
    pub(super) const fn derive(surface: Surfaces, text: TextColors, accent: AccentTokens) -> Self {
        Self {
            background: surface.window,
            foreground: text.body,
            cursor: accent.fill,
            selection: accent.ring,
        }
    }
}
