> Appendix to [`../PARITY.md`](../PARITY.md). Reading notes from the Rune repository. Nothing here was verified by building or running Rune. Rune is pre-release and changes fast; re-check against the pinned revision before relying on a line number.

# A6. Rune inventory: what it provides today and what we must build

Source: a shallow clone of `github.com/anomalyco/rune` at `62e6d897`, the revision `crates/rune-desktop` pinned when this was written. Read-only: nothing was built or run. Paths are relative to the Rune repository root. `KC/` = `crates/rune-kit-core/src/`, `H/` = `crates/rune-headless/src/`.

Evidence levels used below:
- **verified** = pub item / cfg gate / module doc read in source.
- **doc-claim** = stated in rustdoc or README, body not read. Performance numbers are always doc-claims.
- **unverified** = not checked; listed at the end of each section.

## 0. Things to know before reading the rest

- **Pre-release, high churn.** "Rune is pre-release. Pin a rev of `dev`" (`README.md`); `CHANGELOG.md:3` says there are no releases; every crate is `0.0.1`; the changelog is one 1.2 MB `## dev` section. No external PRs are accepted (issues only). MIT. Toolchain pinned to Rust `1.99.1`, edition 2024 (`rust-toolchain.toml`).
- **The stack is fully first-party; several docs are stale about this.** `Cargo.lock` (319 packages) has no `winit`, `wgpu`, `accesskit`, `taffy`, `parley`, `vte`, `qrcode`. `PLAN.md:23,28,31,32` and parts of `crates/rune/README.md` still say wgpu / Taffy / AccessKit / Parley / vendored winit. The real crates are `rune-gpu` (direct Metal, DX12, Vulkan, WebGPU), `rune-window`, `rune-a11y`, `rune-layout`, `rune-text`. `winit::` paths in source are an alias onto `rune-window`.
- **Docs lag code in both directions.** `ELECTRON.md` understates Linux (native menus, runtime URL-scheme claim and `native_view` all have Linux source backends). `ARCHITECTURE.md`/`PLAN.md` say 80 highlight languages; source has 190 names (4 disabled). `ELECTRON.md` links into `crates/rune/src/{native_menu,tray,popup_menu,…}` are stale: implementations live in `crates/rune-shell/src/*`, builders in `crates/rune-host/src/app/*`, element API in `crates/rune-el/src/*`.
- **`rune-headless` is not headless rendering.** It is design-system-agnostic WAI-ARIA behaviour primitives (`H/lib.rs:1-11`). Offscreen rendering and test tooling live in `rune::Runtime` and `crates/rune-devtools/src/tooling*`.
- **Feature flags that bite us:** `markdown`, `mermaid`, `math` are off by default even on `rune-kit` (`crates/rune-kit/Cargo.toml:13,22-28`); `native-file-dialog` and `hot` are off by default on `rune`; `audio-decode` (mp3/ogg/etc.) is off by default. `rune-notify`, `rune-update`, `rune-i18n`, `rune-fs-watch`, `rune-http` are separate crates that `rune` does not re-export.

## 1. App model

1. **Shape:** one process, one plain Rust state struct `S`, a view `fn view(s: &S, cx: &mut Cx<S>) -> El`, started with `rune::run(AppSpec::new(title, size, init, view))` or the `App` builder (`examples/hello/src/main.rs:14-34`).
2. **Elements:** builders `row()`, `col()`, `el()`, `text()`, `rich()`; no macros, no DSL. Retained identity comes from explicit `.key("…")` strings (`crates/rune/README.md` "Core model").
3. **Events:** handlers are closures queued between frames with `&mut S` (and optionally `&mut Tx`): `.on_press(|s: &mut S| …)`, `.on_drag`, `.on_key`, `.on_edit`. After handlers run, `view` re-runs and spring tracks retarget.
4. **No signals / no virtual-DOM diffing semantics to port.** SolidJS fine-grained reactivity maps to: `Tracked<T>` + `region(key, || …)` for scoped re-evaluation, `Selector<T>` for cached derived data, `rune::memo` for subtree reuse (`crates/rune/README.md` "Derived data and reactive regions").
5. **High-frequency values** bypass `view`: `Live<T>` / `LiveText` bound with `El::live_*`, `Tx::live_only()`.
6. **Threads:** view, layout, animation sampling, paint and GPU submit all run on the UI thread today. A general render thread is **Target**, not built (`PLAN.md:97-107`, milestone M8 `PLAN.md:236`). A slow `view` or handler stalls frames.
7. **Background work:** `rune::task::spawn(name, FnOnce)` on a shared pool (`crates/rune-core/src/task.rs:173`), `spawn_after` (`:211`), `task::serve(name, Receiver<T>, each)` = dedicated named thread draining an `mpsc` channel (`:231`), `rune::Latest<T>` for debounced latest-wins queries. **No async runtime**; tokio is not used by Rune.
8. **Getting results back to the UI:** `AppHandle<S>::update(|s, tx| …)` runs the closure on the UI thread in call order and commits next frame; `update_if` returns whether view-visible state changed, so no-op messages cost no redraw (`crates/rune-host/src/app/handle.rs:260,272`). `AppHandle::wake` (`:39`). Several updates drained together commit once.
9. **Talking to our daemon (Unix socket / TCP):** Rune provides nothing socket-specific (`rune-unix` is fd/poll/socketpair plumbing, not a client API). Pattern: in `App::on_ready` (runs after frame 1) spawn a `std::thread` (or own a tokio runtime on a background thread) that owns `std::os::unix::net::UnixStream` / `TcpStream`, decodes frames, and calls `handle.update_if(move |s, _| s.apply(event))`. Outbound requests go through an `mpsc::Sender` held in `S`. `examples/electron-port/src/main.rs:121-163` shows the `app.handle()` + `on_ready` wiring; `examples/fetch/src/lib.rs` shows `update_if` from a worker. A tokio+Rune pairing is not exercised anywhere in the repo (nothing prevents it).
10. **Streaming at token rate:** batch daemon events per frame inside one `update_if`; for the live message use `Markdown::for_stream` (incremental re-parse from the last top-level block) and `virtual_rows_append_only` so appends do not re-key the list (section 3).
11. **Startup:** `AppSpec::init` builds state, `AppSpec::setup` gets a waker, `App::on_ready` is for network/tray/secondary windows; land initial data with `tx.instant()` so nothing animates in.
12. **Explicit state machines:** `rune::machine` (enum state + pure `step` returning effects, `Attempt` tokens to fence stale timers/replies) is the house style for modal/timed flows.
13. **Hot reload:** `rune dev` (or the `hot` feature) hot-patches function bodies via `subsecond::HotFn` and an external Dioxus `dx` pinned to exactly 0.7.10, on macOS/Linux; Windows defaults to watch-and-restart. Signature/struct/import/dependency edits restart. Measured ~1 s minimal, ~8 s on larger apps (`PLAN.md:161-164`). Token/literal live reload is Target.
14. **Styling model:** no CSS, no stylesheets, no cascade. Style is builder calls per element (`.fill`, `.radius`, `.border`, `.shadow`, `.font`, `.gap`, `.px`, `.motion`). Reuse = Rust functions.
15. **Layout:** first-party flexbox + CSS grid + block (`rune-layout`). Differences from the browser that will bite a port: `flex-shrink: 0` by default, text is single-line until `.wrap()`, borders take 0 layout width unless `.border_layout()`, a grown scroll viewport needs a bounded ancestor plus `.min_h(0.0)` on every intermediate column (`crates/rune/README.md` "Layout rules", "Layout differences from CSS").
16. **Theming, core level:** `rune_core::Theme` = named colours + numbers per mode, loadable from JSON with `Theme::from_json(src, dark)` (`crates/rune-core/src/theme.rs:204`, needs the `json` feature). Built-in tokens via `rune::tok`.
17. **Theming, kit level:** components read a `Kit` struct (`KC/tokens/kit.rs:519`): `c: Palette` (semantic colours: `bg_base`, `layer_01..04`, `text_base/muted/faint`, `icon_*`, state colours; `kit.rs:25`), `elevation`, `glyph`, `ty` (type roles), `radius`, `motion`, plus `metrics`. Build one with `Kit::neutral(dark)` (`tokens/neutral.rs:17`), `Kit::from_palette(PaletteSeed { bg, fg, accent })` which derives accessible tokens in OKLab (`tokens/palette.rs:11,97`), or struct-update over `Kit::neutral`. `KitTheme::new(|env: &KitEnv| -> Kit)` rebuilds on dark/accent/contrast/text-scale changes (`tokens/theme.rs:133-147`). Typed extension tokens via `KitExt` / `kit.with_ext(..)` (`tokens/ext.rs:167-188`).
18. **The `themes/` dir** holds exactly one theme crate, `themes/opencode` (`rune-theme-opencode`). Format: `assets/theme.json` = `{ name, blend: {mode, over}, light: {1197 "#rrggbbaa" tokens}, dark: {…}, shadows: {light, dark: CSS box-shadow strings}, numbers: {66} }`, generated from OpenCode's Storybook by `tools/theme.mjs`. `build.rs` extracts ~75 named colour keys and 10 shadow keys into Rust constants; `src/lib.rs` maps them onto `Kit` and bundles InterVariable + IBM Plex Mono and icon catalogs. So a theme is **a Rust crate that maps a token JSON onto `Kit`**, not a runtime-loadable theme file format. User-switchable themes are ours to build (parse JSON → `PaletteSeed` or `Palette` → `Kit`).
19. **Overlays** are drawn in-window: builders push into a `layer: Vec<El>` and the view returns `rune_kit::root(body, layer)`. Open/closed state is always app-owned.
20. **Rest behaviour:** idle windows draw zero frames; `poll` must return `true` only when visible state changed.

