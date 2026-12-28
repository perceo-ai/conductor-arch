//! Which model each turn of a Codex chat runs on.
//!
//! Codex is told the model as a turn starts and does not repeat it at the
//! end. The chat's own setting may have moved on by then: it can be changed
//! while the agent works, and then holds for the next turn.

use std::collections::HashMap;

use serde_json::Value;

/// The turns of the chat's own thread that have started and not ended.
#[derive(Debug, Default)]
pub struct CodexTurnModels {
    /// What the last turn asked for was to run on. `None` leaves the choice
    /// to Codex, which does not say what it chose.
    asked: Option<String>,
    running: HashMap<String, Option<String>>,
}

impl CodexTurnModels {
    /// A turn on `model` is being asked for.
    pub fn asked_for(&mut self, model: Option<&str>) {
        self.asked = model.map(str::to_owned);
    }

    /// Follow one message. Returns the model of the turn it ends, if it ends
    /// one of `own_thread` whose model is known.
    pub fn observe(&mut self, message: &Value, own_thread: Option<&str>) -> Option<String> {
        let params = message.get("params")?;
        let text = |path: &str| params.pointer(path).and_then(Value::as_str);
        // A sub-agent's turns are on threads of their own.
        if text("/threadId") != own_thread {
            return None;
        }
        match message.get("method").and_then(Value::as_str)? {
            "turn/started" => {
                let turn = text("/turn/id")?.to_owned();
                self.running.insert(turn, self.asked.clone());
                None
            }
            // Codex went on with another model than it was asked for.
            "model/rerouted" => {
                let turn = self.running.get_mut(text("/turnId")?)?;
                *turn = text("/toModel").map(str::to_owned);
                None
            }
            "turn/completed" => self.running.remove(text("/turn/id")?)?,
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::CodexTurnModels;
    use serde_json::{json, Value};

    fn turn(method: &str, thread: &str, id: &str) -> Value {
        json!({"method": method, "params": {"threadId": thread, "turn": {"id": id}}})
    }

    #[test]
    fn a_turn_keeps_the_model_it_started_on() {
        let mut models = CodexTurnModels::default();
        let see = |models: &mut CodexTurnModels, method: &str, thread: &str, id: &str| {
            models.observe(&turn(method, thread, id), Some("own"))
        };
        models.asked_for(Some("large"));
        assert_eq!(see(&mut models, "turn/started", "own", "1"), None);
        // The next one is asked for before this one has ended.
        models.asked_for(Some("small"));
        see(&mut models, "turn/started", "child", "c");
        assert_eq!(see(&mut models, "turn/completed", "child", "c"), None);
        assert_eq!(
            see(&mut models, "turn/completed", "own", "1").as_deref(),
            Some("large")
        );
        see(&mut models, "turn/started", "own", "2");
        assert_eq!(
            see(&mut models, "turn/completed", "own", "2").as_deref(),
            Some("small")
        );
        models.asked_for(None);
        see(&mut models, "turn/started", "own", "3");
        assert_eq!(see(&mut models, "turn/completed", "own", "3"), None);
        assert_eq!(
            see(&mut models, "turn/completed", "own", "never seen"),
            None
        );
    }

    #[test]
    fn a_turn_codex_moved_to_another_model_names_that_one() {
        let mut models = CodexTurnModels::default();
        models.asked_for(Some("large"));
        models.observe(&turn("turn/started", "own", "1"), Some("own"));
        let moved = json!({"method": "model/rerouted", "params": {
            "threadId": "own", "turnId": "1", "fromModel": "large", "toModel": "small"}});
        models.observe(&moved, Some("own"));
        let ended = models.observe(&turn("turn/completed", "own", "1"), Some("own"));
        assert_eq!(ended.as_deref(), Some("small"));
    }
}
