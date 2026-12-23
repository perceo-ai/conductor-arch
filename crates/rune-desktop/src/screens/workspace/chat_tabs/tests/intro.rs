//! The screen a new chat opens on, and what is picked there.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};
use archductor_core::session_kind::SessionKind;

use super::super::context::{self, PastChat, Source};
use super::{TALKED, WORKSPACE, open, open_in, sent, shown, tab, thread};
use crate::domain::ChatId;
use crate::domain::chat::context::{PickId, markers, preamble};
use crate::strings::chat_tabs as copy;
use crate::testing::Harness;

const BLANK: i64 = 9;

fn threads() -> Vec<archductor_core::archcar::protocol::ArchcarChatThread> {
    vec![thread(TALKED, "Retry queue"), thread(BLANK, "New chat")]
}

fn picked(harness: &Harness) -> Vec<PickId> {
    let context = &harness.state().screens.workspace.chat_tabs.context;
    context.picks(ChatId(BLANK)).iter().map(|pick| pick.id.clone()).collect()
}

#[test]
fn a_new_chat_opens_on_its_branch_and_what_it_can_start_with() {
    for dark in [true, false] {
        let builder = Harness::builder();
        let builder = if dark { builder } else { builder.light() };
        let (mut harness, _) = open_in(builder, threads());
        harness.click(&tab(BLANK));
        assert_eq!(shown(&harness), Some(BLANK));
        let tree = harness.dump_tree("chat-intro");
        assert!(tree.find("chat-intro-9").is_some(), "{:?}", harness.keys());
        let chip = tree.find("intro-chat-7").expect("the past chat's chip");
        assert_eq!(chip.role, "button");
        assert_eq!(chip.name.as_deref(), Some("Retry queue, 6 messages"));
        assert!(harness.has("intro-plan-.context/plans/persist-timer.md"));
        assert!(harness.has("intro-summary-3"));
        assert!(!harness.has("intro-chat-9"), "a chat is not offered to itself");
        harness.assert_accessible();

        harness.click("intro-chat-7");
        harness.click("intro-plan-.context/plans/persist-timer.md");
        harness.click("intro-summary-3");
        assert_eq!(
            picked(&harness),
            [
                PickId::Transcript(TALKED),
                PickId::Plan(".context/plans/persist-timer.md".to_owned()),
                PickId::Summary(3),
            ]
        );
        let tree = harness.tree();
        let chip = tree.find("intro-chat-7").unwrap();
        assert!(
            chip.has_state("pressed") || chip.has_state("checked"),
            "an attached chip says it is on: {:?}",
            chip.states
        );
        harness.assert_accessible();
        let theme = if dark { "dark" } else { "light" };
        assert!(harness.snapshot(&format!("chat-intro-picked-{theme}")).exists());
    }
}

#[test]
fn picks_ride_on_the_next_message_and_come_back_if_it_fails() {
    let (mut harness, _) = open(threads());
    harness.click(&tab(BLANK));
    harness.click("intro-chat-7");
    harness.click("intro-plan-.context/plans/persist-timer.md");

    let mut taken = Vec::new();
    harness.change(|state| taken = context::take(state, ChatId(BLANK)));
    assert!(picked(&harness).is_empty(), "sent with the message");
    let text = preamble(&taken);
    assert!(text.contains("### Chat transcript — Retry queue"), "{text}");
    assert!(text.contains("User: Why does the retry queue stall?"), "{text}");
    assert!(text.contains("### Plan — Persist the retry timer"), "{text}");
    assert_eq!(markers(&taken), "{Retry queue} {Persist the retry timer}");

    harness.change(|state| context::restore(state, ChatId(BLANK), taken));
    assert_eq!(picked(&harness).len(), 2);
}

#[test]
fn pressing_a_picked_chip_takes_it_off() {
    let (mut harness, _) = open(threads());
    harness.click(&tab(BLANK));
    harness.click("intro-summary-3");
    assert_eq!(picked(&harness), [PickId::Summary(3)]);
    harness.click("intro-summary-3");
    assert_eq!(picked(&harness), Vec::<PickId>::new());
}

#[test]
fn a_source_that_cannot_be_read_is_not_attached_and_says_so() {
    let (mut harness, _) = open(threads());
    harness.daemon.respond(|request| match request {
        ArchcarRequest::GetChatTranscript { .. } => {
            Some(archductor_core::archcar::protocol::ArchcarResponse::Error {
                message: "the chat is gone".to_owned(),
            })
        }
        _ => None,
    });
    harness.click(&tab(BLANK));
    harness.click("intro-chat-7");
    assert_eq!(picked(&harness), Vec::<PickId>::new());
    let toasts = harness.state().overlays.toasts.messages().join("|");
    assert!(toasts.contains(copy::ATTACH_FAILED), "{toasts}");
}