## 2. rune-kit widget inventory

Crate split: `rune-kit` is a facade (`pub use rune_kit_core::*`, `crates/rune-kit/src/lib.rs:11-12`) with default features `syntax` + `studio`. `studio` = `ansi-log`, `chart`, `code-editor`, `extra-widgets`, `media-viewer`, `menu`, `node-graph`, `number-pad`, `shell-layout`, `sortable`, `swipe-row`, `table`, `timeline`, `wheel-picker`, `zoom-pan`. Conventions: non-overlay builders end `.build(&k)`, overlays `.build(&k, &mut layer)`.

No `todo!(` / `unimplemented!(` in non-test source of either crate (grep). "Tests only" = no gallery story or example found, only `crates/rune-kit/tests/`. The gallery (`examples/kit-gallery/src/stories.rs`) has 194 stories.

### Controls

| Widget | Type | Path:line | Status | Notes |
|---|---|---|---|---|
| Button | `Button`, `ButtonVariant` | `KC/controls/actions.rs:248` | present | 10 variants × 5 sizes (doc-claim), leading/trailing/shortcut |
| Icon button | `IconButton` | `KC/controls/actions/icon_button.rs:55` | present | |
| Link | `Link` | `KC/controls/link.rs:65` | present | |
| Text input | `TextInput` | `KC/controls/text_input/input.rs:18` | present | wraps `rune::TextEdit`; `on_key_preview` |
| Password | `TextInput::secure` | `KC/controls/text_input/input.rs:129` | partial | flag only; no reveal toggle found |
| Search field | — | — | absent | grep `SearchField\|search_field` = 0; compose from `TextInput` + `KC/search.rs` |
| Textarea | `TextArea` | `KC/controls/text_input/area.rs:40` | present | `.auto_grow`, `.plain()` composer mode, rich `Mark`s + pills. **Return submits by default** |
| Number field | `NumberField` | `KC/controls/number_field/mod.rs:70` | present | drag-scrub, codecs |
| Form field wrapper | `Field` | `KC/controls/field.rs:73` | present | label, help, error |
| Checkbox | `Checkbox` | `KC/controls/checkbox.rs:18` | present | |
| Switch | `Switch` | `KC/controls/switch.rs:8` | present | |
| Radio | `RadioGroup`, `RadioItem` | `KC/controls/radio.rs:259` | present | |
| Slider | `Slider` | `KC/controls/slider.rs:220` | present | |
| Range slider | `RangeSlider` | `KC/controls/range_slider.rs:51` | present (`extra-widgets`) | tests only |
| Segmented control | `SegmentedControl` | `KC/controls/segmented.rs:99` | present | `.as_tabs()` |
| Tabs | `TabStrip`; headless `Tabs` | `KC/shell/tab_strip.rs:596`, `H/tabs.rs` | present | drag reorder, tear-out, close, groups. No styled tabs+panels widget |
| Date picker | `DatePicker`, `DateField` | `KC/controls/date_picker/mod.rs:62` | present | tests only |
| Time / datetime | `TimeField`, `DateTimeField` | `KC/controls/time_field/mod.rs:467` | present | no external usage found |
| Color picker | `ColorPicker` | `KC/controls/color_picker/mod.rs:73` | present (`extra-widgets`) | tests only |
| Kbd display | `Keybind` | `KC/containers/keybind.rs:20` | present | |
| Keybinding recorder | `ShortcutRecorder<S>` | `KC/controls/shortcut_recorder.rs:20` | present (`extra-widgets`) | example exists |
| Copy button | `CopyButton` | `KC/controls/copy_button.rs:220` | present (`extra-widgets`) | |
| Find bar | `FindBar` | `KC/controls/find_bar.rs:306` | present (`extra-widgets`) | UI only; app computes matches |

### Display and feedback

