//! Mode-independent scales: spacing, radii and control sizes.
//!
//! Electron's stylesheet had no spacing scale (137 uses of `8px`, 126 of
//! `6px`, 51 of `5px`, 30 of `7px`, ...). The Rune app uses this one; a screen
//! that needs a step that is missing adds it here, with a name.

/// Spacing, in points. Used for padding, gaps and margins.
pub mod space {
    /// A hairline gap between tightly packed glyphs.
    pub const HAIR: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 6.0;
    pub const MD: f32 = 8.0;
    /// The sidebar's horizontal inset.
    pub const RAIL: f32 = 10.0;
    pub const LG: f32 = 12.0;
    pub const XL: f32 = 16.0;
    /// The inset of a full page's content.
    pub const PAGE: f32 = 22.0;
    pub const XXL: f32 = 32.0;
}

/// The room around the headings in the sidebar's list. A section stands
/// clear of what is above it and close to its own rows; a repository, one
/// level down, stands a little clear of the repository before it.
pub mod sidebar {
    use super::space;

    /// Above a section heading ("Archductors", "Workspaces").
    pub const SECTION_ABOVE: f32 = space::LG;
    /// Between a section heading and its first row.
    pub const SECTION_BELOW: f32 = space::HAIR;
    /// Above a repository's heading.
    pub const REPOSITORY_ABOVE: f32 = space::XS;
    /// Between a repository's heading and its rows, and between the rows.
    pub const REPOSITORY_BELOW: f32 = space::HAIR;
    /// Under a repository's last row, so the next repository stands apart
    /// from it. A folded repository has no rows and takes none.
    pub const REPOSITORY_AFTER: f32 = space::XS;
}

/// Corner radii, assigned by element size so curvature looks constant.
pub mod radius {
    /// Chips, inline code, tiny badges.
    pub const XS: f32 = 4.0;
    /// Buttons, inputs, list rows.
    pub const SM: f32 = 6.0;
    /// Cards, code blocks, panels.
    pub const MD: f32 = 8.0;
    /// Dialogs, popovers, the composer.
    pub const LG: f32 = 12.0;
    /// Fully rounded ends.
    pub const PILL: f32 = 999.0;
}

