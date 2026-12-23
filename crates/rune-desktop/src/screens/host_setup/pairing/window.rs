//! The pairing window: the code, big enough to scan, in a window of its own
//! so it can sit beside the phone and be closed when the phone is paired.
//!
//! It is drawn in the app's theme, takes keyboard focus, and closes with its
//! button or Escape. Closing it drops the code.

use std::rc::Rc;

use rune::{Cx, El, Key, KeyEvent, SharedWindowSpec, Tx, canvas_with, col, row};
use rune_kit::{Button, ButtonVariant, Spinner};

use super::{Code, CodeWindow, closed};
use crate::state::AppState;
use crate::strings::dialog;
use crate::strings::host_setup::pairing as copy;
use crate::theme::{Mode, System, Theme, radius, size, space, typography};
use crate::ui::{Ui, label};

/// The window's key. One pairing window at a time.
pub const KEY: &str = "pairing-code";

pub fn spec() -> SharedWindowSpec<AppState> {
    SharedWindowSpec::new(KEY, copy::WINDOW_TITLE, size::PAIRING_WINDOW, view)
        .min_size(size::PAIRING_WINDOW)
        .centered()
        .on_key(on_key)
        .on_close(|app: &mut AppState, _: &mut Tx| closed(app))
}

fn close(app: &mut AppState, tx: &mut Tx) {
    closed(app);
    tx.close_window();
}

fn on_key(app: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key != Key::Escape {
        return false;
    }
    close(app, tx);
    true
}

fn view(app: &AppState, cx: &mut Cx<AppState>) -> El {
    let system = System {
        dark: cx.system_dark(),
        reduced_motion: cx.is_reduced_motion(),
    };
    let ui = Ui::new(app.appearance.theme(system));
    let theme = &ui.theme;
    let body = match &app.screens.host_setup.pairing.window {
        CodeWindow::Showing { code, address } => showing(app, &ui, code, address),
        CodeWindow::Preparing => row()
            .items_center()
            .gap(space::SM)
            .child(Spinner::new().size(size::ICON_SM).build(&ui.kit))
            .child(label(copy::PREPARING, typography::SMALL, theme.text.label))
            .role("status")
            .key("pairing-code-preparing"),
        CodeWindow::Failed(reason) => label(reason, typography::BODY, theme.status.error)
            .wrap()
            .w_full()
            .role("status")
            .key("pairing-code-problem"),
        // The window outlived its code: a machine switch started this
        // screen's state again. Say so; never show a stale code.
        CodeWindow::Closed => label(copy::CODE_GONE, typography::BODY, theme.text.label)
            .wrap()
            .w_full()
            .key("pairing-code-gone"),
    };
    let done = Button::new(dialog::CLOSE)
        .variant(ButtonVariant::Neutral)
        .on_press(|app: &mut AppState, tx: &mut Tx| close(app, tx))
        .build(&ui.kit)
        .autofocus()
        .key("pairing-code-close");
    let page = col()
        .w_full()
        .h_full()
        .items_center()
        .padding(space::PAGE)
        .gap(space::XL)
        .fill(theme.surface.window.into())
        .child(
            label(copy::WINDOW_HEADING, typography::TITLE, theme.text.heading)
                .wrap()
                .role("heading"),
        )
        .child(col().w_full().grow(1.0).center().gap(space::LG).child(body))
        .child(
            label(copy::KEEP_PRIVATE, typography::SMALL, theme.text.label)
                .wrap()
                .w_full(),
        )
        .child(done)
        // Heard before the focused button's own Escape (which only drops
        // focus), so one press closes the window. The window's `on_key`
        // covers the case where nothing has focus.
        .on_escape(|app: &mut AppState, tx: &mut Tx| close(app, tx))
        .key("pairing-window");
    rune_kit::root(page, ui.overlays)
}

/// The code on a light plate. A scanner needs dark modules on a light
/// ground, so the plate takes its two colours from the light palette
/// whichever mode the app is in.
fn showing(app: &AppState, ui: &Ui, code: &Rc<Code>, address: &str) -> El {
    let paper = Theme::resolve(Mode::Light, app.appearance.accent, app.appearance.density);
    let ink = paper.text.heading.into();
    let code = Rc::clone(code);
    let image = canvas_with(move |[width, height], _| code.shape(width.min(height), ink))
        .w(size::PAIRING_CODE)
        .h(size::PAIRING_CODE)
        // Named for what it is. What it encodes is never said.
        .label(copy::CODE_LABEL)
        .key("pairing-code-image");
    col()
        .items_center()
        .gap(space::LG)
        .child(
            col()
                .padding(space::LG)
                .radius(radius::MD)
                .fill(paper.surface.content.into())
                .child(image),
        )
        .child(
            label(&copy::dials(address), typography::SMALL, ui.theme.text.label)
                .wrap()
                .key("pairing-code-address"),
        )
}