#[test]
fn the_sources_are_read_when_a_new_chat_comes_on_screen_and_not_before() {
    let (mut harness, _) = open(threads());
    let listed = |harness: &Harness| {
        sent(harness, |request| {
            matches!(request, ArchcarRequest::ListContextPlans { .. })
        })
    };
    assert_eq!(listed(&harness), 0, "a chat with a conversation has no intro");
    harness.click(&tab(BLANK));
    assert_eq!(listed(&harness), 1);
    harness.click(&tab(TALKED));
    harness.click(&tab(BLANK));
    assert_eq!(listed(&harness), 2, "read again on the way back");
}

/// New-chat intro (WP-30A sweep): a workspace with nothing to attach says
/// so under each heading instead of showing empty lists.
#[test]
fn a_workspace_with_nothing_to_attach_says_so() {
    use archductor_core::archcar::protocol::ArchcarResponse;

    let (daemon, _chats) = super::daemon(vec![thread(BLANK, "New chat")]);
    daemon.respond(|request| match request {
        ArchcarRequest::ListChatTranscripts { workspace, .. } => {
            Some(ArchcarResponse::ChatTranscripts {
                workspace: workspace.clone(),
                transcripts: Vec::new(),
            })
        }
        ArchcarRequest::ListContextPlans { workspace } => Some(ArchcarResponse::ContextPlans {
            workspace: workspace.clone(),
            plans: Vec::new(),
        }),
        ArchcarRequest::ListSummaries { workspace } => Some(ArchcarResponse::Summaries {
            workspace: workspace.clone(),
            summaries: Vec::new(),
        }),
        _ => None,
    });
    let name = crate::testing::fixtures::FIRST_WORKSPACE.to_owned();
    let route = crate::state::Route::Workspace { name };
    let harness = Harness::builder().daemon(daemon).route(route).start();
    assert!(harness.has("chat-intro-9"), "{:?}", harness.keys());
    for said in [copy::NO_PAST_CHATS, copy::NO_PLANS, copy::NO_SUMMARIES] {
        assert!(harness.has_text(said), "missing {said:?} in {:?}", harness.texts());
    }
}

/// Which read of the past chat lands first, and which of the two fails.
#[derive(Clone, Copy)]
enum Race {
    /// The read taken back lands first and fails; the newer one succeeds.
    TakenBackFailsFirst,
    /// The newer read lands first and succeeds; the one taken back fails.
    TakenBackFailsLast,
}

/// Pick the past chat, take it back while its text is on its way, and pick
/// it again: two reads of one source are out at once. Only the newer one's
/// answer counts, whichever order they land in.
fn pick_take_back_and_pick_again(race: Race) -> Harness {
    let (mut harness, _) = open(threads());
    harness.click(&tab(BLANK));
    // The answers are made in the order the reads are let through, and
    // the read taken back is the one that fails.
    let failing = match race {
        Race::TakenBackFailsFirst => 0,
        Race::TakenBackFailsLast => 1,
    };
    let answered = Arc::new(AtomicUsize::new(0));
    harness.daemon.respond(move |request| {
        let ArchcarRequest::GetChatTranscript { .. } = request else {
            return None;
        };
        (answered.fetch_add(1, Ordering::SeqCst) == failing).then(|| ArchcarResponse::Error {
            message: "the chat is busy".to_owned(),
        })
    });
    let past = Source::Chat(PastChat {
        id: TALKED,
        title: "Retry queue".to_owned(),
        agent: SessionKind::new("claude"),
        messages: 6,
        updated_at: "1766400000".to_owned(),
    });
    harness.runtime().update(move |state, _| {
        state.daemon.park();
        for _ in 0..3 {
            context::toggle(state, WORKSPACE, ChatId(BLANK), past.clone());
        }
    });
    let daemon = harness.state().daemon.clone();
    match race {
        // Held back in send order: taken back, then newer.
        Race::TakenBackFailsFirst => assert!(daemon.release_oldest()),
        Race::TakenBackFailsLast => assert!(daemon.release_newest()),
    }
    assert!(daemon.release_oldest());
    while daemon.release_oldest() {}
    harness.settle();
    let reads = sent(&harness, |request| {
        matches!(request, ArchcarRequest::GetChatTranscript { .. })
    });
    assert_eq!(reads, 2, "one read for each pick");
    harness
}

#[test]
fn a_pick_taken_back_and_picked_again_attaches_from_the_newer_read() {
    for race in [Race::TakenBackFailsFirst, Race::TakenBackFailsLast] {
        let harness = pick_take_back_and_pick_again(race);
        assert_eq!(picked(&harness), [PickId::Transcript(TALKED)]);
        let toasts = harness.state().overlays.toasts.messages().join("|");
        assert!(!toasts.contains(copy::ATTACH_FAILED), "{toasts}");
    }
}
