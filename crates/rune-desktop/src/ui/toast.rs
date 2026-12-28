//! Toasts: short messages at the bottom right that go away on their own.
//!
//! Each is announced to screen readers when it appears (errors at once,
//! the rest when the reader is idle). Timers stop while the pointer is over
//! the stack, so a message cannot vanish while it is being read. Showing the
//! same message again moves it to the front instead of stacking a copy.

use rune::{El, Icon, LiveRegion, Tx, col, icon, row};
use rune_kit::{Button, ButtonVariant, ToastEffect, ToastEvent, ToastStack};

use super::copied::{Copied, copy_button};
use super::overlay::{self, Action, Msg, Overlays};
use super::{Ui, icons, label};
use crate::state::AppState;
use crate::strings::{copied as copied_copy, toast as copy};
use crate::theme::{Rgba, Theme, size, space, timing, typography};

/// How serious a toast is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

impl Level {
    const fn glyph(self) -> &'static Icon {
        match self {
            Self::Info => &icons::ALERT_CIRCLE,
            Self::Success => &icons::CIRCLE_CHECK,
            Self::Warning => &icons::ALERT,
            Self::Error => &icons::CIRCLE_X,
        }
    }

    const fn color(self, theme: &Theme) -> Rgba {
        match self {
            Self::Info => theme.text.label,
            Self::Success => theme.status.success,
            Self::Warning => theme.status.warning,
            Self::Error => theme.status.error,
        }
    }

    /// What a screen reader says before the message.
    const fn spoken(self) -> &'static str {
        match self {
            Self::Info => copy::INFO,
            Self::Success => copy::SUCCESS,
            Self::Warning => copy::WARNING,
            Self::Error => copy::ERROR,
        }
    }
}

/// How long a toast stays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Lifetime {
    /// Long enough to read one line; errors get a little longer.
    #[default]
    Standard,
    /// For messages with more to read or act on.
    Long,
    /// Until the person closes it.
    Sticky,
}

/// A button on a toast. Pressing it runs the action and closes the toast.
#[derive(Clone)]
struct ToastAction {
    label: String,
    run: Action,
}

/// A message to show.
#[derive(Clone)]
pub struct Toast {
    level: Level,
    message: String,
    detail: Option<String>,
    lifetime: Lifetime,
    action: Option<ToastAction>,
    on_dismiss: Option<Action>,
}

impl Toast {
    #[must_use]
    pub fn new(level: Level, message: &str) -> Self {
        Self {
            level,
            message: message.to_owned(),
            detail: None,
            lifetime: Lifetime::Standard,
            action: None,
            on_dismiss: None,
        }
    }

    #[must_use]
    pub fn info(message: &str) -> Self {
        Self::new(Level::Info, message)
    }

    #[must_use]
    pub fn success(message: &str) -> Self {
        Self::new(Level::Success, message)
    }

    #[must_use]
    pub fn warning(message: &str) -> Self {
        Self::new(Level::Warning, message)
    }

    #[must_use]
    pub fn error(message: &str) -> Self {
        Self::new(Level::Error, message)
    }

    /// A second line: the reason, or what to do next.
    #[must_use]
    pub fn detail(mut self, detail: &str) -> Self {
        self.detail = Some(detail.to_owned());
        self
    }

    #[must_use]
    pub const fn lifetime(mut self, lifetime: Lifetime) -> Self {
        self.lifetime = lifetime;
        self
    }

    /// Stay until closed.
    #[must_use]
    pub const fn sticky(self) -> Self {
        self.lifetime(Lifetime::Sticky)
    }

    /// Add a button, such as "Try again".
    #[must_use]
    pub fn action(mut self, label: &str, run: impl Fn(&mut AppState) + 'static) -> Self {
        self.action = Some(ToastAction {
            label: label.to_owned(),
            run: overlay::action(run),
        });
        self
    }

    /// Run this when the person closes the toast with its close button:
    /// their "not now". Not run when the toast's own button is pressed or
    /// when it times out.
    #[must_use]
    pub fn on_dismiss(mut self, run: impl Fn(&mut AppState) + 'static) -> Self {
        self.on_dismiss = Some(overlay::action(run));
        self
    }

    /// Seconds until the toast closes on its own; `None` for a sticky one.
    fn seconds(&self) -> Option<f64> {
        match (self.lifetime, self.level) {
            (Lifetime::Sticky, _) => None,
            (Lifetime::Long, _) => Some(f64::from(timing::TOAST_LONG)),
            (Lifetime::Standard, Level::Error) => Some(f64::from(timing::TOAST_ERROR)),
            (Lifetime::Standard, _) => Some(f64::from(timing::TOAST)),
        }
    }

    /// Everything it says, for copying.
    fn text(&self) -> String {
        self.detail
            .iter()
            .fold(self.message.clone(), |text, detail| {
                format!("{text}\n{detail}")
            })
    }

    /// Two toasts with the same identity are the same message.
    fn identity(&self) -> String {
        format!("{:?}\u{1f}{}", self.level, self.message)
    }
}

/// A change waiting for the clock: update functions have none, so the frame
/// hook applies these.
enum Pending {
    Show(Toast),
    Dismiss(u64),
    Hover(bool),
}

/// The toasts on screen, oldest first, and their timers.
#[derive(Default)]
pub struct Toasts {
    stack: ToastStack<Toast>,
    pending: Vec<Pending>,
}

