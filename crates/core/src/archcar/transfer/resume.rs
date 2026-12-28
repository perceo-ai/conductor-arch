//! Step 4 of a move: start a session on the target and hand it the
//! conversation.

use std::thread;
use std::time::Instant;

use crate::archcar::protocol::{
    ArchcarChatTranscriptMessage, ArchcarInputKind, ArchcarRequest, ArchcarResponse,
};
use crate::session_kind::SessionKind;
use crate::workspace::{ChatMessageRecord, FORKED_MESSAGE_SOURCE};

use super::{session_is_terminal, Endpoint, Event, Observer, Pace, Result, TransferError};

/// Opens the message a move hands its resumed session, and so doubles as the
/// marker that a chat has already been handed over. The builder and the
/// check both key off it, so they cannot drift apart.
pub const PREAMBLE_PREFIX: &str = "This conversation moved from daemon ";

/// What the resumed session is told, apart from which chat it is.
#[derive(Clone, Copy)]
pub(super) struct Handover<'a> {
    pub target: &'a Endpoint<'a>,
    pub from_label: &'a str,
    /// The workspace's name on the target.
    pub workspace: &'a str,
    pub transcript: &'a [ArchcarChatTranscriptMessage],
    pub commit: Option<&'a str>,
    pub pace: Pace,
}

/// Whether `message` is a handover a session on this daemon actually took.
///
/// Seeded rows are excluded: an import copies a carried transcript verbatim,
/// so a workspace moved A→B arrives at C with B's handover already in its
/// seeded history. Leaving those out is what keeps the second hop of a chain
/// from being skipped as "already resumed", which would archive B having
/// never started a session on C.
pub(super) fn is_handover(message: &ChatMessageRecord) -> bool {
    message.role == "user"
        && message.source != FORKED_MESSAGE_SOURCE
        && message.content.starts_with(PREAMBLE_PREFIX)
}

/// Whether a handover was *delivered to a session on this daemon* for this
/// chat.
///
/// One predicate, asked twice: before resuming (has an earlier attempt
/// already handed over?) and after queueing (did the provider actually take
/// it?). It is not queue emptiness: a queued input leaves the queue *before*
/// the session writes the line, and a failed write puts it back, so an empty
/// queue means "claimed", not "delivered", and archiving the source on it
/// can retire work the target never received. The message row is the real
/// signal: the session appends it only once the write succeeded.
fn delivered(target: &Endpoint<'_>, thread_id: i64) -> Result<bool> {
    match target.ask(ArchcarRequest::GetChatSnapshot {
        thread_id,
        include_provider_events: Some(false),
    })? {
        ArchcarResponse::ChatSnapshot { snapshot } => Ok(snapshot.messages.iter().any(is_handover)),
        ArchcarResponse::Error { message } => Err(target.refused(message)),
        other => Err(TransferError::unexpected(
            "reading the target's chat",
            &other,
        )),
    }
}

/// Whether the target's chat still has a session that could take a message.
enum Liveness {
    Live,
    /// Registered and finished: failed its handshake, exited, or was killed.
    Gone,
    /// No session registered for this chat right now.
    Unknown,
}

fn liveness(target: &Endpoint<'_>, thread_id: i64) -> Result<Liveness> {
    match target.ask(ArchcarRequest::GetChatSnapshot {
        thread_id,
        include_provider_events: Some(false),
    })? {
        ArchcarResponse::ChatSnapshot { snapshot } => Ok(match snapshot.live_session {
            Some(live) if session_is_terminal(&live.status, live.runtime_state) => Liveness::Gone,
            Some(_) => Liveness::Live,
            None => Liveness::Unknown,
        }),
        ArchcarResponse::Error { message } => Err(target.refused(message)),
        other => Err(TransferError::unexpected(
            "reading the target's session",
            &other,
        )),
    }
}

/// The one message the resumed session is handed.
///
/// The transcript itself is already seeded on the target and replayed to the
/// agent on its first turn, so this only has to say what moved and what to
/// do next. Which of the two forms it takes is decided by the transcript's
/// last message, not by whether the agent happened to be mid-turn: a
/// transcript ending on the user has a pending ask, which is replayed
/// verbatim under the preamble, and one ending on the agent (or an empty
/// one) has nothing to replay and gets a fixed continuation prompt instead.
/// Keying off the role keeps it deterministic: the same transcript always
/// produces the same message, whatever stopped the source.
#[must_use]
pub fn resume_message(
    transcript: &[ArchcarChatTranscriptMessage],
    from_label: &str,
    to_label: &str,
    commit: Option<&str>,
) -> String {
    let branch_state = match commit {
        Some(sha) if !sha.trim().is_empty() => {
            format!("the branch is at {}", &sha[..sha.len().min(12)])
        }
        _ => "the branch has been pushed".to_owned(),
    };
    let preamble = format!("{PREAMBLE_PREFIX}{from_label} to {to_label}; {branch_state}.");
    match transcript.last() {
        Some(last) if last.role == "user" => format!(
            "{preamble} Continue from where the transcript leaves off — do not redo completed \
             work.\n\n{}",
            last.content.trim()
        ),
        _ => format!(
            "{preamble} Pick up where you left off and continue the work — do not redo anything \
             already done."
        ),
    }
}

