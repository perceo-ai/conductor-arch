//! The dialog for a schedule: what it sends, what it asks for first, and
//! what it shows of a schedule there is.

use archductor_core::archcar::protocol::{ArchcarChatThread, ArchcarRequest, ArchcarResponse};
use archductor_core::schedules::{Schedule, ScheduleSpec, Target, Weekday, When};

use super::{Invalid, KEY, Msg, form_mut, update};
use crate::screens::dialogs::picker::Fetch;
use crate::screens::dialogs::{Dialog, open};
use crate::screens::schedules::tests::list;
use crate::strings::schedules::editor as copy;
use crate::testing::{FakeDaemon, Harness, fixtures};

fn chat(id: i64, provider: &str, title: &str) -> ArchcarChatThread {
    ArchcarChatThread {
        id,
        provider: provider.to_owned(),
        title: title.to_owned(),
        status: "idle".to_owned(),
        model: None,
        effort_mode: None,
        fast_mode: false,
        updated_at: "1766400000".to_owned(),
        archived_at: None,
    }
}

fn daemon() -> FakeDaemon {
    let daemon = crate::screens::dialogs::tests::daemon();
    daemon.respond(|request| match request {
        ArchcarRequest::ListChatThreads { workspace } => Some(ArchcarResponse::ChatThreads {
            workspace: workspace.clone(),
            threads: vec![
                chat(31, "claude", "Support inbox"),
                chat(32, "shell", "Terminal"),
            ],
        }),
        ArchcarRequest::CreateSchedule { .. } | ArchcarRequest::EditSchedule { .. } => {
            Some(ArchcarResponse::Schedule {
                schedule: list().schedules.remove(0),
            })
        }
        _ => None,
    });
    daemon
}

fn start(dark: bool, schedule: Option<Schedule>) -> Harness {
    let builder = Harness::builder().daemon(daemon()).size(1100.0, 1100.0);
    let mut app = if dark { builder } else { builder.light() }.start();
    let schedule = schedule.map(Box::new);
    app.change(|app| open(app, Dialog::Schedule { schedule }, None));
    app.settle();
    app
}

fn existing(name: &str) -> Schedule {
    let mut all = list().schedules.into_iter();
    all.find(|schedule| schedule.spec.name == name).unwrap()
}

fn send(app: &mut Harness, msg: Msg) {
    app.change(|app| update(app, msg));
    app.settle();
}

/// What was sent to be saved, and for which schedule.
fn saved(app: &Harness) -> Vec<(Option<i64>, ScheduleSpec)> {
    app.daemon
        .requests()
        .into_iter()
        .filter_map(|request| match request {
            ArchcarRequest::CreateSchedule { spec } => Some((None, spec)),
            ArchcarRequest::EditSchedule { schedule_id, spec } => Some((Some(schedule_id), spec)),
            _ => None,
        })
        .collect()
}

fn invalid(app: &mut Harness) -> Option<Invalid> {
    let mut found = None;
    app.change(|app| found = form_mut(app).and_then(|form| form.invalid));
    found
}

#[test]
fn a_new_schedule_opens_a_workspace_on_weekday_mornings() {
    let mut app = start(true, None);
    app.type_into("schedule-prompt", "Look for new bugs");
    app.type_into("schedule-name", "Morning look");
    app.click("schedule-draft");
    app.snapshot("dialog-schedule-dark");
    app.dump_tree("dialog-schedule");
    app.assert_accessible();
    app.click("schedule-submit");
    app.settle();
    let (id, spec) = saved(&app).remove(0);
    assert_eq!(id, None);
    assert_eq!((spec.name.as_str(), spec.prompt.as_str()), ("Morning look", "Look for new bugs"));
    assert_eq!(spec.when, When::Weekday { hour: 9, minute: 0 });
    let Target::NewWorkspace {
        repository,
        provider,
        draft_pr,
        ..
    } = spec.target
    else {
        panic!("not a new workspace");
    };
    assert_eq!((repository.as_str(), provider.as_str(), draft_pr), ("conductor", "claude", true));
    assert!(!app.state().overlays.is_open(KEY));
    assert!(app.has_text(copy::CREATED));
}

