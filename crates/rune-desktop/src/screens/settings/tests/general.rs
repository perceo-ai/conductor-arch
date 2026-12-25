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
    assert!(harness.state().prefs.chat.default_model.is_none());
}

/// Electron's "Agent and model" select: one list of every model, under
/// its agent's name. Picking a model picks its agent with it.
#[test]
fn one_list_picks_the_agent_and_the_model_together() {
    use crate::ui::agent_model_choice_id as choice_id;
    let mut harness = general(daemon(&Files::default()));
    assert!(!harness.has("default-model-trigger"), "there is no second select");
    let first = models::default_model("claude").expect("claude has a default");
    let other = models::models("claude")
        .iter()
        .find(|model| model.id != first.id)
        .expect("claude has a second model");
    harness.click("default-agent-trigger");
    // Every agent's models are in the one list, each under its agent.
    for agent in ["claude", "codex"] {
        for model in models::models(agent) {
            let key = format!("default-agent-option-{}", choice_id(agent, Some(&model.id)));
            assert!(harness.has(&key), "{key} missing from {:?}", harness.keys());
        }
    }
    harness.snapshot("settings-general-agent-and-model-dark");
    // The model an agent starts on by itself is marked, and each agent's
    // models sit under its name.
    assert!(harness.has_text(&crate::strings::composer::default_model(&first.label)));
    assert!(harness.has_text("Codex"), "{:?}", harness.texts());
    harness.assert_accessible();
    harness.click(&format!("default-agent-option-{}", choice_id("claude", Some(&other.id))));
    let choice = harness
        .state()
        .prefs
        .chat
        .default_model
        .clone()
        .expect("a default is remembered");
    assert_eq!(choice.agent, "claude");
    assert_eq!(choice.model, other.id);
}