| Widget | Type | Path:line | Status | Notes |
|---|---|---|---|---|
| Badge | `Badge` | `KC/containers/badge.rs:45` | present | |
| Tag / chip | — | — | partial | no standalone; use `Badge` or `Mark::Pill` |
| Avatar | — | — | absent | grep `Avatar`: only a `TabItem::avatar(El)` slot |
| Card | `Card` | `KC/containers/card.rs:8` | present | |
| Banner / alert | `Callout` | `KC/containers/callout.rs:59` | present | 5 tones |
| Divider | `Divider` | `KC/containers/badge.rs:332` | present | |
| Accordion | `Accordion` | `KC/containers/accordion.rs:156` | present (`extra-widgets`) | |
| Collapsible | `Collapsible` | `KC/containers/collapsible.rs:262` | present | |
| Description list | `DescriptionList` | `KC/containers/description_list.rs:143` | present (`extra-widgets`) | no usage found |
| Progress bar | `Progress` | `KC/feedback.rs:202` | present | determinate + indeterminate |
| Progress circle | `ProgressCircle` | `KC/feedback.rs:339` | present | tests only |
| Spinner / loader | `Spinner`, `Loader` | `KC/feedback.rs:22`, `:97` | present | |
| Skeleton | `Skeleton` | `KC/feedback.rs:534` | present | |
| Rolling text | `RollingText` | `KC/containers/rolling_text.rs:60` | present | |
| Empty state | — | — | absent | grep `EmptyState` = 0 |
| Breadcrumb | — | — | absent | grep = 0 |
| Pagination | — | — | absent | grep = 0 |
| Status bar | — | — | absent | grep `StatusBar\|status_bar` = 0 |
| Charts | `LineChart`, `BarChart` | `KC/chart/line.rs:38`, `bar.rs:25` | partial (`chart`) | two types only |

### Lists, trees, tables, scrolling

| Widget | Type | Path:line | Status | Notes |
|---|---|---|---|---|
| List | `List`, `ListItem` | `KC/containers/list.rs:33` | partial | not virtualized; label/group/selected only, no custom row content |
| Settings row | `ListRow` | `KC/containers/list_row.rs:130` | present | |
| Virtual list | core `El::virtual_rows` | `crates/rune-el/src/el/virtual_rows/builders.rs:103` | present as primitive, **no kit widget** | wrappers: `Sidebar::virtual_rows`, `LogView`, `Tree`, `Table`, `SortableList` |
| Tree | `Tree<S,T>`, `TreeModel` | `KC/tree/view.rs:577` | present | virtualized, custom `render_row`, inline edit, drop/reparent math in `H/tree` |
| File tree | `FileTree`, `file_icon` | `KC/tree/file_tree.rs:82` | present | model builder from paths, not a filesystem watcher |
| Table / data grid | `Table<S>`, `TableState` | `KC/containers/table/view.rs:794` | present (`table`) | virtual rows+cols, sort, resize, frozen columns |
| Editable grid | `EditableGrid<S>` | `KC/containers/editable_grid/view.rs:31` | present (`table`) | no external usage found |
| Scroll area | `El::scroll` + `ScrollBarStyle` | `KC/scroll_bar/style.rs:96`, `KC/scroll_bar.rs:257` | present | scrolling is an `El` property, not a widget |
| Sortable / reorder | `SortableList<S>` | `KC/sortable/list.rs:129` | present (`sortable`) | ghost, auto-scroll, keyboard, cross-group |
| Swipe row | `SwipeRow` | `KC/swipe_row.rs:203` | present (`swipe-row`) | touch-oriented |

### Overlays

| Widget | Type | Path:line | Status | Notes |
|---|---|---|---|---|
| Select | `Select` | `KC/overlays/select.rs:109` | present | grouped |
| Combobox / autocomplete | `Combobox<S>` | `KC/overlays/combobox.rs:505` | present | fuzzy filter, multi-select chips |
| Mention / slash popup | `PopupList<S>` | `KC/overlays/popup_list.rs:361` | present | takes no focus; gallery story `popup_list_composer` |
| Menu | `Menu`, `MenuItem` | `KC/overlays/menu/mod.rs:82` | present (`menu`) | submenus with aim tracking, check/radio, shortcuts |
| Context menu (drawn) | `context_menu(..)` | `KC/overlays/menu/mod.rs:57` | present (`menu`) | `Menu::from_popup_menu` adapts the native request for Linux |
| Menubar | `Menubar`, `native_menu_bar()` | `KC/overlays/menu/menubar.rs:277`, `menubar/native.rs:607` | present (`menu`) | draws in-window where no OS bar; no gallery story |
| Popover | `Popover` | `KC/overlays/popover_widget.rs:50` | present | 12 placements, arrow |
| Tooltip | `Tooltip` | `KC/overlays/overlay.rs:357` | present | app supplies `open`; delay machine `H/tooltip.rs` |
| Hover card | `HoverCard` | `KC/overlays/hover_card.rs:21` | present | |
| Dialog / modal | `Dialog` | `KC/overlays/dialog.rs:181` | present | modal or not, movable, resizable, footer |
| Alert dialog | `Dialog::alert`; `H/dialog.rs:147` | | present | no ready-made confirm-with-buttons helper |
| Sheet | `Sheet` | `KC/overlays/sheet.rs:132` | present (`extra-widgets`) | mobile-leaning |
| Drawer | `Drawer` | `KC/overlays/drawer.rs:316` | present (`extra-widgets`) | no usage found |
| Toast | `Toast`, `ToastRegion`, `ToastStack` | `KC/overlays/toast/mod.rs:40,480`; `H/toast.rs:59` | present | stack, action, countdown, live region |
| **Command palette** | — | — | **absent** | grep `CommandPalette\|command_palette\|command palette` across kit, headless, examples, API index: one unrelated comment. Compose from `Dialog` + `TextInput` + `PopupList` + `KC/search.rs` |

Overlay mechanics (all in-window, none is a separate OS window):
- Layering: `rune_kit::root(body, layer)` appends overlays as later siblings of a full-window root (`H/lib.rs:681`). They cannot extend past the window edge; they flip/clamp instead.
- Positioning: core `El::anchored`, `anchored_fit`, `anchored_rect_fit` flip sides and stay 8 pt inside the window (`crates/rune-el/src/el/anchor.rs:107,136,176`); 12 `Placement`s (`H/overlay.rs:62-110`).
- Focus trap: `El::modal_handler` / `modal_trap` make the background inert and trap focus; `focus_return(trigger)` restores it (`H/dialog.rs:261-320`, `crates/rune-el/src/el/focus/modal.rs:81,233`).
- Dismissal: transparent scrim for outside presses + `escape_dismiss*` (`H/overlay.rs:113-135`, `H/dismiss.rs:11-37`).

### App shell