/// Fixed dimensions of controls and chrome.
pub mod size {
    /// A hairline border.
    pub const BORDER: f32 = 1.0;
    /// The keyboard focus ring.
    pub const FOCUS_RING: f32 = 2.0;
    /// Buttons, inputs and selects.
    pub const CONTROL: f32 = 30.0;
    /// An icon-only button.
    pub const ICON_BUTTON: f32 = 24.0;
    /// The tallest a composer's queue grows before it scrolls.
    pub const COMPOSER_QUEUE_MAX: f32 = 200.0;
    /// The tallest a mention menu grows before it scrolls.
    pub const MENTION_MENU_MAX: f32 = 220.0;
    /// How wide a mention menu is.
    pub const MENTION_MENU: f32 = 420.0;
    /// How far a scrolling list fades at an edge with more behind it.
    pub const SCROLL_FADE: f32 = 16.0;
    /// A glyph inside a row or button.
    pub const ICON: f32 = 14.0;
    /// A small status glyph.
    pub const ICON_SM: f32 = 12.0;
    /// The glyph that leads a sidebar row. The kit's rows draw theirs this
    /// size, so a row the app builds itself uses it to stand in line.
    pub const ROW_ICON: f32 = 16.0;
    /// The glyph in an empty state.
    pub const ICON_LARGE: f32 = 28.0;
    /// Where the macOS window buttons sit, from the window's top left.
    /// Level with the middle of the toolbar, which starts at the window's
    /// top edge.
    pub const TRAFFIC_LIGHTS: (f32, f32) = (16.0, 17.0);
    /// The live-activity dot.
    pub const DOT: f32 = 6.0;
    /// A dot that stands where a row's icon would: large enough to read
    /// as the row's mark and not as a speck in the icon's box.
    pub const DOT_LEAD: f32 = 8.0;
    /// A project avatar.
    pub const AVATAR: f32 = 16.0;
    /// The strip the window controls sit in.
    pub const TITLEBAR: f32 = 38.0;
    pub const SIDEBAR_DEFAULT: f32 = 280.0;
    pub const SIDEBAR_MIN: f32 = 220.0;
    pub const SIDEBAR_MAX: f32 = 420.0;
    /// The narrowest the main column may get.
    pub const CONTENT_MIN: f32 = 360.0;
    /// The widest the chat's column of rows grows.
    pub const CHAT_COLUMN: f32 = 820.0;
    /// The widest a line of chat prose runs: about 72 characters.
    pub const CHAT_MEASURE: f32 = 620.0;
    /// The measure of quieter running text, such as the agent's reasoning.
    pub const CHAT_MEASURE_QUIET: f32 = 540.0;
    /// The widest a sent message's bubble grows.
    pub const CHAT_BUBBLE: f32 = 560.0;
    /// A one-line event row in the chat, and the estimate for a row that
    /// has not been measured.
    pub const CHAT_EVENT_ROW: f32 = 26.0;
    /// The tallest a permission prompt's detail grows before it scrolls.
    pub const CHAT_PROMPT_DETAIL: f32 = 160.0;
    /// The tallest a proposed plan grows in the chat before it scrolls.
    pub const CHAT_PLAN_BODY: f32 = 320.0;
    /// The line down the side of the agent's reasoning.
    pub const QUOTE_RULE: f32 = 2.0;
    /// How far a card's body and its nested rows sit in from its header.
    pub const CHAT_CARD_INDENT: f32 = 18.0;
    /// The tallest a card's text body grows before it scrolls.
    pub const CHAT_CARD_BODY_MAX: f32 = 320.0;
    /// The dot in front of a card with nothing to open.
    pub const CHAT_CARD_DOT: f32 = 4.0;
    /// The largest a picture in a card is drawn until it is enlarged,
    /// `(width, height)`.
    pub const CHAT_IMAGE_THUMB: (f32, f32) = (420.0, 260.0);
    /// The widest a file chip grows before its name is cut short.
    pub const CHAT_CHIP_MAX: f32 = 200.0;
    /// The column the chat's message rail sits in.
    pub const RAIL: f32 = 18.0;
    /// Centre-to-centre distance between two rail ticks: a tick plus enough
    /// air that ticks stay countable instead of merging into a scroll bar.
    pub const RAIL_PITCH: f32 = 6.0;
    /// A rail tick, `(length, thickness)`.
    pub const RAIL_TICK: (f32, f32) = (11.0, 2.0);
    /// The tick for the message being read.
    pub const RAIL_TICK_ACTIVE: (f32, f32) = (16.0, 3.0);
    /// One cell of the generation loader's dot grid, and the dot in it.
    pub const LOADER_CELL: f32 = 6.0;
    pub const LOADER_DOT: f32 = 3.5;
    /// The loader's grid, `(rows, columns)`.
    pub const LOADER_GRID: (usize, usize) = (4, 14);
    /// The band naming each file in a diff.
    pub const DIFF_FILE_HEADER: f32 = 34.0;
    /// The strip of chat tabs across the top of the chat panel.
    pub const CHAT_TAB_BAR: f32 = 30.0;
    /// The widest a chat tab is drawn; a longer title is cut short.
    pub const CHAT_TAB_MAX: f32 = 238.0;
    /// The rule under the chat tab on show.
    pub const CHAT_TAB_RULE: f32 = 2.0;
    /// The bar across the top of a workspace pane.
    pub const PANE_BAR: f32 = 38.0;
    /// How many times wider than its neighbour the workspace pane with focus
    /// is, side by side: it carries the whole workbench, the other a chat.
    pub const PANE_FOCUS_SHARE: f32 = 1.7;
    /// The share of a lone pane's width and height that its "split right" and
    /// "split down" drop targets take.
    pub const DROP_EDGE: f32 = 0.3;
    /// The panels beside the chat in the pane with focus.
    pub const PANE_PANELS: f32 = 300.0;
    /// The command palette, wide and tall.
    pub const PALETTE: (f32, f32) = (560.0, 420.0);
    /// The keyboard shortcut list, wide and tall.
    pub const SHORTCUTS: (f32, f32) = (560.0, 560.0);
    /// A confirmation's width; its height fits what it says.
    pub const CONFIRM_WIDTH: f32 = 420.0;
    /// The terminal dock's tab bar, and the whole dock when it is collapsed.
    pub const DOCK_BAR: f32 = 34.0;
    /// The terminal dock when it is open.
    pub const DOCK: f32 = 300.0;
    /// A tab in the terminal dock.
    pub const DOCK_TAB: f32 = 26.0;
    /// The window's size on first launch, and the smallest it can be made.
    pub const WINDOW_DEFAULT: (f32, f32) = (1280.0, 800.0);
    pub const WINDOW_MIN: (f32, f32) = (900.0, 600.0);
    /// A dialog that asks one thing: a confirmation or a short form.
    pub const DIALOG: f32 = 420.0;
    /// A dialog holding a list or two columns.
    pub const DIALOG_WIDE: f32 = 640.0;
    /// A dialog holding one picture: as big as a large window has room for,
    /// and never bigger than the window.
    pub const DIALOG_PICTURE: (f32, f32) = (1040.0, 760.0);
    /// The gap between a peek card and what it describes.
    pub const PEEK_GAP: f32 = 10.0;
    pub const PEEK_WIDTH: f32 = 300.0;
    /// The tallest a list of choices grows before it scrolls.
    pub const POPUP_MAX_HEIGHT: f32 = 320.0;
    /// How far an arrow key moves a resize handle, and with Shift held.
    pub const RESIZE_STEP: f32 = 10.0;
    pub const RESIZE_STEP_COARSE: f32 = 40.0;
    /// The list inside a picker: about six rows before it scrolls.
    pub const PICKER_HEIGHT: f32 = 236.0;
    /// The names column of a summary, so the values line up.
    pub const SUMMARY_LABEL: f32 = 96.0;
    /// One file icon in the gallery grid.
    pub const SWATCH: f32 = 148.0;
    /// How far each level of the Files tree steps in.
    pub const TREE_INDENT: f32 = 14.0;
    /// The tallest the review comment list grows before it scrolls.
    pub const COMMENTS_MAX: f32 = 180.0;
    /// The line-number box of the comment form, and the place column.
    pub const COMMENT_PLACE: f32 = 84.0;
    /// The widest a line of Markdown prose runs.
    pub const PROSE_MAX: f32 = 760.0;
    /// The widest a column of cards or prose grows before it stops.
    pub const READABLE: f32 = 760.0;
    /// A column of token counts, and the cost column, in the usage tables.
    pub const USAGE_COUNT: f32 = 76.0;
    pub const USAGE_COST: f32 = 84.0;
    /// The chart of cost by day, and its widest bar.
    pub const USAGE_CHART: f32 = 120.0;
    pub const USAGE_BAR: f32 = 24.0;
    /// The name column of a name-and-value fact row.
    pub const FACT_NAME: f32 = 132.0;
    /// A usage meter's bar.
    pub const METER: f32 = 6.0;
    /// The pairing code, and the window it is shown in.
    pub const PAIRING_CODE: f32 = 232.0;
    pub const PAIRING_WINDOW: (f32, f32) = (360.0, 480.0);
    /// The least width of a start-from card in the new-workspace dialog: two
    /// fit side by side in the wide dialog and grow to share the line.
    pub const SOURCE_CARD: f32 = 264.0;
    /// The least height of a start-from card, so all four are one size.
    pub const SOURCE_CARD_MIN_HEIGHT: f32 = 76.0;
    /// A card in a grid of cards that wraps.
    pub const GRID_CARD: f32 = 264.0;
    /// The list of sections beside a settings page.
    pub const SETTINGS_RAIL: f32 = 216.0;
    /// The widest a column of settings rows grows; past it, lines of help
    /// text get too long to read.
    pub const SETTINGS_PAGE: f32 = 760.0;
    /// The field, select or recorder at the end of a settings row.
    pub const SETTINGS_CONTROL: f32 = 260.0;
    /// The same, for a value a few characters long: a number, a hex color.
    pub const SETTINGS_CONTROL_SHORT: f32 = 120.0;
    /// The square that shows one color beside its name or its value.
    pub const COLOR_CHIP: f32 = 18.0;
}

