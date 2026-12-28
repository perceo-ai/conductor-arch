//! Interrupting the person: system notifications, the sound a finished chat
//! makes, and whether the system is holding interruptions back.
//!
//! [`Alerts::System`] is the real thing. [`Alerts::Scripted`] is for tests
//! and headless renders: it shows and plays nothing and records what was
//! asked. *Whether* to interrupt is decided before anything here is called,
//! by the rules in `domain::alerts`.
//!
//! macOS shows notifications only from a signed app bundle, so a
//! development build posts nothing there; the log says so once.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use rune::{AppHandle, AudioClip, AudioClipPlayer, Tx};

use super::log::{Category, Log};
use crate::daemon::{DaemonId, spawn_or_run};
use crate::domain::alerts::Disturb;
use crate::screens::workspace::alerts;
use crate::state::AppState;

use super::flavor::Flavor;

/// The sound a finished chat makes. Uncompressed, which Rune plays with no
/// decoder.
const CHIME: &[u8] = include_bytes!("../../assets/sounds/turn-complete.wav");

/// How loud the chime plays, as a share of full volume. The one place it is
/// written.
const CHIME_VOLUME: f32 = 0.6;
const _: () = assert!(CHIME_VOLUME > 0.0 && CHIME_VOLUME <= 1.0);

/// The key a notification carries its chat under. A click hands it back.
const CHAT_KEY: &str = "chat";
/// The key it carries the machine that chat is on under.
const MACHINE_KEY: &str = "machine";

/// One system notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// Stable for one occurrence: posting the same id again replaces the
    /// notification instead of stacking a second.
    pub id: String,
    pub title: String,
    pub body: String,
    /// The chat it is about, when it is about one.
    pub thread_id: Option<i64>,
    /// The machine that chat is on: chat numbers are per machine.
    pub machine: DaemonId,
}

/// What a clicked notification was about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clicked {
    pub thread_id: Option<i64>,
    /// `None` on a notification from a version that did not say.
    pub machine: Option<DaemonId>,
}

impl Clicked {
    /// Read back what [`Notice::info`] wrote.
    fn read<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        Self {
            thread_id: get(CHAT_KEY).and_then(|chat| chat.parse().ok()),
            machine: get(MACHINE_KEY).and_then(|machine| serde_json::from_str(machine).ok()),
        }
    }
}

impl Notice {
    /// What the notification carries, for a click to hand back: the key and
    /// value of each part.
    fn info(&self) -> Vec<(&'static str, String)> {
        let Some(thread_id) = self.thread_id else {
            return Vec::new();
        };
        let mut info = vec![(CHAT_KEY, thread_id.to_string())];
        info.extend(
            serde_json::to_string(&self.machine)
                .ok()
                .map(|machine| (MACHINE_KEY, machine)),
        );
        info
    }
}

/// One thing scripted alerts were asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertCall {
    Notify(Notice),
    Chime,
}

/// What scripted alerts recorded, and what they answer.
#[derive(Default)]
pub struct Script {
    calls: Vec<AlertCall>,
    /// Whether the system allows interruptions; `None` when it will not say.
    interruptions_allowed: Option<bool>,
}

/// See the module documentation. Cheap to clone; clones share one record.
#[derive(Clone)]
pub enum Alerts {
    System,
    Scripted(Arc<Mutex<Script>>),
}

impl Alerts {
    /// Alerts that show and play nothing.
    #[must_use]
    pub fn scripted() -> Self {
        Self::Scripted(Arc::new(Mutex::new(Script::default())))
    }

    /// Show a system notification. Returns at once: the system is asked off
    /// the UI thread, because the first ask on Linux waits for its
    /// notification service.
    pub fn notify(&self, log: &Log, notice: Notice) {
        match self {
            Self::System => {
                let log = log.clone();
                spawn_or_run(move || post(&log, &notice));
            }
            Self::Scripted(script) => lock(script).calls.push(AlertCall::Notify(notice)),
        }
    }

    /// Play the finished-chat sound from its start. A second chime while
    /// one is playing starts it over.
    pub fn chime(&self, log: &Log) {
        match self {
            Self::System => {
                let log = log.clone();
                spawn_or_run(move || {
                    if let Err(reason) = play_chime() {
                        // Once would do, but a missing audio device is rare
                        // and each line names the time it was missed.
                        log.write(
                            Category::Error,
                            &format!("the chime did not play: {reason}"),
                        );
                    }
                });
            }
            Self::Scripted(script) => lock(script).calls.push(AlertCall::Chime),
        }
    }

    /// Whether the system is holding interruptions back, asked now: it is
    /// the person's state at this moment that matters. Never waits.
    #[must_use]
    pub fn disturb(&self) -> Disturb {
        Disturb::from_allowed(match self {
            Self::System => rune_notify::interruptions_allowed(),
            Self::Scripted(script) => lock(script).interruptions_allowed,
        })
    }

    /// Everything scripted alerts were asked to do, oldest first.
    #[cfg(test)]
    #[must_use]
    pub fn calls(&self) -> Vec<AlertCall> {
        match self {
            Self::System => Vec::new(),
            Self::Scripted(script) => lock(script).calls.clone(),
        }
    }

    /// Script what the system says about do-not-disturb.
    #[cfg(test)]
    pub fn set_interruptions_allowed(&self, allowed: Option<bool>) {
        if let Self::Scripted(script) = self {
            lock(script).interruptions_allowed = allowed;
        }
    }
}