| Widget | Type | Path:line | Status | Notes |
|---|---|---|---|---|
| App shell | `SplitView` | `KC/shell/split.rs:166` | present (`shell-layout`) | sidebar / main / inspector, traffic-light inset, sidebar peek |
| Resizable panes | `SplitPane` | `KC/shell/split_pane.rs:180` | present (`shell-layout`) | nestable, min sizes, keyboard grip |
| Docking | `Dock`, `DockLayout` | `KC/shell/dock.rs:69` | present (`shell-layout`) | no kit example found |
| Sidebar | `Sidebar`, `SidebarSection`, `SidebarRow` | `KC/shell/sidebar.rs:61,384` | present (`shell-layout`) | inline rename, drag reorder, virtual rows |
| Titlebar | `WindowTitlebar` | `KC/shell/titlebar.rs:19` | present | clears traffic lights / caption buttons |
| Toolbar | `Toolbar` | `KC/shell/toolbar.rs:47` | present (`shell-layout`) | |

### Content and code

| Widget | Type | Path:line | Status | Notes |
|---|---|---|---|---|
| Markdown | `Markdown` | `KC/markdown.rs:223` | present (`markdown`, **off by default**) | 26 gallery stories |
| Streaming text | `Markdown::for_stream`, `reveal_*` | `KC/markdown/stream.rs` | present | markdown only |
| Code block (read-only) | `CodeView` | `KC/code_editor/source.rs:81` | present (`code-editor`) | |
| Code editor | `CodeEditor` | `KC/code_editor/mod.rs:103` | present (`code-editor`) | **not in the gallery; tests only** |
| Diff view | `diff::DiffView<S>` | `KC/diff/view.rs:273` | present (ungated) | example + 3 gallery stories |
| ANSI log | `AnsiLog`, `LogView<S>` | `KC/ansi_log/mod.rs:351`, `virtual_view.rs:99` | present (`ansi-log`) | not a terminal; no example or story |
| File-type icons | `file_icon`; `themes/opencode/src/file_icons.rs` | | present | |
| **Chat message list** | — | — | **absent** | grep `ToolCall\|MessageList\|ChatMessage` = 0 |
| **Composer** | `TextArea::plain()` + `PopupList` | | partial | building blocks; no `Composer` widget |
| **Tool-call cards** | — | — | absent | compose from `Collapsible` + `Card` |
| Timeline | `Timeline<S>` | `KC/timeline/view.rs:56` | present (`timeline`) | **video-editor clip timeline, not a chat timeline** |

Other studio widgets: `ImageZoom`, `ZoomPan`/`Canvas`, `MediaViewer`, `NodeGraph`, `NumberPad`, `WheelPicker`.

Thin-evidence warning: CodeEditor, CodeView, AnsiLog/LogView, charts, DatePicker, TimeField, ColorPicker, Drawer, Menubar, EditableGrid, NodeGraph have no gallery story or example; several have integration tests only. `demo/opencode/*.png` shows a coding-agent app, but **its source is not in this repo**, so the chat surface in the screenshots is not reusable code.

## 3. Capability matrix

### Content

| Need | Status | Where | Limits |
|---|---|---|---|
| Virtualized list, variable row heights | present | `El::virtual_rows(count, est_h, key, build)` `crates/rune-el/src/el/virtual_rows/builders.rs:103`; `virtual_row_heights` `:418` | Measured heights kept by key, estimate for unvisited rows. List element must also call `.growth(GrowthSpec)` or layout panics (`:21-23`). Handlers must capture item id, not index. Unmounted rows are invisible to a11y, Tab order and `Runtime::elements` (`:68-73`). |
| Scroll anchoring | present | `ScrollAnchor { key, local_offset }` `crates/rune-el/src/el/virtual_list/anchor.rs:28`; `Tx::scroll_to_anchor` `el/tx/scroll.rs:496` | Doc-claim: survives prepends, splices, late height growth above the anchor. |
| Stick-to-bottom | present | `ScrollSpec::stick_bottom()` `crates/rune-el/src/el/scroll.rs:485-497`; `on_scroll_tail_gap`, `on_far_from_bottom`, `on_near_top` `:380-446` | Documented for chat/log transcripts. Streaming fast path `virtual_rows_append_only` `builders.rs:255`. |
| Scroll to row | present | `Tx::scroll_into_view*`, `scroll_to_bottom[_instant]` `el/tx/scroll.rs:262-491` | Works for unmounted rows by key. |
| Sticky headers | present | `virtual_sticky_headers` `builders.rs:556`; `El::sticky_top` `el/sticky.rs:143` | |
| Rich text | present | `rich(content, spans)` `crates/rune-el/src/el.rs:489`; `SpanStyle`, `SpanBox` in `crates/rune-text-types/src/span/` | Inline links `El::link` + `on_link*` (`el/text/selection/links.rs:9-132`). |
| Selectable text across elements | present | `El::selectable` `el/text/selection.rs:22`; `El::selection_group` `:69` | Across virtualized rows needs `virtual_document_copy` (`:232`); otherwise a 10,000-row / 4 MiB cap (`:178-179`). Right-click Copy documented for macOS only. |
| Markdown | present, feature-gated | parser `crates/rune-markdown` (first-party, zero deps, pulldown-cmark-compatible events); renderer `KC/markdown.rs` | Enabled: CommonMark + strikethrough + tables + task lists (`KC/markdown/parser.rs:261`). Details below. |
| Syntax highlighting | present | `crates/rune-highlights`; kit wrapper `KC/syntax.rs` | Engine = Pierre `@pierre/highlights` 0.7.0 lexers pre-translated to Rust; not tree-sitter, not TextMate. 190 language names, 447 aliases; asciidoc/imba/marko/rst disabled. Incremental `HighlightSession`. Sync widget path capped at first 128 KiB / 32,768 ranges (`KC/syntax.rs:5-9`). No VS Code theme import. |
| ANSI / SGR | present | `KC/ansi_log/mod.rs:1-24` | 16 / 256 / truecolor, bold, dim, italic, underline (incl. colour), strike, inverse; `\r` overwrite, `CSI K`; OSC 8 links parsed (`ansi_log/parser.rs:429`). No cursor addressing, scroll regions or alt screen. |
| **Terminal emulation** | **absent** | — | No VT state machine, screen model, scrollback or PTY in any crate; nothing in `Cargo.lock`; grep `forkpty\|openpty\|posix_openpt\|CreatePseudoConsole` = nothing. What exists is a paint element only: `rune::grid(cols, cell_w, cell_h, rows)` `crates/rune-el/src/el/grid.rs:540` with `grid_caret`, wide cells, bg runs, links, IME positioning (feature `terminal-grid`, default-on). No example uses it. |
| Multi-line code editor | present; large files partial | `KC/code_editor/mod.rs`, `crates/rune-edit` | Details below. |
| Diff view | present | `KC/diff/`, `H/diff/` | Input: unified patch text (`parse`) or two strings (`FileDiff::from_texts`); first-party Myers (`H/diff/myers.rs`). Unified + split, word diff, syntax colours, fold expand, annotations, line selection, `on_comment`, virtualized. No three-way/merge view. `crates/rune-patch` is binary deltas for the updater, unrelated. |
| **QR code** | **absent** | — | Repo-wide grep finds nothing. Use `qrcode`/`fast_qr`, paint via `ImageCache::rgba` + `El::pixels` or rects. |
| Image decode | present | `crates/rune-image/src/cache/load.rs:77-430` | PNG/APNG, JPEG, WebP, GIF (animated), BMP, ICO, SVG all first-party and default. AVIF/JXL/HEIF opt-in and lean on system libs. **No URL loading on native** ("Rune has no HTTP client", `crates/rune-image/src/from_url.rs:122-124`). No single `image(url)` element: cache → `Image` → `El::pixels*`. |
| Audio (wav) | present | `AudioClip::from_wav_bytes` `crates/rune-media-av/src/audio/clip/mod.rs:165`; `AudioClipPlayer` `clip/player.rs:71,170` | WAV/PCM by default; mp3/ogg/etc. need `audio-decode`. CoreAudio / WASAPI / Linux `dlopen` of PulseAudio then ALSA (fails with `OpenFailed` if neither). No one-line system-sound helper. |
| Fonts | present | `crates/rune-text/src/system/config.rs:100-165` | Bundled Inter (3 weights) + IBM Plex Mono. Custom TTF/OTF/TTC/variable from bytes; WOFF2 behind a feature. System discovery + per-script fallback on by default. Colour emoji tables parsed (COLR, sbix, CBDT in `crates/rune-font/src/`); no emoji font bundled, so emoji come from the OS (per-platform rendering unverified). |
| Animation | present | `crates/rune-motion`; `El::motion` | Analytic springs, presence/exit, per-edge layout animation, matched geometry. |
| Reduced motion | present | `crates/rune-host/src/platform/preferences.rs:94-126`; `Cx::is_reduced_motion` `crates/rune-el/src/runtime/cx.rs:685` | macOS, Windows, Linux (portal, needs `dbus`). |
| Blur / backdrop | present | `El::backdrop_blur` `crates/rune-el/src/el/backdrop.rs:225-262`; `El::system_material` `:188` | In-window blur identical on all platforms; skipped under OS "reduce transparency". Behind-window materials: macOS, Windows 11 (opt-in feature), Wayland; no X11 path found. |
| Spellcheck | present | `crates/rune-spell`; `El::spellcheck(true)` `crates/rune-el/src/el/text/selection/field.rs:12` | NSSpellChecker / ISpellChecker / system Hunspell dictionaries on Linux (none bundled). |
| i18n | present (separate crate) | `crates/rune-i18n/src/lib.rs:1-27` | Flat JSON catalogs compiled at build time, compile-checked keys, ICU MessageFormat, CLDR plurals/numbers/dates. RTL via `El::dir`. |
| HTTP client | partial | `crates/rune-http` | Blocking HTTP/1.1, **no bundled TLS**, no HTTP/2, no WebSocket, no SSE helper, no redirects, no compression. Only consumer is `rune-update`. Rune's own example says to drop in `ureq`/`reqwest` (`examples/fetch/src/lib.rs:90-91`). |
| File watching | present (separate crate) | `crates/rune-fs-watch/src/lib.rs:130-251` | inotify / ReadDirectoryChangesW / FSEvents / poll fallback; notify-like API. No debounce or gitignore filtering found. |