#[test]
fn it_asks_for_what_is_missing_and_sends_nothing() {
    let mut app = start(false, None);
    app.click("schedule-submit");
    assert_eq!(invalid(&mut app), Some(Invalid::Prompt));
    assert!(app.has_text(copy::PROMPT_NEEDED));
    app.type_into("schedule-prompt", "Anything new?");
    app.click("schedule-submit");
    assert_eq!(invalid(&mut app), Some(Invalid::Name));
    app.type_into("schedule-name", "Inbox");

    app.click("schedule-every-3");
    app.click("schedule-day-mon");
    app.click("schedule-submit");
    assert_eq!(invalid(&mut app), Some(Invalid::Days));
    assert!(app.has_text(copy::DAYS_NEEDED));
    app.click("schedule-day-fri");
    app.click("schedule-place-1");
    app.click("schedule-submit");
    assert_eq!(invalid(&mut app), Some(Invalid::Chat));
    app.snapshot("dialog-schedule-light");
    app.assert_accessible();
    assert_eq!(saved(&app), []);

    send(&mut app, Msg::Workspace(fixtures::SECOND_WORKSPACE.to_owned()));
    app.click("schedule-chat-trigger");
    assert!(app.has("schedule-chat-option-31"));
    assert!(!app.has("schedule-chat-option-32"), "a terminal takes no messages");
    app.click("schedule-chat-option-31");
    app.click("schedule-submit");
    app.settle();
    let (_, spec) = saved(&app).remove(0);
    assert_eq!(spec.target, Target::Chat { thread_id: 31 });
    assert_eq!(
        spec.when,
        When::Week {
            days: vec![Weekday::Friday],
            hour: 9,
            minute: 0
        }
    );
}

#[test]
fn saving_an_untouched_schedule_changes_nothing_in_it() {
    for name in ["Morning look", "Inbox", "Dependency check"] {
        let mut was = existing(name);
        // A minute that only the command line offers.
        if let When::Weekday { minute, .. } = &mut was.spec.when {
            *minute = 7;
        }
        let mut app = start(true, Some(was.clone()));
        app.click("schedule-submit");
        app.settle();
        assert_eq!(saved(&app), [(Some(was.id), was.spec)], "{name}");
        assert!(app.has_text(copy::SAVED));
    }
}

#[test]
fn a_chat_is_shown_with_its_workspace_and_lost_with_another_one() {
    let mut app = start(true, Some(existing("Inbox")));
    assert!(app.has_text(fixtures::SECOND_WORKSPACE) && app.has_text("Support inbox"));
    send(&mut app, Msg::Workspace(fixtures::FIRST_WORKSPACE.to_owned()));
    app.click("schedule-submit");
    assert_eq!(invalid(&mut app), Some(Invalid::Chat));
}

#[test]
fn a_refusal_stays_in_the_dialog_with_what_was_typed() {
    let mut app = start(true, Some(existing("Morning look")));
    app.daemon.respond(|request| {
        matches!(request, ArchcarRequest::EditSchedule { .. }).then(|| ArchcarResponse::Error {
            message: "There is no schedule 1".to_owned(),
        })
    });
    app.click("schedule-submit");
    app.settle();
    assert!(app.has("schedule-failure") && app.has_text("There is no schedule 1"));
    assert!(app.state().overlays.is_open(KEY));
}

#[test]
fn a_schedule_whose_repository_is_gone_does_not_move_to_another() {
    let mut was = existing("Morning look");
    was.place = "A repository that was removed".to_owned();
    if let Target::NewWorkspace { repository, .. } = &mut was.spec.target {
        repository.clear();
    }
    let mut app = start(true, Some(was));
    app.type_into("schedule-name", "Early look");
    app.click("schedule-submit");
    app.settle();
    assert_eq!(invalid(&mut app), Some(Invalid::Repository));
    assert!(app.has_text(copy::REPOSITORY_NEEDED));
    assert_eq!(saved(&app), []);
    send(&mut app, Msg::Repository("storefront".to_owned()));
    app.click("schedule-submit");
    app.settle();
    let (_, spec) = saved(&app).remove(0);
    assert!(
        matches!(&spec.target, Target::NewWorkspace { repository, .. } if repository == "storefront")
    );
}

#[test]
fn an_agent_that_is_not_known_yet_is_asked_for() {
    let mut app = start(true, Some(existing("Morning look")));
    app.change(|app| app.screens.dialogs.agents.fetch = Fetch::Loading);
    app.click("schedule-submit");
    app.settle();
    assert_eq!(invalid(&mut app), Some(Invalid::Agent));
    assert!(app.has_text(copy::NO_AGENT_YET));
    assert_eq!(saved(&app), []);
}
