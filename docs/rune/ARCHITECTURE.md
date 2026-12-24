# Rune desktop app: architecture

`crates/rune-desktop` (binary `archductor-rune`) is the Archductor desktop app
rebuilt on [Rune](https://github.com/anomalyco/rune), a native GPU-rendered
Rust UI framework. It will replace the Electron app in `desktop/`, which keeps
shipping until then. **Do not edit `desktop/`.**

This file and PARITY.md (the screen-by-screen work packages, written by the
inventory work and landing beside this file) are all you need to build a
screen. The
bar your code must meet is in [QUALITY.md](QUALITY.md); known problems not to
copy from Electron are in [CLEANUP.md](CLEANUP.md).

## Build and run

The crate is **its own Cargo workspace on its own toolchain** (Rust 1.99.1,
pinned in `crates/rune-desktop/rust-toolchain.toml`). Rune's manifests do not
parse on the 1.98 toolchain the rest of the repository uses, so the crate is
excluded from the root workspace. Run every cargo command from
`crates/rune-desktop/`, or use the make targets from the repository root:

| Command | What it does |
| --- | --- |
| `make rune-check` | fmt, clippy, tests. Exactly what the `Rune desktop` CI lane runs. |
| `make rune-snap` | Render the app on fixture data to `target/rune-snapshots/app.png`. No daemon, no window. |
| `make rune-dev` | Open the app against this branch's dev daemon. |

`cargo test` needs no GPU, display or daemon. Never set `opt-level = 1` for
tests: rustc 1.99.1 on aarch64 miscompiles at that level.

Open at most one Rune window at a time, and prefer headless checks. Any
`--snap`, `--tree` or `--script` flag makes the binary headless: it draws the
fixtures from a fake daemon and exits.

```sh
cd crates/rune-desktop
cargo run -- --snap out.png --scene workspace --theme light --size 1280x820 --settle
cargo run -- --tree tree.json --settle
```

Scenes (`workspace`, `split`, `split-down`, `archductor`, `settings`,
`search`) are listed in
`src/app.rs`. Add one when your screen has a state worth looking at.

## Layout

```
src/
  app.rs        builds the app: one path for window, headless and tests
  state/        AppState, Route, Nav, Inventory
  update.rs     Msg + update: every shell-level state change
  daemon/       the only code that talks to archcar
  os/           the only code that touches the computer: window, links, files, programs, log
  domain/       what the daemon's records mean, as typed values
  settings/     Appearance (from the daemon) and DevicePrefs (one local file)
  theme/        every design token
  strings.rs    every word a person reads, one file per screen in strings/
  ui/           shared components
  shell/        window frame: sidebar, toolbar, app-wide keys
  screens/      one folder per screen + the registry
  testing/      Harness, fake-daemon fixtures, PNG and tree dumps
tests/quality/  source checks that enforce QUALITY.md
```

## State and update

There is one state tree, `AppState` (`src/state/mod.rs`), owned by the Rune
runtime:

| Field | Holds |
| --- | --- |
| `daemon` | The handle for daemon calls, and which daemon it is (`identity()`, `label()`, `epoch()`). |
| `connection` | Whether the daemon is reachable. |
| `inventory` | Repositories, workspaces (as typed `WorkspaceFacts`) and Archductors, as last read. |
| `nav` | The current `Route` and back/forward history. |
| `appearance` | Mode, accent, density, the colours a person set, fonts and terminal options, as saved in the daemon. |
| `prefs` | `DevicePrefs`: what this device remembers. |
| `shell` | Sidebar pane, the notice line. |
| `os` | The host (real or scripted), the log, the platform, window focus. |
| `screens` | One field per screen: `app.screens.<name>` is that screen's `State`. |

Rules:

- **Views read; update functions write.** A view is
  `fn(&AppState, ...) -> El`. Event handlers do not edit state inline; they
  call an update function with a message.
- **Shell-level changes** go through `update::update(state, Msg)`. In a view:
  `.on_press(send(Msg::Navigate(route)))`.
- **A screen's own changes** go through that screen's
  `update(app: &mut AppState, msg: Msg)` in `screens/<name>/update.rs`, with
  its own `Msg` enum. In a view:
  `.on_press(|app: &mut AppState| update(app, Msg::Retry))`.
- **Do not add fields to `AppState` or variants to `update::Msg` for one
  screen.** Keep them in your screen's `State` and `Msg`. Shared facts that
  several screens need (the inventory is the model) belong in `state/`, as
  their own small module, added in their own small PR.
- State that the daemon owns is never invented locally. Read it, show it, ask
  the daemon to change it, and let the daemon's event bring the new value.

## Navigation

`Route` (`src/state/nav.rs`) names every place in the app: `Dashboard`,
`Attention`, `History`, `Settings`, `Achievements`, `Workspace { name }`,
`Archductor { id }`. Go somewhere with `Msg::Navigate(route)`; `Msg::Back` and
`Msg::Forward` walk the history (also Cmd+[ and Cmd+]).

A route says *which screen*; where you are *inside* a screen (the open chat,
the selected file) is that screen's state.

The workspace screen shows up to two **panes**, each one workspace. Which
workspaces are open, which pane has focus and how they are split is
`prefs.view(&daemon_id).panes`, a `PaneLayout` keyed by workspace id, and that
is the only place it lives: it is what gets restored, and a rename needs no
fix-up. Change it through `screens::workspace::Msg` (`OpenInSplit`,
`OpenInPane`, `FocusPane`, `ClosePane`, `SwapPanes`, `SetDirection`), never by
writing the layout yourself. One rule ties it to the route:
`Route::Workspace { name }` is always the workspace in the focused pane.

- `Msg::Navigate` to a workspace shows it in the focused pane, or focuses the
  pane that already has it. It adds a history entry.
- Moving focus between panes, or closing one, calls `Nav::replace`: the route
  follows the focus without adding history, so Back never just hops panes.
- Closing the last pane replaces the route with the dashboard.

**Chats.** Which chat a pane is on is `prefs.view(&daemon_id).last_chats`,
read with `chats::selected`. Everything that changes it goes through
`screens::workspace::chat_tabs::Msg`: `New { workspace, agent }` opens a chat
(pass `agent: Some(key)` to pick the agent, as the composer does when a person
picks a model of another agent), `Select`, `Close`. What a person attached on
a new chat's first screen leaves with the next message: the sender calls
`chat_tabs::context::take(app, chat)`, puts `domain::chat::context::preamble`
in front of what the agent gets and `markers` after what the reader sees, and
calls `restore` if the send fails.

Panes are restored once per machine, on the first *current* inventory read
(`Screen::on_inventory`), never from cached lists: a workspace that no longer
exists is dropped, and anything that tries to open a workspace before then is
queued and replayed.

When the daemon renames or deletes a workspace, `update` re-points or drops
the affected routes for you.

## Adding a screen

Every route has a screen folder. To add one:

1. Create `src/screens/<name>/mod.rs` with your registration:

   ```rust
   mod state;
   mod update;
   mod view;
   #[cfg(test)]
   mod tests;

   pub use state::State;
   pub use update::{update, Msg};

   pub struct Registration;

   impl Screen for Registration {
       type State = State;

       fn handles(route: &Route) -> bool {
           matches!(route, Route::History)
       }
       fn title(_app: &AppState) -> String {
           strings::history::TITLE.to_owned()
       }
       fn view(app: &AppState, cx: &mut Cx<AppState>, ui: &mut Ui) -> El {
           view::view(app, cx, ui)
       }
       fn on_enter(app: &mut AppState) {
           update(app, Msg::Load);
       }
       fn on_daemon_event(app: &mut AppState, event: &ArchcarEvent) {
           update::on_daemon_event(app, event);
       }
   }
   ```

2. Write `state.rs` (`#[derive(Default)] pub struct State`), `update.rs`,
   `view.rs`, `tests.rs`, and `model.rs` if the view needs derived data.
3. Put your copy in `src/strings/<name>.rs` and add one `pub mod <name>;`
   line to the sorted list in `src/strings.rs`.

That is all: your screen's state is `app.screens.<name>`, and the shell
already routes to it. **A brand-new screen** (a route that does not exist yet)
also needs one line in the `registry!` list in `src/screens/mod.rs` and a
`Route` variant; the test there fails until exactly one screen claims every
route.

Files you should not need to touch: `app.rs`, `update.rs`, `state/mod.rs`,
`shell/`, another screen's folder. If you do, keep that change in a separate
small PR, because other agents are working in parallel.

Split big screens. The workspace screen is several work packages; give each
panel its own submodule (`screens/workspace/chat/`, `.../diff/`) with its own
`state`, `update` and `view`, composed by `screens/workspace/view.rs`.

## Drawing

A screen's view gets `ui: &mut Ui` (`src/ui/mod.rs`):

- `ui.theme` — the resolved tokens. See "Theme".
- `ui.kit` — [rune-kit](https://github.com/anomalyco/rune/tree/dev/crates/rune-kit)
  components drawn in our theme: `Button`, `TextInput`, `Menu`, `Tabs`,
  `Badge`... Finish a builder with `.build(&ui.kit)` and **key the result**:
  `.build(&ui.kit).key("retry")`.
- `ui.overlays` — menus, popovers, dialogs: `.build(&ui.kit, &mut ui.overlays)`.

Use a shared component from `src/ui/` when there is one, a kit component when
there is not, and build from `rune::{row, col, el, text, icon}` only for what
both lack. Anything a second screen could use goes in `src/ui/`. The component
gallery (`src/screens/gallery/`, `cargo run -- --scene gallery`) shows every
one of these wired the way a screen wires it; copy from there.

| Need | Use |
| --- | --- |
| Text | `ui::label(text, typography::BODY, theme.text.body)` |
| Icon-only button | `ui::icon_button(&icons::PLUS, label)`, `ui::danger_icon_button`, `ui::icon_toggle` |
| On/off | `ui::switch`, `ui::toggle_button` |
| One of a few | `ui::Segments::new(..)` (segmented control), `ui::Segments::tabs(..)` (tab strip) |
| One of many | `ui::Select::new(key, label).choices(..).current(..).build(app, ui, on_choose)` |
| Menu on a button | `ui::menu::Menu::new(key, label).entry(Item::new(..)).build(app, ui, trigger)` |
| Menu on right-click | `ui::menu::context(row, row_key, label, \|app\| entries)` |
| Form in a dialog | `ui::dialog::Dialog::new(key, title)..build(app, ui)`, opened with `overlay::Msg::OpenDialog` |
| "Are you sure?" / "Name it" | `overlay::ask(app, Prompt::confirm(..))`, `Prompt::input(..)`; `.destructive()` for anything that discards |
| Tell the person something | `overlay::toast(app, Toast::success(..))`; errors get `Toast::error(..).detail(reason)` |
| More about a row on hover | `ui::PeekCard::new(key, label).build(app, ui, row, \|ui\| card)` |
| Two resizable panes | `ui::Split::columns(key, label, ratio)..build(ui, first, second, on_change)` |
| Status word | `ui::status_pill(ui, StatusTone::Warning, text)` |
| Page title and actions | `ui::PageHeader::new(title).detail(..).action(..).build(ui)` |
| Nothing to show | `ui::empty_state(..)`, or `ui::EmptyState::new(..).action(button)` |
| A daemon action that takes a while | `ui::AsyncRow` with an `ui::AsyncAction` in your state |
| "5m ago" | `ui::timestamp(ui, value)`; the words are `strings::time::relative` |
| App icon | `ui::icons::NAME` (Lucide outlines; add a glyph there, never inline SVG) |
| File or folder icon | `ui::file_icon(path)`, `ui::folder_icon(path, open)` (Material icon theme, `assets/file-icons/`) |
| Workspace git state | `ui::git_glyph` |
| Is this chat on screen, being looked at, finished unseen | `screens::workspace::alerts::{on_screen, viewing, mark, workspace_finished}` |

| Where a workspace stands | `domain::Stage::of(facts)`: the one classifier. `ui::stage_dot`, `ui::stage_color`; the words are `strings::workspaces::stage` |
| Lines added and removed | `ui::diff_stat(ui, additions, deletions)` |
| A workspace's menu (open, pin, rename, archive, restore, delete) | `ui::workspace_menu::context(row, key, name)` on the row and `ui::workspace_menu::button(app, ui, key, name)` beside it |

### Overlays

`app.overlays` (`src/ui/overlay/`) owns everything that draws above the page:
a stack of open menus, selects and dialogs, the toasts, and the one peek card.
Because there is one stack, Escape closes only the top overlay, a press
outside closes a menu, and focus goes back to what opened it. Screens do not
keep their own "is this menu open" booleans: open state is
`app.overlays.is_open(key)`, changed by sending an `overlay::Msg` through
`overlay::update`. The context menu, prompts and toasts are drawn by
`overlay::host`, which the shell calls after the screen; a screen's own menus,
selects and dialogs are drawn where the screen builds them. Toast and peek
timers run from `overlay::poll`, the app's per-frame hook. Their durations are
`theme::motion` tokens.

Rune facts that bite:

- Everything is flex and **nothing shrinks** unless you say `.shrink()`. A
  scroll area needs a bounded ancestor and `.min_h(0.0)` on each column
  between.
- Text is one line until `.wrap()`; `.truncate()` needs a bounded width.
- `.center_y()` is cross-axis: in a `col()` it centres horizontally.
- Sibling keys must be unique. Scope list keys with the item's id:
  `format!("workspace-{name}")`. Keys are how tests find elements.
- Avoid `blur` and backdrop effects: the CPU renderer the tests use cannot
  draw them.

The pinned Rune revision is in `Cargo.toml`. Its API reference is the source
at that revision: `crates/rune/README.md`, `crates/rune-kit`, `examples/`.

## Theme

`src/theme/` is the only place a colour, size, radius, duration or font value
is written (`tests/quality/no_raw_literals.rs` enforces it). It was ported from the
Electron tokens: dark and light, the five accents (Champagne default, Ivory,
Sage, Steel, Mauve) or a custom colour, three densities, and the sixteen
colours a person may set themselves.

The shell builds one `Theme` per frame from `app.appearance` and what the
computer reports (dark or light, reduced motion), so a change saved in the
daemon, or a change to the system appearance, is drawn on the next frame.

```rust
let theme = &ui.theme;
col()
    .fill(theme.surface.panel.into())
    .padding(space::LG)
    .gap(space::SM)
    .radius(radius::MD)
    .child(ui::label(title, typography::HEADING, theme.text.heading))
```

- Colours depend on mode and accent, so they are fields of `Theme`:
  `surface`, `text`, `border`, `overlay`, `status`, `tint`, `diff`, `syntax`,
  `code`, `shadow`, `accent`. `.into()` turns one into a Rune colour.
- Colours with one meaning each have their own group. Use these, not a
  status colour that happens to look right: `theme.git` (where a branch
  stands), `theme.tier` (achievement tiers), `theme.workspace` (Dashboard and
  History status), `theme.ansi` (the 16 terminal colours; `ansi.indexed(n)`),
  `theme.terminal` (the terminal's ground, text, cursor and selection).
- Text on a tinted background has its own token: `accent.on_fill` on
  `accent.fill`, `accent.on_wash` on `accent.wash`, `tint.x.foreground` on
  `tint.x.background`. `theme::tests` holds every such pair to WCAG AA, in
  both modes and all five accents; add your pair there when you add a token.
- Spacing, radii and control sizes do not change: `theme::space`,
  `theme::radius`, `theme::size`. What changes with density is in
  `theme.density`; its rows also grow with a larger font size.
- **Text styles** are the constants in `theme::typography` (`BODY`, `CODE`,
  `TERMINAL`...). They are written at the default size and scaled to the
  person's UI, code and terminal font sizes when they become a Rune style,
  so `ui::label(.., typography::BODY, ..)` and `.font(typography::BODY.into())`
  always follow the setting. Never build a `rune::TextStyle` yourself. The
  font families sit behind Rune's sans and mono slots; the shell keeps them
  in step with the setting.
- **Motion** is `theme.motion`: durations in seconds (`instant`, `fast`,
  `base`, `slow`, `stagger`, `cycle`), already zero when the system asks for
  reduced motion. `theme.motion.tween(theme.motion.fast, Easing::Enter)`
  makes a Rune animation. Before looping an indicator, check
  `theme.motion.loops`; when it is `false`, draw the indicator still.
- Missing a token? Add it to `src/theme/` with a name that says what it is
  for. Do not write the number in your view.

To see every token, run `cargo test sheet`: it writes one token sheet per
mode and accent, and one per density, to
`target/rune-snapshots/tokens-*.png`.

## Talking to the daemon

`src/daemon/` is the only code that reaches archcar. It wraps core's
`ArchcarClient`; requests, responses and events are the types in
`crates/core/src/archcar/protocol.rs`. Never redeclare them, and never open
the daemon's files or database yourself.

```rust
pub fn update(app: &mut AppState, msg: Msg) {
    match msg {
        Msg::Load => {
            app.screens.achievements.load = Load::Pending;
            app.daemon.request(ArchcarRequest::GetAchievements, |app, response| {
                update(app, Msg::Loaded(response.and_then(|response| {
                    expect_response!(response, ArchcarResponse::Achievements { summary } => summary)
                })));
            });
        }
        Msg::Loaded(Ok(summary)) => { /* store it */ }
        Msg::Loaded(Err(error)) => { /* show error.to_string() */ }
    }
}
```

- `app.daemon.request(request, apply)` sends off the UI thread and runs
  `apply` on it with `Result<ArchcarResponse, DaemonError>`. `apply` always
  runs exactly once.
- **A refusal is already an `Err`.** On the wire the daemon reports failure
  as a successful reply of type `error`; `Transport::send` turns that into
  `DaemonError::Refused(message)` in one place, so no caller has to check.
  `expect_response!` then unwraps the variant you expect.
- `app.daemon.run(work, apply)` does several round trips as one job. `work`
  returns a `Result`, and `apply` gets it.
- `DaemonError` is typed: `Unreachable`, `TimedOut`, `Busy`,
  `ServiceNotStarted`, `Refused`, `NotAuthorized`, `UnexpectedResponse`,
  `Ssh(..)`, `Superseded`... Branch on the variant; show `to_string()`, which
  is always a sentence from `strings.rs`. Never match on error text.
- No request outlasts 30 seconds (`daemon::Limits`), on any transport.
- **Events:** implement `Screen::on_daemon_event`. It is called for every
  `ArchcarEvent`, whether or not your screen is showing. The shell already
  re-reads the inventory on the events that change it; read
  `app.inventory`, do not list workspaces yourself.
- **The inventory is three lists read apart** (`state::List`: workspaces,
  repositories, Archductors), each a request of its own, so a slow one
  holds up nothing but itself. An event re-reads only the lists it can
  change (`update::lists_changed_by`). `Screen::on_inventory` follows a
  read of the workspaces and `Screen::on_archductors` a read of the
  Archductors. A screen that needs one list asks `app.inventory.has(..)`
  for it; `app.inventory.load()` is ready only when all three are.
- **Gaps:** the event stream has no replay. When it reopens after a drop,
  the shell re-reads the inventory and calls `Screen::on_resync` on every
  screen. If your screen keeps something current from events, re-read it
  there. `Msg::Resync` does the same on demand (window focus).
- Never block in a view or an update function.
- **Keeping what you read:** hold it in a `state::Resource<T>`. It keeps
  the last good value through a failed read, stops reads overlapping
  (`begin`), and tells you when one more is owed (`finish`). Do not write
  the in-flight flag by hand.
- **Waiting on the clock** (a debounce, a poll, a cache going stale):
  update functions have no clock. Keep the wait in a `state::Deadline`, ask
  for it with `.set(seconds)`, and step it in `Screen::on_tick`, the frame
  hook every screen gets. Name the seconds; no bare numbers.

### Which machine

The app talks to one daemon at a time: this computer's, a saved machine, or
one the environment pins it to. That is `app.daemon.identity()`, a
`DaemonId` (`Local`, `Saved(id)`, `EnvPinned(address)`), and
`app.daemon.label()` is its name for the UI.

- **Key anything that belongs to one machine by `DaemonId`**: a cache, a
  draft, saved view state. Workspace names repeat across machines.
- Switch with `Msg::SwitchMachine(id)`. The target must answer first; if it
  does not, nothing changes and the sidebar says why. The CLI's
  `archductor remote use` switches a running app the same way: the selection
  is read again for every connection.
- A switch starts a new **epoch**. The shell resets the inventory, the
  route and every screen's state, and any answer still in flight arrives as
  `Err(DaemonError::Superseded)`: treat it as "nothing happened".
- Work that must stay on one machine across a switch, or spans two, asks
  for `transport.pinned(&id)` inside `run`.
- `daemon::machines` lists, saves, renames and forgets saved machines
  through core's files, which the CLI shares. Tokens go in and never come
  back out to UI code.
- Everything about *finding* a daemon is core's: socket paths, the endpoint
  file, service units, starting a sidecar. `tests/quality/daemon_uses_core.rs`
  fails on a local copy.

## The operating system

`src/os/` is the only code that starts a program, opens a path or a link,
shows a native dialog or writes the log. Screens call it; they never reach
for `std::process`, `rune::open_path` or `tx.open_url` themselves.

| Need | Call |
| --- | --- |
| Follow a link from agent output | `os::open::follow_link(app, tx, href, folder)`. Web and mail links open outside; a file in the workspace comes back as a `FileLink` for you to show in a file tab; anything else is refused with a notice. The policy table is in `os/links.rs`. |
| Open a known web link | `os::open::open_url(app, tx, url)` |
| "Open in" menu rows | `os::open::entries(app, PathKind::Folder)` gives each row's label and `Availability`. Draw unavailable rows disabled, with `reason()` as help text. |
| Open a path | `os::open::open_path(app, path, Opener::Editor(Editor::Cursor))` |
| Folder picker | `os::window::pick_folder(tx, title, start_in, \|app, choice\| ..)` |
| Run `git` or `gh` | `os::run(app, \|host\| github::list_repositories(host), \|app, result\| ..)`. The work runs off the UI thread. |
| Write to the log | `app.os.log.write(Category::Open, "..")`, in `<state>/logs/rune-desktop.log` |
| Notify, or play the finished-chat sound | `app.os.alerts.notify(&app.os.log, notice)`, `.chime(..)`, `.disturb()`. Decide *whether* with `domain::alerts` first. Tests read `app.os.alerts.calls()`. |
| Which platform | `app.os.platform`, never `cfg!` in a view |

Rules:

- **Paths belong to the machine that holds the files.** While a remote
  machine is connected, `os::open::availability(app, action)` is
  `Unavailable` with a sentence that says why. Ask before you draw the
  control, so it is disabled and explained rather than failing on click.
- **Handlers that open links or dialogs take the transaction:**
  `.on_press(|app: &mut AppState, tx: &mut Tx| ..)`.
- **Tests never touch the real computer.** `Launch::fake` gives a scripted
  host: script it with `app.os.host.answer("gh", "api", Ok(json))`,
  `.install("code")`, `.create(path)`, and assert on `app.os.host.calls()`.
  Links and dialogs are read back from the runtime:
  `harness.runtime().take_url_requests()`, `.file_dialog()`,
  `.resolve_file_dialog(..)`.
- **Window controls.** macOS keeps its traffic lights. On Windows and Linux
  the window has no native title bar and `shell/caption.rs` draws minimize,
  maximize or restore, and close at the end of the toolbar. To draw another
  platform's frame in a test, set `state.os.platform`.

## Strings

Every word a person reads is under `src/strings/`, in your screen's own
file (`src/strings.rs` only lists the modules and holds what all share):
constants for fixed copy, small functions for copy with values in it.
Sentence case; Title Case only for product names; one word per thing
(workspace, repository, chat, pull request). `tests/quality/copy_style.rs` and
`tests/quality/no_raw_literals.rs` check this.

## Settings

- **Appearance** (mode, accent, density, colours, fonts, terminal scrollback)
  is saved by this computer's daemon, in `[customization.view]`, and shared
  with every surface. Another machine never brings its own look: when one is
  selected, `daemon::inventory::read_view` still asks the local daemon
  (`LOOK_OWNER`), and settings that write the look do the same, through
  `daemon::inventory::ask_look_owner`. `settings::Appearance` is the typed form: `ModePreference`,
  `AccentChoice`, `Density`, `ColorOverrides` keyed by `ColorKey`, `Fonts`.
  Read `app.appearance`; change it by saving settings through the daemon and
  sending `Msg::Refresh`, which reads it back (the daemon has no
  settings-changed event yet). `DevicePrefs::last_appearance` remembers the
  last look read, only so the window opens in it.
- **Device preferences** are `settings::DevicePrefs`: one typed, versioned
  JSON file in Archductor's state directory (`rune-desktop-prefs.json`, beside
  the CLI's and the daemon's state). Do not write another file.

  | Section | Holds |
  | --- | --- |
  | `prefs.chat` | The agent and model a new chat starts on. |
  | `prefs.sounds` | Which sounds play. |
  | `prefs.keymap` | Changed shortcuts: `CommandId` to `rune::Chord`s. Unchanged commands are absent. |
  | `prefs.window` | Sidebar width and open state, terminal dock open state. |
  | `prefs.updates` | The update the person dismissed. |
  | `prefs.view(&app.daemon.identity())` | Per daemon: pinned workspaces, folded sidebar sections, layout preset and last chat per workspace, open panes. |

  - **To remember something**, add a field with a serde default to the
    section it belongs to, change it in an update function and call
    `update::save_prefs(app)`. That returns at once; the file is written a
    moment later, off the UI thread, once for however many changes arrived.
  - **Anything about a workspace or a chat goes in the per-daemon view,
    keyed by its id** (`domain::WorkspaceId`, `domain::ChatId`), never by
    name and never by a built-up string. Ids survive a rename; names do not.
    `app.daemon.identity()` is the `DaemonId`, so two daemons never share a
    pin, and a switch shows the other daemon's view with no code of yours.
  - **You do not clean up.** After every current inventory read the shell
    checks the view against the daemon (`settings/view/reconcile.rs`): an id
    the daemon gave to another workspace, or another daemon behind the same
    connection, drops what was remembered; a workspace that is only hidden
    (a delete in progress) keeps it; one gone for 30 days is forgotten.
    Validate what you read all the same: a remembered chat may have been
    closed.
  - **To change what a saved field means**, bump `PREFS_VERSION` and add a
    step to `settings/migrate.rs`, with a test that reads a file of the old
    shape.
  - A file that cannot be read is moved aside and the person is told; a file
    from a newer build is left alone and nothing is written that run.
  - Nothing is imported from the Electron app. Its preferences are in
    Chromium's storage, which this app cannot read, so a person switching
    over starts with defaults for these. Everything the daemon stores
    carries over.

### The settings screen

`screens/settings/` draws the section list, the search field and the open
section. To add a section, add a `Section` variant and an arm in
`view::section`. To add a row:

- Draw it with `row::SettingRow`, and give the control the row's title as
  its label. A test checks that every row's control carries its title.
- List it in the section's `entries()`, so search finds it and can scroll
  to it.

Repository behavior is a table (`repository/table.rs`): a new setting the
daemon keeps in its TOML is one new entry there, and the page, search and
save follow. Layer text is read and changed through
`settings::SettingsSource`, never as strings. Edits stay on the page until
Save, which reads the layer again and changes only the edited keys.

## Testing

Every screen ships with tests in `src/screens/<name>/tests.rs`
(`tests/quality/screens_have_tests.rs` fails otherwise). They run the real app against
a fake daemon through `testing::Harness`:

```rust
use crate::testing::{fixtures, FakeDaemon, Harness};

#[test]
fn shows_achievements_and_opens_one() {
    let daemon = FakeDaemon::with_inventory(fixtures::inventory());
    daemon.respond(|request| match request {
        ArchcarRequest::GetAchievements => Some(achievements_response()),
        _ => None,
    });
    let mut app = Harness::builder().daemon(daemon).route(Route::Achievements).start();

    let tree = app.dump_tree("achievements");   // target/rune-snapshots/achievements.tree.json
    assert_eq!(tree.find("achievement-first-merge").unwrap().role, "button");
    app.assert_accessible();

    app.click("achievement-first-merge");
    assert!(app.has("achievement-detail"));
    app.snapshot("achievements-dark");          // target/rune-snapshots/achievements-dark.png
}
```

| Harness call | Use |
| --- | --- |
| `Harness::new()`, `Harness::builder().light().size(w, h).route(r).daemon(d).start()` | Start the app. Add `.prefs(store)` to keep preferences in a file and test a restart. |
| `app.daemon` | The `FakeDaemon`: `respond(..)` scripts answers, `update_inventory(..)` edits the lists, `requests()` shows what was asked, `set_unreachable(..)` takes it down, `set_delay(..)` makes it slow, `drop_streams()` cuts the event stream, `set_identity(..)` and `refuse_switch(..)` play another machine, `set_self_id(..)` plays another daemon behind the same connection. |
| `app.click(key)`, `app.type_into(key, text)`, `app.press(key, mods)` | Input. |
| `app.drag_start(key)`, `app.drag_to(key)`, `app.drag_end()` | Drag one element onto another; drop targets only exist between start and end. |
| `app.set_window_focused(bool)` | The window losing or gaining the OS focus. |
| `app.dispatch(Msg)`, `app.change(\|state\| ..)` | Send a shell message; run a screen's `update`. |
| `app.emit(event)` | Deliver a daemon event. |
| `app.state()`, `app.has(key)`, `app.has_text(s)`, `app.tree()` | Assert. |
| `app.secondary_click(key)`, `app.hover(key)`, `app.click_at(x, y)`, `app.wheel_at(x, y, d)`, `app.click_role(role, name)` | Pointer input for menus, peek cards and outside presses. |
| `app.focused()`, `app.focus_by_role(role, name)` | Where keyboard focus is; move it. |
| `app.advance(seconds)` | Let time pass on the app clock: toasts expiring, hover delays. |
| `app.snapshot(name)`, `app.dump_tree(name)` | Write a PNG; write the element tree. |
| `app.assert_accessible()` | Fail on pressable elements with no role or name, duplicate keys, or audit issues. |

`testing::fixtures` has the starting inventory and builders
(`fixtures::workspace(..)`, `with_pull_request(..)`, `archductor(..)`). Add
fixtures for your screen's data beside your tests, not to the shared file,
unless two screens need them.

`a_real_daemon_fills_the_sidebar` runs the whole app, with no window, against
a real daemon: core's server started inside the test on scratch directories.
It runs with every other test and writes `target/rune-snapshots/live.png`.
No test is `#[ignore]`d in this crate; a test that needs something builds or
starts it (`the_real_cli_and_the_app_agree_in_both_directions` builds the
CLI, or takes the one named by `ARCHDUCTOR_CLI`).

Render dark and light, and **look at the PNGs**. CI uploads them as the
`rune-desktop-snapshots` artifact. For the PR body, commit the ones worth
showing under `docs/rune/screenshots/<wp>/` (GitHub takes no image uploads
from the CLI) and link them by commit; WP-30 clears that folder at
switch-over. There are no golden-image comparisons yet; assert on the tree
and on state.

## Naming

| Thing | Convention |
| --- | --- |
| Screen folder, registry line, `app.screens` field | `snake_case`, the route's name: `history` |
| Screen types | `Registration`, `State`, `Msg` inside the screen's module |
| Element keys | `kebab-case`, prefixed by what it is: `workspace-<name>`, `page-settings`, `history-row-<id>` |
| Strings | `strings::<screen>::UPPER_SNAKE` constants, `lower_snake` functions |
| Tokens | named for their use, not their value: `size::ICON`, never `size::PX_14` |
| Words | workspace, repository, chat, pull request, agent session, Archductor |

## Bumping Rune

Rune is pre-release and pinned by commit. To move: change the `rev` on both
`rune` and `rune-kit` in `Cargo.toml` to the same new `dev` commit, match
`rust-toolchain.toml` to Rune's, run `make rune-check`, look at the snapshots,
and land it as its own PR.