/// Start a session on the target and hand it the conversation.
///
/// Session first, then the message, which is the order the desktop and the
/// background-task path already use: the queue drains into a session that is
/// coming up. The message is queued rather than sent straight at the session
/// so a target still finishing its handshake does not drop it, and verbatim
/// because the preamble must reach the agent as written.
///
/// Returns only once the message actually reached the provider. Archiving
/// the source depends on that: a target that never took the message must not
/// cost anyone the source workspace.
pub(super) fn on_target(
    handover: &Handover<'_>,
    thread_id: i64,
    provider: &str,
    observe: Observer<'_>,
) -> Result<()> {
    let Handover {
        target,
        from_label,
        workspace,
        transcript,
        commit,
        pace,
    } = *handover;
    if delivered(target, thread_id)? {
        observe(Event::AlreadyHandedOver {
            workspace: workspace.to_owned(),
            machine: target.label.clone(),
        });
        return Ok(());
    }
    let kind = SessionKind::new(provider);
    if kind.is_shell() {
        return Err(TransferError::NothingToResume {
            workspace: workspace.to_owned(),
            provider: provider.to_owned(),
            machine: target.label.clone(),
        });
    }
    observe(Event::StartingSession {
        provider: provider.to_owned(),
        workspace: workspace.to_owned(),
        machine: target.label.clone(),
    });
    match target.ask(ArchcarRequest::EnsureChatThreadSession {
        workspace: workspace.to_owned(),
        thread_id,
        kind,
        harness: None,
    })? {
        // Queued is as good as spawned here: the daemon owns the spawn, and
        // the queued message below only drains once a session is up.
        ArchcarResponse::SessionSpawned { .. } | ArchcarResponse::SessionSpawnQueued { .. } => {}
        ArchcarResponse::Error { message } => {
            return Err(TransferError::SessionNotStarted {
                workspace: workspace.to_owned(),
                machine: target.label.clone(),
                message,
            })
        }
        other => return Err(TransferError::unexpected("starting the session", &other)),
    }

    let message = resume_message(transcript, from_label, &target.label, commit);
    match target.ask(ArchcarRequest::QueueChatInput {
        thread_id,
        input: crate::message_sender::Sender::Automatic.mark(&message),
        visible_input: Some(message),
        kind: ArchcarInputKind::User,
        session_kind: kind,
        verbatim: true,
        from_agent: false,
    })? {
        ArchcarResponse::QueuedChatInput { .. } => {}
        ArchcarResponse::Error { message } => {
            return Err(TransferError::HandoverRefused {
                workspace: workspace.to_owned(),
                machine: target.label.clone(),
                message,
            })
        }
        other => {
            return Err(TransferError::unexpected(
                "handing over the conversation",
                &other,
            ))
        }
    }

    // Wait for the message row, and give up early when the session that was
    // supposed to take it has died: a provider that fails its handshake
    // would otherwise cost the full wait for an answer already known.
    let deadline = Instant::now() + pace.patience;
    let mut session_seen_live = false;
    while !delivered(target, thread_id)? {
        let ended = |vanished| TransferError::SessionEnded {
            workspace: workspace.to_owned(),
            machine: target.label.clone(),
            vanished,
        };
        match liveness(target, thread_id)? {
            Liveness::Live => session_seen_live = true,
            Liveness::Gone => return Err(ended(false)),
            // Not registered yet. Only "gone" once it has been seen running,
            // because a spawn still in flight looks the same from here.
            Liveness::Unknown if session_seen_live => return Err(ended(true)),
            Liveness::Unknown => {}
        }
        if Instant::now() >= deadline {
            return Err(TransferError::HandoverTimedOut {
                workspace: workspace.to_owned(),
                machine: target.label.clone(),
                seconds: pace.patience.as_secs(),
            });
        }
        thread::sleep(pace.poll);
    }
    observe(Event::HandedOver {
        machine: target.label.clone(),
    });
    Ok(())
}