**Markdown syntax actually rendered** (`KC/markdown/`):

| Syntax | Status | Evidence |
|---|---|---|
| Headings, emphasis, inline code, lists, blockquotes, rules, links | present | `KC/markdown.rs:1-3` |
| GFM tables | present | `KC/markdown/table.rs` |
| Task lists (interactive) | present | `Markdown::on_task` `KC/markdown/builder.rs:169` |
| Strikethrough | present | `KC/markdown/parser/tags.rs:158` |
| Code fences, highlighted | present | `builder.rs:380`; unclosed fence renders as a growing block |
| ` ```diff ` fences | present | `KC/markdown.rs:3` |
| Bare-URL autolinks | present (URLs, not emails) | `KC/markdown/dialect.rs:47-49` |
| Images | partial | app supplies pixels via `Markdown::images(Fn(&str) -> Option<Image>)`; no fetching (`KC/markdown/image.rs:13-33`) |
| Raw HTML | absent | dropped, or shown as literal text with `html_as_text(true)`; never interpreted (`dialect.rs:68-70`) |
| Footnotes | absent in renderer | parser supports it, kit does not enable it |
| Math | opt-in `math` | rendered through a wasm module in `wasmi` |
| Mermaid | opt-in `mermaid` | 17 diagram types (`crates/rune-mermaid`) |

Streaming: `parse_cached` re-parses only from the start of the last top-level block; block keys are stable so earlier blocks never remount (`KC/markdown.rs:23-48`). Nesting bounded at 511 elements.

**Code editor capabilities** (`KC/code_editor/`, `crates/rune-edit`):

| Capability | Status | Evidence |
|---|---|---|
| Line-number gutter, gutter markers | present | `KC/code_editor/surface.rs:343-364,629-661` |
| Undo / redo | present, bounded to 128 steps and 1 MiB | `crates/rune-edit/src/history.rs:19-20` |
| Multi-caret | present | `crates/rune-edit/src/multi_caret.rs:157,257,470` |
| IME | present | `crates/rune-edit/src/lib.rs:6-8` |
| Soft wrap | present, off by default | `surface.rs:371,382` |
| Syntax highlight | present, incremental | `surface.rs:282-331` |
| Indent, auto-indent, bracket match | present; auto-close opt-in | `KC/code_editor/mod.rs:221-273` |
| Folding | present, app supplies ranges | `surface.rs:596-619` |
| Decorations (squiggles, line fills), hover/layout queries | present as primitives | `surface.rs:494-577,672,683` |
| Read-only | present | `mod.rs:340` |
| Find | partial: `FindBar` UI only | `KC/controls/find_bar.rs:1-9` |
| Replace UI, minimap, LSP client, completion popup | absent | grep |
| Large files | partial | Backing is one contiguous `String` (`crates/rune-edit/src/document.rs:13-20`); rope is Target; "single-paragraph or unwrapped fields still scale with the full buffer" (`PLAN.md:218-221`), and `CodeEditor` defaults to unwrapped. Expect trouble at multi-MB. |

### OS / platform shell

| Need | Status | Where | Per-platform limits |
|---|---|---|---|
| Native app menus | present macOS + Windows; partial Linux | `MenuItem<S>` `crates/rune-host/src/app/menu/items.rs:156`; `App::menu_item` `app/menu.rs:17`; `AppHandle::set_menu` `:56` | macOS: full NSMenu, Dock menu, About, standard Edit/Window items. Windows: only on OS-decorated windows; **not attached with a custom titlebar** (`crates/rune-shell/src/native_menu/mod.rs:5-9`). Linux: dbusmenu export for KDE-style global menu hosts; nothing on GNOME. With our custom titlebar, only macOS gets a native bar; elsewhere use kit `native_menu_bar()`. `keys_first()` lets a focused editor see a chord before the menu. |
| Tray / status item | present | `Tray::new` `crates/rune-shell/src/tray.rs:238`; `TrayIcon` `tray/icon.rs:100-108` | macOS NSStatusItem (main thread; template images). Windows Shell_NotifyIcon. Linux StatusNotifierItem via `dbus`; GNOME needs an extension; `Tray::host_shown()` reports. PNG/RGBA icons only. |
| Dock / taskbar badge | partial | `WindowHandle::set_taskbar` `crates/rune-host/src/window/handle.rs:571`; `flash` `:606`; `crates/rune-shell/src/taskbar.rs:12-29` | macOS: badge yes, **no Dock progress**. Windows: badge + progress. Linux: Unity LauncherEntry docks only, needs matching `.desktop` id, silent no-op otherwise. |
| Context menus, native | present macOS + Windows | `Tx::popup_menu` `crates/rune-el/src/popup_menu/mod.rs:98`; `El::on_secondary_press` `el/handlers/press_drag.rs:181` | Linux: `popup_menu_supported()` is false (`crates/rune-shell/src/popup_menu/mod.rs:72`); callback gets `None` unless the app wires `App::on_popup_menu` + `Tx::resolve_popup_menu` and draws it with `rune_kit::Menu::from_popup_menu`. |
| Context menus, drawn | present | `KC/overlays/menu/` | Clamped to the window. |
| OS notifications | present; separate crate | `crates/rune-notify/src/lib.rs:133-670`; `Notification` `src/model.rs:66-207` | Actions, inline reply, sound, group, image, remove, permission. macOS: **signed `.app` bundle required**; click handler must be installed on the main thread before `App::run`. Windows: toasts under an AUMID; click after quit only via an activation URL scheme → `on_open_url` → `click_from_url`. Linux: fd.o or portal; `reply` dropped; first call can block ~2.5 s. |
| Do-Not-Disturb detection | partial | `interruptions_allowed() -> Option<bool>` `crates/rune-notify/src/interruptions.rs:217` | Windows and Linux yes; macOS returns `None` unless Focus-status authorization is granted. |
| Auto-update | present in code, unproven downstream | `crates/rune-update` (~82k lines incl. tests) | Details below. |
| Deep links | present | `App::on_open_url` `crates/rune-host/src/app/hooks.rs:395`; `rune::url_schemes` `crates/rune-shell/src/open_url/instance.rs:150` | macOS: Apple Events, buffered for cold start; needs `CFBundleURLTypes` (`rune bundle --scheme`). Windows/Linux: argv, forwarded via single-instance. Runtime claim on bundled macOS 12+, Windows HKCU, Linux `.desktop` + `xdg-mime` (`open_url/scheme/linux.rs:1-3`). |
| Single instance | present | `rune::single_instance(id)` `instance.rs:73` | Windows named pipe; Linux Unix socket + D-Bus; macOS Launch Services when bundled, `/tmp` socket otherwise. Forwards URLs; raw non-URL argv forwarding not found. |
| Window state persistence | partial | `App::on_placement` `crates/rune-host/src/window/placement.rs:152`; `App::window_placement` `:246`; `rune::prefs::Prefs` `crates/rune-core/src/prefs.rs:1-15` | Mechanism only; the app stores and restores. Wayland: size only. |
| Custom titlebar, traffic lights, drag regions | present | `Titlebar` `crates/rune-el/src/window/titlebar.rs:32`; `El::window_drag` `el/layout/pointer.rs:44`; `Cx::chrome_insets` `runtime/cx/window.rs:338` | macOS: traffic-light position settable. Windows: Rune draws caption buttons; snap layouts kept. Wayland/GNOME: Rune draws the frame; X11/KDE keep the native frame unless `own_frame`. |
| Multiple windows | present | `SharedWindowSpec::new` `crates/rune-host/src/window/spec/shared.rs:167`; `rune::open_window` | Shared or independent state; `.transient_for` / `.modal` (`window/spec.rs:743,750`). |
| File dialogs | present, feature `native-file-dialog` | `crates/rune-shell/src/file_dialog.rs:1-9` | Async. Linux: XDG portal only, no GTK fallback. |
| Message boxes | present | `crates/rune-shell/src/message_dialog.rs:8-24` | Linux shells out to `zenity`/`kdialog`; module says native UI was not clicked interactively. Prefer kit `Dialog`. |
| Clipboard | present | `Tx::copy` `crates/rune-el/src/clipboard/tx.rs:166`; `copy_image` `:303`; `read_clipboard` `:477`; `El::on_paste_content` `el/handlers/text.rs:296-312` | Text, HTML, RTF, image, files; read and write; off-thread. |
| OS file drop | present | `El::on_drop_files` `crates/rune-el/src/el/drop.rs:476` | Real paths; macOS, Windows, X11 XDND, Wayland. |
| Drag out | present | `El::drag_out` `el/handlers/press_drag.rs:252` | |
| Intra-app DnD | present (`app-drag`, default) | `crates/rune-el/src/app_drag/builders.rs:92-267` | Typed payloads, preview, drop targets, cross-window. |
| Keyboard shortcuts | present | `Keymap` `crates/rune-el/src/input/keymap.rs:212-513`; `App::keymap` `crates/rune-host/src/app/keymap.rs:15` | Focus-scoped contexts, chord sequences, conflict detection, user rebinding, keycap labels. `mod` = ⌘ / Ctrl. |
| Global shortcuts | present | `App::global_shortcut` `crates/rune-host/src/app/shortcuts.rs:18` | Carbon / RegisterHotKey / X11 grabs / Wayland portal (may prompt; absent portal = `Unsupported`). |
| Accessibility | present, first-party | `crates/rune-a11y/src/{macos,windows,linux}`; El API `crates/rune-el/src/el/a11y/` | **Not AccessKit.** NSAccessibility, UIA, AT-SPI2. `Tx::announce` live regions. No evidence of real screen-reader QA in CI. |
| Focus management | present | `Tx::focus` `el/tx/focus.rs:54`; roving groups `el/focus/group.rs:60-91`; `modal_trap` | Tab order = tree order; no `tab_index` setter found. |
| IME | present | macOS NSTextInputClient; Windows IMM; X11 first-party XIM; Wayland text-input-v3 (`crates/rune-window/src/unix/`) | TSF not verified; no direct ibus/fcitx path. |
| Hi-DPI | present | `crates/rune-window/src/win32/dpi.rs:14,54`; Wayland fractional scale | UI zoom `Cx::zoom`. |
| System theme | present | `Cx::system_dark` `crates/rune-el/src/runtime/cx.rs:638`; `Cx::accent` | No dedicated "theme changed" callback found; views re-read `Cx`. |
| Open URL | present, restricted | `crates/rune-shell/src/open_url.rs:3-7` | **Only `http`, `https`, `mailto`.** `vscode://`, `cursor://`, `zed://` are refused; spawn a process or use `open_paths_with`. |
| Open path / reveal | present | `crates/rune-shell/src/open_path.rs:1-20` | NSWorkspace / ShellExecute / portal → FileManager1 → `xdg-open`. |
| Packaging | present with gaps | `crates/rune-cli/src/bundle/cli.rs:8-75` | Details below. |
| Also present | | login item, credentials (Keychain / Credential Manager / Secret Service), power events, panic recovery (`App::recover_panics`), printing, `El::native_view` | No native crash dumps. No bundled webview. |

