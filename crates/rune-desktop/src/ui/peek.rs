//! A peek card: more about a row, shown beside it without leaving the page.
//!
//! Resting the pointer on the row opens the card after a short delay, so
//! sweeping across a list opens nothing. Reaching the row with the keyboard
//! opens it at once. Moving away, moving focus on, or Escape closes it. The
//! pointer may cross the gap into the card to read or select its text.

use rune::{El, Tx};
use rune_kit::{HoverCard, Placement};

use super::Ui;
use crate::state::AppState;
use crate::theme::{size, timing};

/// Which card is showing, or about to.
#[derive(Debug, Clone, Default, PartialEq)]
enum Phase {
    #[default]
    Closed,
    /// The pointer is resting on a trigger; the card opens at `due`.
    Waiting {
        key: String,
        due: f64,
    },
    Open {
        key: String,
    },
    /// The pointer left; the card closes at `due` unless it comes back.
    Leaving {
        key: String,
        due: f64,
    },
}

/// The one peek card that can be open. Lives in the app's overlay state.
#[derive(Debug, Default)]
pub struct Peek {
    phase: Phase,
}

impl Peek {
    /// Whether the card under `key` is showing.
    #[must_use]
    pub fn is_open(&self, key: &str) -> bool {
        match &self.phase {
            Phase::Open { key: open } | Phase::Leaving { key: open, .. } => open == key,
            Phase::Closed | Phase::Waiting { .. } => false,
        }
    }

    /// The pointer came onto, or left, the trigger or the card.
    fn hover(&mut self, key: &str, over: bool, now: f64) -> Option<f64> {
        let due = |seconds: f32| now + f64::from(seconds);
        let (next, wake) = match (&self.phase, over) {
            (phase, true) if phase.shows(key) => (
                Phase::Open {
                    key: key.to_owned(),
                },
                None,
            ),
            (_, true) => {
                let due = due(timing::PEEK_DELAY);
                (
                    Phase::Waiting {
                        key: key.to_owned(),
                        due,
                    },
                    Some(due),
                )
            }
            (Phase::Waiting { key: waiting, .. }, false) if waiting == key => (Phase::Closed, None),
            (Phase::Open { key: open }, false) if open == key => {
                let due = due(timing::PEEK_GRACE);
                (
                    Phase::Leaving {
                        key: key.to_owned(),
                        due,
                    },
                    Some(due),
                )
            }
            _ => return None,
        };
        self.phase = next;
        wake
    }

    /// Keyboard focus reached, or left, the trigger.
    fn focus(&mut self, key: &str, focused: bool) {
        if focused {
            self.phase = Phase::Open {
                key: key.to_owned(),
            };
        } else if self.phase.concerns(key) {
            self.phase = Phase::Closed;
        }
    }

    /// Show the card under `key` at once, for a trigger that was pressed.
    pub fn open(&mut self, key: &str) {
        self.focus(key, true);
    }

    fn close(&mut self) {
        self.phase = Phase::Closed;
    }

    /// Open a card whose delay has passed and close one whose grace has.
    /// Returns whether what is showing changed.
    pub(super) fn poll(&mut self, now: f64) -> bool {
        let next = match &self.phase {
            Phase::Waiting { key, due } if *due <= now => Phase::Open { key: key.clone() },
            Phase::Leaving { due, .. } if *due <= now => Phase::Closed,
            _ => return false,
        };
        self.phase = next;
        true
    }
}

impl Phase {
    fn shows(&self, key: &str) -> bool {
        matches!(self, Self::Open { key: open } | Self::Leaving { key: open, .. } if open == key)
    }

    fn concerns(&self, key: &str) -> bool {
        match self {
            Self::Closed => false,
            Self::Waiting { key: own, .. }
            | Self::Open { key: own }
            | Self::Leaving { key: own, .. } => own == key,
        }
    }
}

fn on_hover(key: &str) -> impl Fn(&mut AppState, bool, &mut Tx) + 'static {
    let key = key.to_owned();
    move |app, over, tx| {
        if let Some(due) = app.overlays.peek.hover(&key, over, tx.clock()) {
            tx.wake_at(due);
        }
    }
}

/// A peek card for one element.
pub struct PeekCard {
    key: String,
    label: String,
    anchor: Option<String>,
    placement: Placement,
}

