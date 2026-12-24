//! One terminal: the shell's screen in a monospace grid, and the keys that
//! reach the shell while it has focus.

use std::rc::Rc;

use rune::{El, GridRow, KeyEvent, ScrollSpec, Tx, col, grid};

use super::keys::{self, KeyAction, Platform};
use super::limits::{CELL_ADVANCE, MIN_COLS, MIN_ROWS};
use super::screen::{Applied, Screen};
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

/// Bring `drawn`, the grid rows of `screen` before its last change, up to
/// date with it. A row whose text is unchanged stays the row it was: the
/// grid shapes a row once and keeps that for as long as it is handed the
/// same one back, so a new line of output costs one row and not the whole
/// scrollback. Done when the screen changes, not when it is drawn.
pub fn redraw(drawn: &mut Vec<Rc<GridRow>>, screen: &Screen, applied: Applied) {
    drawn.drain(..applied.dropped.min(drawn.len()));
    // Rows above the visible screen only ever leave from the top, so what
    // is left of them is already right.
    let settled = screen.history_len().min(drawn.len());
    let mut kept = drawn.split_off(settled).into_iter();
    drawn.extend(screen.rows().skip(settled).map(|text| {
        match kept.next() {
            Some(row) if row.text() == text => row,
            _ => row(text),
        }
    }));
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

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use rune::GridRow;

    use super::{Screen, redraw};

    /// Apply `snapshot` to `screen` and bring `drawn` up to date, as a
    /// screen read does.
    fn show(screen: &mut Screen, drawn: &mut Vec<Rc<GridRow>>, snapshot: &str) {
        if let Some(applied) = screen.apply(snapshot) {
            redraw(drawn, screen, applied);
        }
    }

    fn texts(drawn: &[Rc<GridRow>]) -> Vec<&str> {
        drawn.iter().map(|row| row.text()).collect()
    }

    #[test]
    fn the_drawn_rows_follow_the_screen_through_output_scrolling_and_the_limit() {
        let mut screen = Screen::new(3);
        let mut drawn = Vec::new();
        for snapshot in [
            "$ make",
            "$ make\ncc one.c\ncc two.c",
            "cc one.c\ncc two.c\ncc three.c\n$ ",
            "cc three.c\n$ ls\none.c\ntwo.c",
            "top - 10:00 up 3 days\nTasks: 200 total",
            "top - 10:00 up 3 days\nTasks: 201 total\n%Cpu(s): 3.1 us",
            "",
            "$ ",
        ] {
            show(&mut screen, &mut drawn, snapshot);
            assert_eq!(texts(&drawn), screen.rows().collect::<Vec<_>>(), "{snapshot:?}");
        }
    }

    #[test]
    fn a_row_whose_text_did_not_change_stays_the_row_it_was() {
        let mut screen = Screen::new(100);
        let mut drawn = Vec::new();
        show(&mut screen, &mut drawn, "one\ntwo\nthree\n$ ");
        let before = drawn.clone();

        // An echoed key changes the last row and no other.
        show(&mut screen, &mut drawn, "one\ntwo\nthree\n$ ls");
        let same = |at: usize| Rc::ptr_eq(&before[at], &drawn[at]);
        assert!(same(0) && same(1) && same(2));
        assert!(!same(3));

        // Scrolled by two: the rows that moved up are kept, wherever they
        // are now, and only what is new is built.
        let before = drawn.clone();
        show(&mut screen, &mut drawn, "three\n$ ls\nfour\nfive");
        assert_eq!(texts(&drawn), ["one", "two", "three", "$ ls", "four", "five"]);
        assert!(Rc::ptr_eq(&before[0], &drawn[0]));
        assert!(Rc::ptr_eq(&before[1], &drawn[1]));
        assert!(Rc::ptr_eq(&before[2], &drawn[2]));
    }

    #[test]
    fn rows_dropped_at_the_limit_leave_the_rest_in_place() {
        let mut screen = Screen::new(2);
        let mut drawn = Vec::new();
        show(&mut screen, &mut drawn, "1\n2\n3\n4");
        show(&mut screen, &mut drawn, "3\n4\n5\n6");
        let before = drawn.clone();
        show(&mut screen, &mut drawn, "5\n6\n7\n8");
        assert_eq!(texts(&drawn), ["3", "4", "5", "6", "7", "8"]);
        // "3" was the third row and is the first now.
        assert!(Rc::ptr_eq(&before[2], &drawn[0]));
        assert!(Rc::ptr_eq(&before[5], &drawn[3]));
    }
}