**Auto-update detail** (`crates/rune-update`):
- Feeds: `StaticJsonFeed` (Rune `schema: 1` or Tauri flat JSON), `GitHubReleasesFeed`, `ElectronYamlFeed` (`latest.yml` / `latest-mac.yml` / `latest-linux.yml`; non-default feature `electron-yaml`; `src/feed/electron_yaml.rs:1-7`). Electron feed compatibility is format-level only; whether NSIS/Squirrel payloads can be applied was not verified.
- Trust: Ed25519 over a domain-separated tuple, key rotation, monotonic sequence anti-rollback; `SignatureMode::Required` is the default (`src/trust.rs:1-24`). We hold the key and sign with the `rune-update-sign` bin. Optional macOS Team-ID policy and Windows Authenticode (`authenticode` feature, non-default).
- Install: macOS `.app` swap via an out-of-process supervisor; Windows per-user single-exe or thin-launcher; Linux unpacked / writable AppImage / deb / rpm. Deltas supported. Channels, rollout percent, progress, quit consent.
- Transport: `rune-http` + OS TLS; **on Linux it `dlopen`s the host `libssl`**.
- No built-in update UI.
- Maturity: heavy in-crate tests, but the only example uses a loopback feed and a demo platform that never overwrites the binary (`examples/electron-port/src/update_demo.rs:1-7,91`); `ELECTRON.md:77` tracks downstream validation in #6142. `rune bundle` does not emit update manifests.