fn lock(script: &Mutex<Script>) -> std::sync::MutexGuard<'_, Script> {
    script.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tell the system who is posting. Call once, before the window opens:
/// Windows files notifications under this identity, and shows none without
/// it.
pub fn register(log: &Log) {
    let identity = rune_notify::Identity::new(Flavor::CURRENT.id, Flavor::CURRENT.name);
    if let Err(reason) = rune_notify::register(&identity) {
        log.write(
            Category::Error,
            &format!("notifications could not be set up: {reason}"),
        );
    }
}

/// Answer clicks on notifications: bring the window forward and open the
/// chat. Call once, on the main thread, before the app runs: macOS hands the
/// click that started the app only to whoever is listening by then. What is
/// asked of `ui` before the window exists waits for it.
///
/// Windows and Linux deliver a click only while the app that posted runs.
pub fn answer_clicks(ui: AppHandle<AppState>) {
    rune_notify::on_click(move |click| {
        let clicked = Clicked::read(|key| click.get(key));
        match click.activation_token() {
            Some(token) => ui.activate(token),
            None => ui.open(),
        }
        ui.update(move |app: &mut AppState, tx: &mut Tx| {
            alerts::open(app, &clicked);
            tx.request_poll();
        });
    });
}

fn post(log: &Log, notice: &Notice) {
    static SAID_UNAVAILABLE: AtomicBool = AtomicBool::new(false);
    if !rune_notify::available() {
        if !SAID_UNAVAILABLE.swap(true, Ordering::Relaxed) {
            log.write(
                Category::App,
                "notifications are unavailable: on macOS they need the signed app, \
                 on Linux a notification service",
            );
        }
        return;
    }
    // Silent: the app has its own sound for a finished chat, and two sounds
    // for one event is one too many.
    let mut notification =
        rune_notify::Notification::new(&notice.id, &notice.title).body(&notice.body);
    for (key, value) in notice.info() {
        notification = notification.info(key, value);
    }
    if let Some(thread_id) = notice.thread_id {
        notification = notification.group(format!("{CHAT_KEY}-{thread_id}"));
    }
    if !rune_notify::post(&notification) {
        log.write(
            Category::Error,
            &format!("the system refused notification {}", notice.id),
        );
    }
}

fn play_chime() -> Result<(), String> {
    static PLAYER: Mutex<Option<AudioClipPlayer>> = Mutex::new(None);
    let mut player = PLAYER.lock().unwrap_or_else(PoisonError::into_inner);
    if player.is_none() {
        let clip = AudioClip::from_wav_bytes(CHIME).map_err(|error| format!("{error:?}"))?;
        let opened = AudioClipPlayer::open(clip).map_err(|error| format!("{error:?}"))?;
        opened.set_volume(CHIME_VOLUME);
        *player = Some(opened);
    }
    if let Some(player) = player.as_ref() {
        player.stop();
        player.play();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use rune::AudioClip;

    use super::{AlertCall, Alerts, CHIME, Clicked, Notice};
    use crate::daemon::DaemonId;
    use crate::domain::alerts::Disturb;
    use crate::os::Log;

    #[test]
    fn the_chime_is_a_sound_rune_plays_without_a_decoder() {
        let clip = AudioClip::from_wav_bytes(CHIME).unwrap();
        assert!(clip.sample_rate() > 0);
    }

    #[test]
    fn scripted_alerts_record_and_touch_nothing() {
        let alerts = Alerts::scripted();
        let log = Log::memory();
        let notice = Notice {
            id: "turn-1-7-completed".to_owned(),
            title: "payments-retry".to_owned(),
            body: "Done in 4m 12s".to_owned(),
            thread_id: Some(7),
            machine: DaemonId::Local,
        };
        alerts.notify(&log, notice.clone());
        alerts.chime(&log);
        assert_eq!(
            alerts.calls(),
            [AlertCall::Notify(notice), AlertCall::Chime]
        );
        assert_eq!(log.entries(), [] as [String; 0]);
    }

    #[test]
    fn a_click_hands_back_the_chat_and_its_machine() {
        let notice = |thread_id, machine| Notice {
            id: "turn-1-7-completed".to_owned(),
            title: "payments-retry".to_owned(),
            body: "Done".to_owned(),
            thread_id,
            machine,
        };
        let read = |notice: &Notice| {
            let info = notice.info();
            Clicked::read(|key| {
                let mut parts = info.iter();
                parts.find_map(|(name, value)| (*name == key).then_some(value.as_str()))
            })
        };
        for machine in [DaemonId::Local, DaemonId::Saved("studio".to_owned())] {
            let clicked = read(&notice(Some(7), machine.clone()));
            assert_eq!(clicked.thread_id, Some(7));
            assert_eq!(clicked.machine, Some(machine));
        }
        assert_eq!(read(&notice(None, DaemonId::Local)).thread_id, None);
        // One posted before the machine was carried still leads to its chat.
        let old = Clicked::read(|key| (key == "chat").then_some("7"));
        assert_eq!((old.thread_id, old.machine), (Some(7), None));
    }

    #[test]
    fn scripted_do_not_disturb_is_what_the_test_says() {
        let alerts = Alerts::scripted();
        assert_eq!(alerts.disturb(), Disturb::Unknown);
        alerts.set_interruptions_allowed(Some(false));
        assert_eq!(alerts.disturb(), Disturb::Held);
        alerts.set_interruptions_allowed(Some(true));
        assert_eq!(alerts.disturb(), Disturb::Allowed);
    }
}
