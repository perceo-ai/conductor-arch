//! One terminal: the shell's screen in a monospace grid, and the keys that
//! reach the shell while it has focus.

use std::rc::Rc;

use rune::{El, GridRow, KeyEvent, ScrollSpec, Tx, col, grid};

use super::keys::{self, KeyAction, Platform};
use super::limits::{CELL_ADVANCE, MIN_COLS, MIN_ROWS};
use super::screen::Screen;
use super::state::{Dock, GridSize, Phase, Terminal, TerminalId};
use super::update::{Msg, update};
use super::view::tab_key;
use crate::state::AppState;
use crate::strings::terminal as copy;
use crate::theme::{size, space, typography};
use crate::ui::{self, Ui};

/// The size a shell starts at, and what is drawn before the dock has been
/// measured.
const UNMEASURED: GridSize = GridSize { rows: 24, cols: 80 };

/// The width and height of one character cell, at the terminal font size
/// in force.
fn cell() -> (f32, f32) {
    let style: rune::TextStyle = typography::TERMINAL.into();
    (style.size * CELL_ADVANCE, style.line_height)
}

/// How many cells fit in an area `width` by `height` points.
#[must_use]
pub fn fit(width: f32, height: f32) -> GridSize {
    let (cell_width, cell_height) = cell();
    let inner = |outer: f32| (outer - space::MD - space::MD).max(0.0);
    // Saturating: a float cast to `u16` clamps, and never wraps.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = |points: f32, cell: f32| (points / cell).floor() as u16;
    GridSize {
        rows: cells(inner(height), cell_height).max(MIN_ROWS),
        cols: cells(inner(width), cell_width).max(MIN_COLS),
    }
}

/// The key of a terminal's screen, which is what takes keyboard focus.
#[must_use]
pub fn screen_key(id: TerminalId) -> String {
    format!("terminal-{}", id.0)
}

#[must_use]
pub fn view(ui: &Ui, workspace: &str, dock: &Dock, terminal: &Terminal) -> El {
    let theme = &ui.theme;
    let colors = theme.terminal;
    let area = col()
        .key("terminal-area")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(space::MD)
        .fill(colors.background.into())
        .scroll(ScrollSpec { stick_bottom: true })
        .on_layout(measured(workspace.to_owned()));
    let note = |text: &str| ui::label(text, typography::SMALL, colors.foreground).wrap();
    let area = match &terminal.phase {
        Phase::Failed(reason) => {
            return area.child(note(&copy::start_failed_terminal(reason)).role("alert"));
        }
        Phase::Starting if terminal.screen.is_empty() => {
            area.child(note(copy::TERMINAL_STARTING).role("status"))
        }
        Phase::Starting | Phase::Running | Phase::Exited(_) => area,
    };
    let area = area.child(screen(ui, workspace, dock, terminal));
    match &terminal.phase {
        Phase::Exited(code) => area.child(
            note(&copy::exited(*code))
                .key("terminal-exited")
                .role("status")
                .description(copy::SHELL_ENDED),
        ),
        Phase::Starting | Phase::Running | Phase::Failed(_) => area,
    }
}

/// One line of a screen, laid out for the grid. It takes its colour from
/// the grid, so a row outlives a change of theme.
fn row(text: &str) -> Rc<GridRow> {
    Rc::new(GridRow::new(
        text.to_owned(),
        Vec::new(),
        typography::TERMINAL.into(),
    ))
}

/// Every line of `screen` as grid rows. Built when the screen changes, not
/// when it is drawn: a screen with full scrollback is thousands of rows.
#[must_use]
pub fn rows(screen: &Screen) -> Vec<Rc<GridRow>> {
    screen.rows().map(row).collect()
}

fn screen(ui: &Ui, workspace: &str, dock: &Dock, terminal: &Terminal) -> El {
    let colors = ui.theme.terminal;
    let (cell_width, cell_height) = cell();
    let size = dock.size.unwrap_or(UNMEASURED);
    let mut rows = terminal.drawn.clone();
    // A live terminal fills its area, as a terminal does, so a click anywhere
    // in it lands on the screen.
    if terminal.phase.is_live() {
        let blank = row("");
        rows.resize(rows.len().max(usize::from(size.rows)), blank);
    }
    grid(size.cols, cell_width, cell_height, rows)
        .key(screen_key(terminal.id))
        .label(copy::terminal(terminal.number))
        .description(copy::LEAVE_HINT)
        .color(colors.foreground.into())
        .focusable(true)
        .focus_ring(
            size::FOCUS_RING,
            size::FOCUS_RING,
            ui.theme.accent.ring.into(),
        )
        .on_key(typed(workspace.to_owned(), terminal.id))
}

/// The dock's terminal area was laid out: work out how many cells fit.
fn measured(workspace: String) -> impl Fn(&mut AppState, [f32; 4]) + 'static {
    move |app, [_, _, width, height]| {
        let size = fit(width, height);
        let known = app
            .screens
            .workspace
            .terminal
            .dock(&workspace)
            .and_then(|dock| dock.size);
        if known != Some(size) {
            let workspace = workspace.clone();
            update(app, Msg::Resized { workspace, size });
        }
    }
}

fn typed(workspace: String, id: TerminalId) -> impl Fn(&mut AppState, &KeyEvent, &mut Tx) -> bool + 'static {
    move |app, event, tx| {
        let workspace = workspace.clone();
        match keys::action(event, Platform::current()) {
            KeyAction::Send(bytes) => update(
                app,
                Msg::Typed {
                    workspace,
                    id,
                    bytes,
                },
            ),
            KeyAction::Paste => tx.read_clipboard(move |app: &mut AppState, content, _| {
                let bytes = keys::pasted(content.text());
                if !bytes.is_empty() {
                    update(
                        app,
                        Msg::Typed {
                            workspace,
                            id,
                            bytes,
                        },
                    );
                }
            }),
            KeyAction::Leave => tx.focus(tab_key(id), true),
            KeyAction::Pass => return false,
        }
        true
    }
}