**Packaging detail** (`rune bundle`):
- macOS: `.app`, `.app.zip`, `.dmg`; hardened-runtime `codesign`, entitlements, `notarytool` + `stapler`. **No universal binary support found** (no `lipo`).
- Windows: portable dir, zip, `win-setup` (Rune's own self-extracting per-user installer), MSIX; `signtool` / `osslsigncode` / `jsign`. No NSIS or MSI.
- Linux: FHS dir, `.tar.gz`, pure-Rust `.deb`, AppImage (needs external `appimagetool`). No rpm output, Flatpak or Snap.
- Credentials via env only. `--target` exists but signing tools are host-bound.

Not verified in this section: modal/transient window behaviour per platform; macOS double-click zoom on drag regions; IME candidate-rect positioning; icon conversion in `rune bundle`; Windows CI coverage of `rune-update`; high-contrast accessors on macOS/Windows; the Linux native-menu, scheme-claim and `native_view` implementations beyond module docs and cfg gates.

## 4. Testing

Three layers, all using the real layout engine and renderer on a deterministic virtual clock, with no display server.

**In-process (`cargo test`)** — construct a `Runtime` directly, or `App::headless_runtime(size, env)` to get the app's init/setup/poll/keymap and its `AppHandle` queue drained at each `frame` (`crates/rune-host/src/app/headless.rs:25`; `on_ready` skipped unless `headless_runtime_with_on_ready`, `:62`).

Minimal example, verbatim from `examples/hello/src/main.rs:41-59`:

```rust
let env = Env { system_dark: true, scale: 2.0 };
let mut rt = Runtime::new(State::default(), view, (320.0, 200.0), env);
rt.frame(0.0);
let knob_x = |rt: &Runtime<State>| rt.presented("knob").unwrap().0[0];
let off = knob_x(&rt);
let (x, y) = rt.find("switch").unwrap();
rt.pointer_down(x, y);
rt.pointer_up(x, y);
for _ in 0..6 { rt.frame(1.0 / 60.0); }
assert!(rt.state.on);
```

- Query: `rt.find(key)`, `rt.elements()`, `rt.presented(key)` (rect + opacity), `find_by_role`, `element_at`, `element_details`, `overflow_warnings` (`crates/rune-runtime/src/runtime/api/elements.rs:11-457`).
- A11y: `rt.accessibility_json()`, `accessibility_tree()`, `a11y_audit()`, `accessibility_action(key, action, data)`, `take_announcements()` (`crates/rune-runtime/src/runtime/api/a11y.rs:18-141`).
- Input: `pointer_down/up/move`, `click(key)`, `click_by_role`, `key(KeyEvent)`, `ime(..)`, `wheel`, `secondary_down/up`, `touch`, `drop_files`, `popup_menu` answers, `use_clipboard`; state injection with `rt.update(..)`; `rt.settle_all()`. Frequency in `crates/rune-kit/tests/` (104 integration files): `rt.frame` 1985, `rt.elements` 468, `rt.key` 294, `rt.accessibility_json` 158.
- Environment toggles: `set_system_reduced_motion`, `set_viewport`, `set_system_scroll_bars`.

**CLI flags on any app binary** (always in debug builds; `tooling` feature in release) — `crates/rune/README.md` "Agent tooling":

```sh
$APP --snap out.png [--scene NAME] [--at 0.4] [--settle] [--size 620x520] [--scale 2]
$APP --tree tree.json [--settle]      # elements, layout/drawn rects, styles, a11y tree
$APP --script steps.json --frames 24 --every 3 --strip strip.png
$APP --script steps.json --video demo.mp4
$APP --trace run.jsonl
$APP --window KEY --list-windows
```

- Scenes are named state mutations on `AppSpec` (`scenes: &[("on", |s| s.on = true)]`, `examples/hello/src/main.rs:31`).
- Script format: JSON array of timestamped steps (`tap`, `click`, `drag`, `wheel`, `scroll`, `type`, `key`, `focus_key`, `menu-pick`). `type` goes to the focused element, so tap or `focus_key` first. Use `"cmd": true` for the portable primary modifier. Examples in `examples/settings/scripts/*.json`.
- `--inspect-socket` gives a live inspector and synthetic-input socket in tooling builds (`PLAN.md:171-173`).
- `App::playground` + `rune-register` gives a story gallery snapshot-able by story id.

**Snapshot conventions:**
- Goldens in the repo are **text/JSON, not images**: a11y trees in `crates/rune-kit/tests/a11y/golden/*.json`, markdown layouts in `crates/rune-kit/tests/golden/*.json`, gallery look in `examples/kit-gallery/golden/default-look*.txt`. Accept changes with `RUNE_BLESS=1` (`crates/rune-kit/tests/a11y/support.rs:168-186`).
- PNG comparison exists only as an external script against Storybook (`scripts/kit-diff.py`). I found no public in-process "render this `Runtime` to PNG" helper outside the CLI path (functions there are `#[doc(hidden)]`); for pixel goldens, run the binary with `--snap` and diff ourselves.
- CI runs tests on a 2-hourly schedule, not per PR: Linux on Mesa lavapipe, Windows on WARP, macOS on hosted runners. No Xvfb/compositor in any workflow, so X11/Wayland windowing, IME, DnD, tray and portals are covered by unit tests only.

## 5. Platform status

| | macOS | Windows | Linux X11 | Linux Wayland |
|---|---|---|---|---|
| GPU | direct Metal | DX12, WARP fallback, CPU first frame | Vulkan, CPU fallback | Vulkan, CPU fallback |
| Min OS | bundle default 13.0; glass 26+ | not stated; Win11 for Mica / snap flyout | not stated | not stated |
| App menu | native | native only with OS frame | KDE-style global menu only | same |
| Context menu | native | native | drawn fallback (opt-in wiring) | drawn fallback |
| Tray | yes | yes | SNI host required | SNI; GNOME needs extension |
| Badge / progress | badge only | both | LauncherEntry docks | same |
| Global shortcuts | yes | yes | grabs | portal, may prompt |
| Window position restore | yes | yes | yes | size only |
| File dialogs | native | native | portal only | portal only |
| Notifications | signed `.app` only | toast + AUMID | fd.o / portal, no reply | same |
| Titlebar | traffic-light inset | Rune caption buttons | native frame unless `own_frame` | Rune CSD on GNOME |

Linux runtime deps loaded by `dlopen`: `libxkbcommon.so.0`, `libwayland-client.so.0`; plus `libssl` for the updater and PulseAudio/ALSA for audio. Most Linux shell features depend on the `dbus` feature (default).

Limitations the docs themselves call out:
- No general render thread; everything runs on the UI thread (`PLAN.md:97-107`).
- `TextEdit` is a contiguous `String`; rope is Target (`PLAN.md:218-221`).
- Hot reload ~1–8 s (`PLAN.md:162-163`).
- Perf gates on reserved hardware are Target (`PLAN.md:200`).
- `ELECTRON.md:106-108`: no native crash dumps, no macOS Dock progress, Windows open-file forwarding, updater downstream validation (#6142), no bundled webview example (#412).

## 6. What ELECTRON.md says

- **Model change:** main + renderer + IPC collapses to one process. Handlers mutate `&mut S` directly; background work uses `rune::task::spawn` and returns through `AppHandle::update` / `update_if`; start post-launch work in `App::on_ready`; use `Live<T>` for 60–120 Hz streams (`ELECTRON.md:7-43`).
- **Worked example:** `examples/electron-port` wires multi-window shared state, restored geometry, native menus, context menus, tray, notifications, deep links, unsaved-changes prompts, badges and an updater demo.
- **Feature map** (`ELECTRON.md:49-78`), its own status column:
  - *exists:* BrowserWindow/multi-window, frameless + traffic lights, placement persistence, app lifecycle (`on_quit_request`, `keep_running`), close prevention, Tray, Notification, jump list, globalShortcut, clipboard, file drag in/out, dialogs, shell open/reveal, nativeTheme, powerMonitor, login item + safeStorage, print, autoUpdater, bundling/signing.
  - *partial:* application menus (says Linux unsupported), context menus (Linux drawn), deep links (says no Linux runtime claim), file associations (Windows open-file missing), dock progress (not on macOS), webview (bring your own), crashReporter (panic recovery only).
  - *by design / n/a:* IPC, preload, Node APIs.
- **Needs a bundle:** macOS notifications, URL schemes, file associations and login items need a signed `.app`; Windows needs AUMID registration (done by `rune_notify::register`); Linux needs a `.desktop` matching `rune::set_app_id` (`ELECTRON.md:80-86`).
- **Footprint claim:** 9.5–70 MB private working set for a one-window hello on Windows 11 depending on GPU (`ELECTRON.md:92-97`); their measurement, not reproduced.
- **What it does not cover:** nothing about porting the UI layer itself (DOM/CSS/JS frameworks; `REACT.md` is the nearest), terminals, webviews beyond "bring your own", or testing migration. Three Linux rows are staler than the source (section 0).

## 7. Gap list for our app

**Must bring a third-party crate or write ourselves**

| Need | Gap | Likely route |
|---|---|---|
| Terminal emulator | No VT parser, grid model, scrollback, PTY | `portable-pty` + `alacritty_terminal` (or `vte` + own grid); key encoding, mouse reporting, selection, resize; paint with `rune::grid()` (untested by any example) |
| Chat timeline | No message list, tool-call cards, composer widget | Build on `virtual_rows` + `stick_bottom` + `ScrollAnchor` + `Markdown::for_stream` + `selection_group` / `virtual_document_copy` |
| Command palette | Absent | `Dialog` + `TextInput` + `PopupList` + `KC/search.rs` |
| QR code | Absent | `qrcode` / `fast_qr` → `El::pixels` |
| Daemon transport | No socket client, no async runtime, no serde | `std` sockets or tokio on our own thread; `serde_json`; bridge with `AppHandle::update_if` |
| HTTP / WebSocket / SSE | `rune-http` is not an app client | `ureq` or `reqwest`, `tungstenite` |
| Remote images | No native URL loading | fetch bytes, then `ImageCache::load` |
| Markdown raw HTML, footnotes | Not rendered | accept, or pre-process |
| Editor: replace UI, minimap, LSP, completion | Absent | build on decoration/hover hooks |
| Large-file editing | `String` backing, unwrapped scales with buffer | cap file size or read-only `CodeView` for big files |
| Runtime theme files | Themes are Rust crates | own JSON → `Kit` loader |
| Small widgets | Avatar, breadcrumb, empty state, status bar, search field, pagination, tabs-with-panels | trivial compositions |
| Custom-scheme opens | `open_url` allows only http/https/mailto | spawn `open` / `xdg-open` / `ShellExecute` ourselves |
| Crash reporting | Panic recovery only | `crash-handler` / Sentry |
| Update UI and release pipeline | No update UI; `rune bundle` emits no manifests | draw it; script `rune-update-sign` |
| Installers | No NSIS/MSI, rpm, Flatpak, universal macOS | `lipo` ourselves; accept MSIX / `win-setup` / deb / AppImage |
| Linux menus on GNOME, context menus on Linux | Not native | kit `Menubar` + wire `on_popup_menu` fallback |
| Notification sound helper, mp3 | WAV only by default | ship WAV, or enable `audio-decode` |
| Pixel-golden test harness | Goldens are text/JSON | wrap `--snap` + image diff |

**Provided, but treat as risk until we prove it in a spike**
- `rune-update` end-to-end install on all three OSes (no in-repo real install; #6142).
- `CodeEditor`, `LogView`, `rune::grid`, `Menubar`, `Dock`: no gallery story or example.
- Linux desktop integration generally: no compositor in CI; `message_dialog` admits it was never clicked; heavy reliance on portals, D-Bus and `dlopen`ed system libs.
- UI-thread-only frame model with token-rate streaming into a long virtualized markdown timeline.
- API stability: no releases, 1.2 MB changelog, docs contradicting source; budget for churn on every rev bump, and we cannot upstream fixes by PR.
