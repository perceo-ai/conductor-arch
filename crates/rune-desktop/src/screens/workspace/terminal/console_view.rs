//! The Setup and Run consoles: what the script is doing, the controls to
//! start and stop it, and, until there is a script, the prompt an agent can
//! write one from.

use rune::{Color, El, ScrollSpec, col, row, spacer};
use rune_kit::{AnsiLogView, AnsiPalette, Badge, BadgeVariant, Button, ButtonVariant};

use super::console::{self, Msg as ConsoleMsg};
use super::limits::FAINT_OPACITY;
use super::scripts::{Actions, Pending, RunScript, ScriptKind};
use super::state::{Dock, Prompt};
use super::update::Msg;
use super::view::act;
use crate::state::AppState;
use crate::strings::terminal as copy;
use crate::theme::{Theme, radius, space, typography};
use crate::ui::{self, Ui};

#[must_use]
pub fn view(app: &AppState, ui: &Ui, workspace: &str, dock: &Dock, kind: ScriptKind) -> El {
    let live = kind == ScriptKind::Run && console::run_is_live(app, workspace);
    let mut console = col()
        .key(match kind {
            ScriptKind::Setup => "console-setup",
            ScriptKind::Run => "console-run",
        })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(space::MD)
        .px(space::LG)
        .py(space::MD)
        .child(header(ui, workspace, dock, kind, live));
    if kind == ScriptKind::Run && !dock.scripts.is_empty() {
        console = console.child(scripts(ui, &dock.scripts));
    }
    let has_output = kind == ScriptKind::Run && !dock.log.text.trim().is_empty();
    console.child(if has_output {
        output(ui, dock)
    } else {
        prompt(ui, &dock.console(kind).prompt, kind)
    })
}

fn header(ui: &Ui, workspace: &str, dock: &Dock, kind: ScriptKind, live: bool) -> El {
    let theme = &ui.theme;
    let actions = Actions::of(
        kind,
        live,
        dock.pending,
        dock.has_script(kind),
        dock.console(kind).prompt.text(),
    );
    let mut header = row()
        .w_full()
        .center()
        .gap(space::MD)
        .child(ui::label(copy::heading(kind), typography::HEADING, theme.text.heading).role("heading"));
    if live {
        header = header.child(
            Badge::new(copy::RUNNING)
                .variant(BadgeVariant::Success)
                .role(Some("status"))
                .build(&ui.kit)
                .key("console-running"),
        );
    }
    header = header.child(spacer());
    // One of these at a time: a request in flight, a stop, a start, or,
    // with no script to start, its prompt for a chat.
    let waiting = match dock.pending {
        Some(Pending::Starting(starting)) if starting == kind => Some(copy::STARTING),
        Some(Pending::Stopping) if kind == ScriptKind::Run => Some(copy::STOPPING),
        _ => None,
    };
    if let Some(waiting) = waiting {
        header.child(
            Button::new(waiting)
                .disabled(true)
                .build(&ui.kit)
                .key("console-waiting"),
        )
    } else if actions.stop {
        let owner = workspace.to_owned();
        header.child(
            Button::new(copy::STOP_RUN)
                .variant(ButtonVariant::Danger)
                .on_press(act(move || {
                    Msg::Console(ConsoleMsg::Stop {
                        workspace: owner.clone(),
                    })
                }))
                .build(&ui.kit)
                .key("console-stop"),
        )
    } else if actions.start {
        let owner = workspace.to_owned();
        header.child(
            Button::new(copy::RUN)
                .on_press(act(move || {
                    Msg::Console(ConsoleMsg::Start {
                        workspace: owner.clone(),
                        kind,
                    })
                }))
                .build(&ui.kit)
                .key("console-start")
                // "Run" alone, on a tab also called Run, says too little
                // to someone who cannot see where it sits.
                .description(copy::start(kind)),
        )
    } else if actions.add_prompt_to_chat {
        let owner = workspace.to_owned();
        header.child(
            Button::new(copy::ADD_PROMPT_TO_CHAT)
                .on_press(act(move || {
                    Msg::Console(ConsoleMsg::AddPromptToChat {
                        workspace: owner.clone(),
                        kind,
                    })
                }))
                .build(&ui.kit)
                .key("console-add-prompt"),
        )
    } else {
        header
    }
}

/// The run scripts the repository configures, and where each can run.
fn scripts(ui: &Ui, scripts: &[RunScript]) -> El {
    let theme = &ui.theme;
    let mut list = row()
        .key("console-scripts")
        .role("list")
        .label(copy::SCRIPTS)
        .w_full()
        .gap(space::LG);
    for script in scripts {
        let places = copy::availability(script.availability);
        let runnable = copy::runnable(&script.runnable);
        list = list.child(
            row()
                .key(format!("console-script-{}", script.id))
                .role("listitem")
                .center()
                .gap(space::SM)
                .child(ui::label(&script.id, typography::CODE, theme.text.body))
                .child(ui::label(places, typography::CAPTION, theme.text.label))
                .child(ui::label(runnable, typography::CAPTION, theme.text.label)),
        );
    }
    list
}

fn palette(theme: &Theme) -> AnsiPalette {
    let mut colors = [Color::from(theme.terminal.foreground); 16];
    let named = theme.ansi.normal.in_order().into_iter().chain(theme.ansi.bright.in_order());
    for (slot, color) in colors.iter_mut().zip(named) {
        *slot = color.into();
    }
    AnsiPalette {
        colors,
        default_fg: theme.terminal.foreground.into(),
        default_bg: theme.terminal.background.into(),
        dim_alpha: FAINT_OPACITY,
    }
}

fn output(ui: &Ui, dock: &Dock) -> El {
    let theme = &ui.theme;
    let log = AnsiLogView::new(&dock.log.parsed)
        .style(typography::TERMINAL.into())
        .palette(palette(theme))
        .wrap(true)
        .pad_x(space::MD)
        .pad_y(space::MD)
        .label(copy::RUN_OUTPUT)
        // The panel below scrolls, so the log does not scroll inside it.
        .internal_scroll(false)
        .build(&ui.kit);
    col()
        .key("console-output")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .radius(radius::SM)
        .fill(theme.terminal.background.into())
        .scroll(ScrollSpec { stick_bottom: true })
        .child(log)
}

fn prompt(ui: &Ui, prompt: &Prompt, kind: ScriptKind) -> El {
    let theme = &ui.theme;
    let note = |text: &str| ui::label(text, typography::SMALL, theme.text.label).wrap();
    let panel = col().key("console-prompt").w_full().grow(1.0).min_h(0.0).gap(space::MD);
    match prompt {
        Prompt::Loading => panel.child(note(copy::LOADING)),
        Prompt::Unavailable(reason) => panel.child(note(&copy::prompt_unavailable(reason))),
        Prompt::Ready(text) if text.trim().is_empty() => panel.child(note(copy::NO_PROMPT)),
        Prompt::Ready(text) => panel.child(note(copy::hint(kind))).child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(space::LG)
                .radius(radius::SM)
                .fill(theme.surface.code.into())
                .scroll(ScrollSpec::default())
                .child(ui::label(text, typography::CODE, theme.code.foreground).wrap()),
        ),
    }
}