impl PeekCard {
    /// `label` names the card for a screen reader.
    #[must_use]
    pub fn new(key: &str, label: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: label.to_owned(),
            anchor: None,
            placement: Placement::RightStart,
        }
    }

    /// Where the card opens, when beside the element is not the place.
    #[must_use]
    pub const fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    /// The key of the element the card sits beside, when that is narrower
    /// than the row it is in. Without it the card sits beside the whole row.
    #[must_use]
    pub fn anchor(mut self, key: &str) -> Self {
        self.anchor = Some(key.to_owned());
        self
    }

    /// Returns `trigger`, wrapped and keyed `<key>-trigger`. `card` is only
    /// called while the card is showing. The card sits to the right,
    /// or where [`Self::placement`] says, and
    /// flips to stay inside the window.
    pub fn build(
        self,
        app: &AppState,
        ui: &mut Ui,
        trigger: El,
        card: impl FnOnce(&Ui) -> El,
    ) -> El {
        let key = self.key.as_str();
        let open = app.overlays.peek.is_open(key);
        let focus_key = self.key.clone();
        let built = HoverCard::new(key)
            .trigger(trigger.on_hover_change(on_hover(key)))
            .open(open)
            .placement(self.placement)
            .gutter(size::PEEK_GAP)
            .width(size::PEEK_WIDTH)
            .label(self.label)
            .on_hover_tx(on_hover(key))
            .on_trigger_focus_tx(move |app: &mut AppState, focused, tx: &mut Tx| {
                // A click also focuses; only keyboard focus should open the card.
                if !focused || tx.focus_visible() {
                    app.overlays.peek.focus(&focus_key, focused);
                }
            })
            .on_escape(|app: &mut AppState, _: &mut Tx| app.overlays.peek.close());
        let built = match self.anchor {
            Some(anchor) => built.anchor_key(anchor),
            None => built,
        };
        let built = if open { built.child(card(ui)) } else { built };
        built.build(&ui.kit, &mut ui.overlays)
    }
}

#[cfg(test)]
mod tests {
    use super::Peek;
    use crate::theme::timing;

    const DELAY: f64 = timing::PEEK_DELAY as f64;
    const GRACE: f64 = timing::PEEK_GRACE as f64;

    #[test]
    fn opens_after_the_pointer_rests_and_not_before() {
        let mut peek = Peek::default();
        assert_eq!(peek.hover("row", true, 1.0), Some(1.0 + DELAY));
        assert!(!peek.poll(1.0 + DELAY / 2.0));
        assert!(!peek.is_open("row"));
        assert!(peek.poll(1.0 + DELAY));
        assert!(peek.is_open("row"));
    }

    #[test]
    fn sweeping_across_rows_opens_nothing() {
        let mut peek = Peek::default();
        peek.hover("a", true, 0.0);
        peek.hover("a", false, 0.1);
        peek.hover("b", true, 0.1);
        peek.hover("b", false, 0.2);
        assert!(!peek.poll(5.0));
        assert!(!peek.is_open("a") && !peek.is_open("b"));
    }

    #[test]
    fn the_pointer_can_cross_into_the_card() {
        let mut peek = Peek::default();
        peek.focus("row", true);
        assert_eq!(peek.hover("row", false, 2.0), Some(2.0 + GRACE));
        assert!(peek.is_open("row"), "still showing during the grace");
        assert_eq!(peek.hover("row", true, 2.05), None);
        assert!(!peek.poll(9.0));
        assert!(peek.is_open("row"));
    }

    #[test]
    fn leaving_closes_after_the_grace() {
        let mut peek = Peek::default();
        peek.focus("row", true);
        peek.hover("row", false, 2.0);
        assert!(peek.poll(2.0 + GRACE));
        assert!(!peek.is_open("row"));
    }

    #[test]
    fn focus_opens_at_once_and_blur_or_escape_closes() {
        let mut peek = Peek::default();
        peek.focus("row", true);
        assert!(peek.is_open("row"));
        peek.focus("other", false);
        assert!(peek.is_open("row"), "another row's blur is not ours");
        peek.focus("row", false);
        assert!(!peek.is_open("row"));
        peek.focus("row", true);
        peek.close();
        assert!(!peek.is_open("row"));
    }
}
