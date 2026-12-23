//! The General section's agent and model rows against machines that have
//! agents, have none, or cannot say.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use archductor_core::archcar::protocol::{ArchcarRequest, ArchcarResponse};

use super::fake::{Files, daemon, provider};
use crate::domain::models;
use crate::state::Route;
use crate::strings::settings::general as copy;
use crate::testing::{FakeDaemon, Harness};

fn general(daemon: FakeDaemon) -> Harness {
    Harness::builder().route(Route::Settings).daemon(daemon).start()
}

fn says(harness: &Harness, text: &str) -> bool {
    harness.texts().iter().any(|have| have.contains(text))
}

#[test]
fn agents_that_cannot_be_read_say_so_and_reading_again_offers_them() {
    let daemon = daemon(&Files::default());
    let broken = Arc::new(AtomicBool::new(true));
    let answers = Arc::clone(&broken);
    // An answer of the wrong kind, as a daemon of another version gives.
    daemon.respond(move |request| {
        (matches!(request, ArchcarRequest::ListAgentProviders) && answers.load(Ordering::SeqCst))
            .then_some(ArchcarResponse::WorkspaceLifecycleRecovery {
                recovered: 0,
                reconciled_processes: 0,
            })
    });
    let mut harness = general(daemon);
    assert!(says(&harness, copy::AGENTS_FAILED), "{:?}", harness.texts());
    assert!(harness.has("agents-retry"));
    assert!(!harness.has("default-agent-trigger"), "nothing to choose from");
    harness.snapshot("settings-general-agents-failed-dark");
    harness.assert_accessible();

    broken.store(false, Ordering::SeqCst);
    harness.click("agents-retry");
    assert!(!says(&harness, copy::AGENTS_FAILED));
    assert!(harness.has("default-agent-trigger"));
}

#[test]
fn a_machine_with_no_agent_to_launch_says_so_and_offers_no_choice() {
    let daemon = daemon(&Files::default());
    let mut missing = provider("claude", "Claude");
    missing.launchable = false;
    daemon.respond(move |request| {
        matches!(request, ArchcarRequest::ListAgentProviders).then(|| {
            ArchcarResponse::AgentProviders {
                providers: vec![missing.clone()],
            }
        })
    });
    let harness = general(daemon);
    assert!(says(&harness, copy::NO_AGENTS), "{:?}", harness.texts());
    assert!(!harness.has("default-agent-trigger"));
    assert!(!harness.has("default-model-trigger"));
    assert!(harness.state().prefs.chat.default_model.is_none());
}

#[test]
fn choosing_a_model_keeps_the_agent_and_changes_only_the_model() {
    let mut harness = general(daemon(&Files::default()));
    assert!(!harness.has("default-model-trigger"), "no model before an agent");
    harness.click("default-agent-trigger");
    harness.click("default-agent-option-codex");
    let first = models::default_model("codex").expect("codex has a default");
    assert_eq!(
        harness.state().prefs.chat.default_model.as_ref().map(|choice| choice.model.as_str()),
        Some(first.id.as_str()),
        "the agent's own default to start with"
    );
    let other = models::models("codex")
        .iter()
        .find(|model| model.id != first.id)
        .expect("codex has a second model");
    harness.click("default-model-trigger");
    harness.click(&format!("default-model-option-{}", other.id));
    let choice = harness
        .state()
        .prefs
        .chat
        .default_model
        .clone()
        .expect("a default is remembered");
    assert_eq!(choice.agent, "codex");
    assert_eq!(choice.model, other.id);
}
