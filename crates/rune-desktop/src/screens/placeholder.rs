//! A stand-in for a screen that is registered but not built yet.
//!
//! A placeholder's whole `mod.rs` is one [`placeholder_screen!`] call. To
//! build the real screen, replace that call with a `Registration` of your own
//! (see `docs/rune/ARCHITECTURE.md`, "Adding a screen").

use rune::El;

use crate::strings;
use crate::ui::{self, Ui, icons};

/// The stand-in body: says which screen this will be.
#[must_use]
pub fn view(ui: &Ui, title: &str) -> El {
    ui::empty_state(
        ui,
        &icons::CIRCLE_DASHED,
        title,
        strings::placeholder::NOT_BUILT,
    )
    .key("screen-placeholder")
}

/// Registers a placeholder for the routes matching `$route`. `$title` is a
/// `fn(&AppState) -> String` naming what the route shows.
macro_rules! placeholder_screen {
    ($route:pat, $title:expr) => {
        /// PLACEHOLDER: registered so the route exists; not built yet.
        pub struct Registration;

        impl $crate::screens::Screen for Registration {
            type State = ();

            fn handles(route: &$crate::state::Route) -> bool {
                matches!(route, $route)
            }

            fn title(app: &$crate::state::AppState) -> String {
                let title: fn(&$crate::state::AppState) -> String = $title;
                title(app)
            }

            fn view(
                app: &$crate::state::AppState,
                _cx: &mut rune::Cx<$crate::state::AppState>,
                ui: &mut $crate::ui::Ui,
            ) -> rune::El {
                $crate::screens::placeholder::view(ui, &Self::title(app))
            }
        }
    };
}
