//! The macro behind the screen list in `screens/mod.rs`.

/// Declares the screen modules and generates, from the one list:
/// `Screens` (a field of state per screen), and the `view`, `title`,
/// `on_enter`, `on_daemon_event`, `on_inventory`, `on_archductors`,
/// `on_resync`, `on_tick`,
/// `can_run` and `run_command` dispatchers the shell calls.
macro_rules! registry {
    ($($name:ident),* $(,)?) => {
        $(pub mod $name;)*

        /// Every screen's state, one field per registered screen.
        #[derive(Default)]
        pub struct Screens {
            $(pub $name: <$name::Registration as Screen>::State,)*
        }

        /// Draw the screen that owns the current route.
        pub fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
            let route = app.nav.current();
            $(
                if <$name::Registration as Screen>::handles(route) {
                    return <$name::Registration as Screen>::view(app, cx, ui);
                }
            )*
            rune::el()
        }

        /// The toolbar title for the current route.
        #[must_use]
        pub fn title(app: &AppState) -> String {
            let route = app.nav.current();
            $(
                if <$name::Registration as Screen>::handles(route) {
                    return <$name::Registration as Screen>::title(app);
                }
            )*
            String::new()
        }

        /// Tell the screen that owns the current route it is now showing.
        pub fn on_enter(app: &mut AppState) {
            $(
                if <$name::Registration as Screen>::handles(app.nav.current()) {
                    return <$name::Registration as Screen>::on_enter(app);
                }
            )*
        }

        /// Pass a daemon event to every screen.
        pub fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
            $(<$name::Registration as Screen>::on_daemon_event(app, event);)*
        }

        /// Tell every screen the inventory was read afresh.
        pub fn on_inventory(app: &mut AppState) {
            $(<$name::Registration as Screen>::on_inventory(app);)*
        }

        /// Tell every screen the Archductors were read afresh.
        pub fn on_archductors(app: &mut AppState) {
            $(<$name::Registration as Screen>::on_archductors(app);)*
        }

        /// Whether the screen that owns the current route can run `command`.
        #[must_use]
        pub fn can_run(app: &AppState, command: CommandId) -> bool {
            let route = app.nav.current();
            $(
                if <$name::Registration as Screen>::handles(route) {
                    return <$name::Registration as Screen>::can_run(app, command);
                }
            )*
            false
        }

        /// Hand `command` to the screen that owns the current route.
        pub fn run_command(app: &mut AppState, command: CommandId, tx: &mut Tx) {
            $(
                if <$name::Registration as Screen>::handles(app.nav.current()) {
                    return <$name::Registration as Screen>::run_command(app, command, tx);
                }
            )*
        }

        /// Tell every screen that daemon events were missed.
        pub fn on_resync(app: &mut AppState) {
            $(<$name::Registration as Screen>::on_resync(app);)*
        }

        /// Give every screen its turn at the start of a frame. Returns
        /// whether any of them changed state.
        pub fn on_tick(app: &mut AppState, now: f64, tx: &mut Tx) -> bool {
            let mut changed = false;
            $(changed |= <$name::Registration as Screen>::on_tick(app, now, tx);)*
            changed
        }

        /// The names of the screens that claim `route`.
        #[cfg(test)]
        fn claimants(route: &Route) -> Vec<&'static str> {
            let mut names = Vec::new();
            $(
                if <$name::Registration as Screen>::handles(route) {
                    names.push(stringify!($name));
                }
            )*
            names
        }
    };
}