impl Toasts {
    pub(super) fn show(&mut self, toast: Toast) {
        self.pending.push(Pending::Show(toast));
    }

    pub(super) fn dismiss(&mut self, id: u64) {
        self.pending.push(Pending::Dismiss(id));
    }

    fn hover(&mut self, over: bool) {
        self.pending.push(Pending::Hover(over));
    }

    /// How many toasts are showing.
    #[must_use]
    pub fn len(&self) -> usize {
        self.stack.entries().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.stack.entries().is_empty()
    }

    /// The messages showing, oldest first.
    #[must_use]
    pub fn messages(&self) -> Vec<&str> {
        self.stack
            .entries()
            .iter()
            .map(|entry| entry.options.message.as_str())
            .collect()
    }

    /// Apply queued changes and close toasts whose time is up. Returns
    /// whether the toasts on screen changed.
    pub(super) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let before: Vec<u64> = self.stack.entries().iter().map(|entry| entry.id).collect();
        let mut events: Vec<ToastEvent<Toast>> = std::mem::take(&mut self.pending)
            .into_iter()
            .map(|pending| match pending {
                Pending::Show(toast) => ToastEvent::Shown {
                    key: toast.identity(),
                    secs: toast.seconds(),
                    options: toast,
                    now,
                },
                Pending::Dismiss(id) => ToastEvent::Dismissed { id: Some(id), now },
                Pending::Hover(true) => ToastEvent::PointerOver { now },
                Pending::Hover(false) => ToastEvent::PointerLeft { now },
            })
            .collect();
        if self.stack.next_due().is_some_and(|due| due <= now) {
            events.push(ToastEvent::Tick { now });
        }
        for event in events {
            for effect in self.stack.step(event) {
                if let ToastEffect::WakeAt(due) = effect {
                    tx.wake_at(due);
                }
            }
        }
        let after = self.stack.entries().iter().map(|entry| entry.id);
        !after.eq(before)
    }
}

fn toast_key(id: u64) -> String {
    format!("toast-{id}")
}

fn card(id: u64, toast: &Toast, copied: &Copied, ui: &Ui) -> El {
    let theme = &ui.theme;
    let key = toast_key(id);
    let dismiss = move |app: &mut AppState| overlay::update(app, Msg::DismissToast(id));
    let glyph = row().h(size::ICON_BUTTON).items_center().child(
        icon(toast.level.glyph(), size::ICON)
            .color(toast.level.color(theme).into())
            .label(toast.level.spoken()),
    );
    let words = col().grow(1.0).shrink().gap(space::XS).pt(space::XS).child(
        label(&toast.message, typography::BODY_STRONG, theme.text.heading)
            .wrap()
            .w_full(),
    );
    let words = match &toast.detail {
        Some(detail) => words.child(
            label(detail, typography::SMALL, theme.text.label)
                .wrap()
                .w_full(),
        ),
        None => words,
    };
    let words = match &toast.action {
        Some(action) => {
            let run = action.run.clone();
            let button = Button::new(&action.label)
                .variant(ButtonVariant::Neutral)
                .on_press(move |app: &mut AppState| {
                    dismiss(app);
                    run(app);
                })
                .build(&ui.kit)
                .key(format!("{key}-action"));
            words.child(row().pt(space::SM).child(button))
        }
        None => words,
    };
    // An error is what people pass on, so it can be taken whole.
    let copy = (toast.level == Level::Error).then(|| {
        let key = format!("{key}-copy");
        let text = toast.text();
        copy_button(
            copied.is(&key),
            &ui.kit,
            &key,
            copied_copy::COPY_ERROR,
            text,
        )
    });
    // Our own close button: the kit's is smaller than a comfortable target.
    let on_dismiss = toast.on_dismiss.clone();
    let close = super::icon_button(&icons::X, copy::DISMISS)
        .on_press(move |app: &mut AppState| {
            dismiss(app);
            if let Some(run) = &on_dismiss {
                run(app);
            }
        })
        .build(&ui.kit)
        .key(format!("{key}-close"));
    let body = row()
        .w_full()
        .items_start()
        .gap(space::MD)
        .child(glyph)
        .child(words)
        .children(copy)
        .child(close);
    // An error interrupts; anything else waits for the reader to be idle.
    let (role, live) = if toast.level == Level::Error {
        ("alert", LiveRegion::Assertive)
    } else {
        ("status", LiveRegion::Polite)
    };
    let built = rune_kit::Toast::custom(key, body)
        .role(role)
        .live_region(live)
        .build(&ui.kit)
        .label(&toast.message);
    match &toast.detail {
        Some(detail) => built.description(detail),
        None => built,
    }
}

/// Draw the toast stack into the overlay layer.
pub(super) fn draw(overlays: &Overlays, ui: &mut Ui) {
    let toasts = &overlays.toasts;
    if toasts.is_empty() {
        return;
    }
    let region = toasts
        .stack
        .entries()
        .iter()
        .fold(rune_kit::ToastRegion::new(), |region, entry| {
            region.toast(card(entry.id, &entry.options, &overlays.copied, ui))
        })
        .pin(None, None, Some(space::XL), Some(space::XL))
        .gap(space::MD)
        .build(&ui.kit)
        .on_hover_change(|app: &mut AppState, over, _: &mut Tx| app.overlays.toasts.hover(over));
    ui.overlays.push(region);
}
