//! The diff view: every place the app shows changed lines draws this.
//!
//! It is rune-kit's `DiffView` (unified, word-level changes, syntax colours,
//! folded context, line selection, virtualised) in our theme and our words,
//! plus what the kit does not know about: the commit a patch belongs to, the
//! notice when the daemon cut a diff short, and copying lines with their
//! signs.
//!
//! Keep a [`DiffPane`] in your screen's state, fill it with
//! [`DiffPane::show`], and draw it with [`DiffPaneView`].

mod chrome;
mod labels;
mod look;
mod pane;

use std::rc::Rc;

use rune::{El, KeyEvent, Tx, col};
use rune_kit::diff::{DiffView, LineRange, Side};

use super::Ui;
use crate::state::AppState;
use crate::theme::{size, typography};

pub use pane::DiffPane;

/// What rune-kit's names for a diff's rows begin with.
const ROWS: &str = "df";

/// Drop the rows Rune keeps of diffs drawn before. Those still on screen are
/// drawn again.
pub fn forget_rows(tx: &mut Tx) {
    tx.invalidate_memos_by_prefix(ROWS);
}

type Fetch = Rc<dyn Fn(&mut AppState, usize)>;
type Begin = Box<dyn Fn(&mut AppState, LineRange, &mut Tx)>;
type Draw = Box<dyn Fn(&AppState, &str) -> El>;

/// Draws a [`DiffPane`] that lives somewhere in `AppState`.
pub struct DiffPaneView<G, M> {
    key: String,
    get: G,
    get_mut: M,
    fetch_text: Option<Fetch>,
    comments: Option<(Begin, Draw)>,
}

impl<G, M> DiffPaneView<G, M>
where
    G: for<'a> Fn(&'a AppState) -> &'a DiffPane + Clone + 'static,
    M: for<'a> Fn(&'a mut AppState) -> &'a mut DiffPane + Clone + 'static,
{
    /// `key` names the diff in the element tree; `get` and `get_mut` find
    /// the pane in state.
    pub fn new(key: &str, get: G, get_mut: M) -> Self {
        Self {
            key: key.to_owned(),
            get,
            get_mut,
            fetch_text: None,
            comments: None,
        }
    }

    /// Let people unfold the unchanged lines between hunks. `fetch` is
    /// called with a file's index when its whole text is first needed;
    /// answer with [`DiffPane::attach_text`] or [`DiffPane::text_unavailable`].
    #[must_use]
    pub fn on_fetch_text(mut self, fetch: impl Fn(&mut AppState, usize) + 'static) -> Self {
        self.fetch_text = Some(Rc::new(fetch));
        self
    }

    /// Let people comment on lines. `begin` is called with the lines picked,
    /// by the "+" beside a line that is still in the file; `draw` draws the
    /// comment with an id given to [`DiffPane::annotate`].
    #[must_use]
    pub fn comments(
        mut self,
        begin: impl Fn(&mut AppState, LineRange, &mut Tx) + 'static,
        draw: impl Fn(&AppState, &str) -> El + 'static,
    ) -> Self {
        self.comments = Some((Box::new(begin), Box::new(draw)));
        self
    }

    /// The pane, filling the space it is given.
    pub fn build(self, app: &AppState, ui: &Ui) -> El {
        let pane = (self.get)(app);
        let get = self.get.clone();
        let get_mut = self.get_mut.clone();
        let view = DiffView::new(
            move |app: &AppState| get(app).state(),
            move |app: &mut AppState| get_mut(app).state_mut(),
        )
        .key(self.key.clone())
        .focusable(true)
        .scroll_bar(true)
        .header_height(size::DIFF_FILE_HEADER)
        .code_font(typography::CODE.into())
        .look(look::look(ui))
        .syntax_theme(look::syntax(ui))
        .labels(labels::label);
        let view = match self.fetch_text {
            Some(fetch) => {
                view.on_fetch_text(move |app: &mut AppState, file, _: &mut Tx| fetch(app, file))
            }
            None => view,
        };
        let view = match self.comments {
            Some((begin, draw)) => {
                let get = self.get.clone();
                view.on_comment(begin)
                    .comment_filter(|_, at| at.side == Side::New)
                    .annotation(move |app: &AppState, mark| {
                        let drawn = draw(app, &mark.id);
                        DiffView::<AppState>::sticky_annotation(get(app).state(), drawn)
                    })
            }
            None => view,
        };
        let copy = self.get.clone();
        col()
            .w_full()
            .h_full()
            .min_h(0.0)
            .children(chrome::above(
                ui,
                &app.overlays.copied,
                pane,
                &self.key,
                &self.get,
                &self.get_mut,
            ))
            .child(
                col()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    // The kit's root takes focus for arrow-key line moves
                    // but names no role; a focus stop has to say what it is.
                    .child(
                        view.build(app, &ui.kit)
                            .role("document")
                            .label(crate::strings::diff::VIEW),
                    )
                    // The kit copies selected lines bare. Ours go out with
                    // their signs, so this runs first.
                    .on_key_preview(move |app: &mut AppState, event: &KeyEvent, tx: &mut Tx| {
                        if !event.is_command('c') {
                            return false;
                        }
                        match copy(app).selected_text() {
                            Some(text) => {
                                tx.copy(text);
                                true
                            }
                            None => false,
                        }
                    }),
            )
    }
}
