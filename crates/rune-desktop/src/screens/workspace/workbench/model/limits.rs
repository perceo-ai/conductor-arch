//! Every size limit and threshold of the workbench layout, in one place.
//! Electron spread these across TypeScript and CSS.

use crate::theme::size;

/// A split never gives a side less than this share, or more than the rest.
pub const MIN_RATIO: f64 = 0.1;
/// The share a new split gives each side, and what a double press on a
/// handle goes back to.
pub const EVEN_RATIO: f64 = 0.5;
/// How far an arrow key moves a split handle, and with Shift held.
pub const RATIO_STEP: f32 = 0.02;
pub const RATIO_STEP_COARSE: f32 = 0.1;
/// Ratios are stored to this many decimal places, so a drag does not write
/// sixteen digits of pointer noise into a preset.
pub const RATIO_DECIMALS: f64 = 10_000.0;

/// Chat stops being usable narrower or shorter than this.
pub const CHAT_MIN_WIDTH: f32 = 360.0;
pub const CHAT_MIN_HEIGHT: f32 = 240.0;
/// The terminal's minimum on either axis.
pub const TERMINAL_MIN: f32 = 160.0;
/// Every other panel.
pub const PANEL_MIN_WIDTH: f32 = 220.0;
pub const PANEL_MIN_HEIGHT: f32 = 80.0;
/// The pull request bar is one row of chrome, exactly this tall: with the
/// rule under it, as tall as the chat tab bar it stands beside, so the two
/// read as one band across the pane.
pub const STRIP_HEIGHT: f32 = size::CHAT_TAB_BAR - size::BORDER;

/// What a collapsed subtree keeps: its header when stacked in a column, a
/// rail when side by side in a row.
pub const COLLAPSED_HEADER: f32 = 40.0;
pub const COLLAPSED_RAIL: f32 = 36.0;
/// The height of a leaf's tab bar.
pub const TAB_BAR: f32 = 36.0;

/// How far the pointer travels before a press on a tab becomes a drag.
pub const DRAG_THRESHOLD: f32 = 4.0;
/// Below this, an axis has no room for two usable panes, so a drop does not
/// offer to split along it.
pub const MIN_SPLIT_AXIS: f32 = 120.0;
/// A drop within this share of an edge splits; the middle joins the tabs.
pub const EDGE_FRACTION: f32 = 0.25;
/// The width of the mark showing where a dragged tab would land.
pub const DROP_CARET: f32 = 2.0;