/// How long things wait, in seconds. These are reading and resting times,
/// not animation: reduced motion does not shorten them.
pub mod timing {
    /// How long a toast stays: one line, an error, and a longer message.
    pub const TOAST: f32 = 6.0;
    pub const TOAST_ERROR: f32 = 8.0;
    pub const TOAST_LONG: f32 = 15.0;
    /// How long the pointer rests on something before its peek card opens.
    pub const PEEK_DELAY: f32 = 0.3;
    /// How long a peek card waits for the pointer to reach it before closing.
    pub const PEEK_GRACE: f32 = 0.12;
}

/// How much room rows and controls take. Compact is the default.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    #[default]
    Compact,
    Cozy,
    Comfortable,
}

/// The measurements that change with [`Density`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DensityScale {
    /// Which density these measurements are for.
    pub density: Density,
    /// The height of a sidebar or list row.
    pub row: f32,
    /// The height of a sidebar navigation button.
    pub nav_row: f32,
    /// The height of a section header.
    pub section_header: f32,
    /// Padding inside cards and detail rows.
    pub card_padding: f32,
    /// Padding around a page body.
    pub page_padding: (f32, f32),
}

impl DensityScale {
    /// The same measurements with room for larger text: what holds a line of
    /// text grows with it, padding does not. Smaller text keeps the rows, so
    /// they stay easy to hit.
    #[must_use]
    pub const fn for_text(self, scale: f32) -> Self {
        let grow = if scale > 1.0 { scale } else { 1.0 };
        let base = self.density.scale();
        Self {
            row: base.row * grow,
            nav_row: base.nav_row * grow,
            section_header: base.section_header * grow,
            ..base
        }
    }
}

impl Density {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Cozy, Self::Comfortable];

    /// The value stored in settings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Cozy => "cozy",
            Self::Comfortable => "comfortable",
        }
    }

    /// The density a saved value names, case-insensitively.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        Self::ALL
            .into_iter()
            .find(|density| density.name().eq_ignore_ascii_case(name))
    }

    #[must_use]
    pub const fn scale(self) -> DensityScale {
        match self {
            Self::Compact => DensityScale {
                density: self,
                row: 26.0,
                nav_row: 26.0,
                section_header: 26.0,
                card_padding: 8.0,
                page_padding: (22.0, 18.0),
            },
            Self::Cozy => DensityScale {
                density: self,
                row: 30.0,
                nav_row: 30.0,
                section_header: 28.0,
                card_padding: 10.0,
                page_padding: (22.0, 22.0),
            },
            Self::Comfortable => DensityScale {
                density: self,
                row: 40.0,
                nav_row: 40.0,
                section_header: 32.0,
                card_padding: 14.0,
                page_padding: (32.0, 32.0),
            },
        }
    }
}
