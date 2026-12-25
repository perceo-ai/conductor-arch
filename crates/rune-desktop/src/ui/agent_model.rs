//! The one way an agent is picked: a single list of every model, grouped
//! under the agent that runs it, as Electron's "Agent and model" select
//! was. Picking a model picks its agent, so there is never an agent picked
//! first and a model second.

use rune::El;

use super::{Select, SelectLook, Ui};
use crate::domain::models;
use crate::state::AppState;
use crate::strings::composer as copy;

/// Between an agent's key and a model's id in a choice's id. No agent key
/// has one, and only the first is read.
const SEPARATOR: char = ':';

/// The id of the choice for `model` of `agent`; the choice's element is
/// `<key>-option-<id>`.
#[must_use]
pub fn choice_id(agent: &str, model: Option<&str>) -> String {
    match model {
        Some(model) => format!("{agent}{SEPARATOR}{model}"),
        None => agent.to_owned(),
    }
}

fn parse(id: &str) -> (&str, Option<&str>) {
    match id.split_once(SEPARATOR) {
        Some((agent, model)) => (agent, Some(model)),
        None => (id, None),
    }
}

/// What the closed picker says: `Claude · Fable 5.1`, or the agent alone
/// when it has no choice of model.
#[must_use]
pub fn chosen_label(agent_name: &str, agent: &str, model: Option<&str>) -> String {
    match model {
        Some(model) => copy::agent_model(agent_name, &models::label(agent, model)),
        None => agent_name.to_owned(),
    }
}

/// Every model of every agent, in one list.
pub struct AgentModelSelect {
    key: String,
    label: String,
    /// Each agent's key and name, in the order the machine lists them.
    agents: Vec<(String, String)>,
    current: Option<(String, Option<String>)>,
    placeholder: Option<String>,
    look: SelectLook,
}

impl AgentModelSelect {
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            label: copy::AGENT_AND_MODEL.to_owned(),
            agents: Vec::new(),
            current: None,
            placeholder: None,
            look: SelectLook::Field,
        }
    }

    /// What a screen reader calls the control, when a row or field names
    /// it more exactly than "Agent and model".
    #[must_use]
    pub fn label(mut self, label: &str) -> Self {
        label.clone_into(&mut self.label);
        self
    }

    #[must_use]
    pub fn agents<'a>(mut self, agents: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        self.agents.extend(
            agents
                .into_iter()
                .map(|(key, name)| (key.to_owned(), name.to_owned())),
        );
        self
    }

    /// The agent and model picked now.
    #[must_use]
    pub fn current(mut self, agent: &str, model: Option<&str>) -> Self {
        self.current = Some((agent.to_owned(), model.map(str::to_owned)));
        self
    }

    /// What the button says when nothing is picked.
    #[must_use]
    pub fn placeholder(mut self, text: &str) -> Self {
        self.placeholder = Some(text.to_owned());
        self
    }

    #[must_use]
    pub const fn look(mut self, look: SelectLook) -> Self {
        self.look = look;
        self
    }

    /// `on_choose` gets the agent's key and the model's id; the model is
    /// `None` for an agent with no choice of model.
    pub fn build(
        self,
        app: &AppState,
        ui: &mut Ui,
        on_choose: impl Fn(&mut AppState, &str, Option<&str>) + Clone + 'static,
    ) -> El {
        let mut select = Select::new(&self.key, &self.label).look(self.look);
        for (agent, name) in &self.agents {
            let offered = models::models(agent);
            if offered.is_empty() {
                select = select.grouped_choice(&choice_id(agent, None), copy::ONLY_MODEL, name);
                continue;
            }
            let default = models::default_model(agent).map(|model| model.id.as_str());
            for model in offered {
                // The model the agent starts on when nobody picks is marked.
                let label = if default == Some(model.id.as_str()) {
                    copy::default_model(&model.label)
                } else {
                    model.label.clone()
                };
                select = select.grouped_choice(&choice_id(agent, Some(&model.id)), &label, name);
            }
            // A picked model newer than this build is still what is picked,
            // so it is listed with its agent rather than shown as nothing.
            if let Some((picked, Some(model))) = &self.current
                && picked == agent
                && !offered.iter().any(|known| known.id == *model)
            {
                select = select.grouped_choice(
                    &choice_id(agent, Some(model)),
                    &models::label(agent, model),
                    name,
                );
            }
        }
        if let Some((agent, model)) = &self.current {
            let name = self
                .agents
                .iter()
                .find(|(key, _)| key == agent)
                .map_or(agent.as_str(), |(_, name)| name.as_str());
            select = select
                .current(Some(&choice_id(agent, model.as_deref())))
                .current_label(&chosen_label(name, agent, model.as_deref()));
        }
        if let Some(placeholder) = &self.placeholder {
            select = select.placeholder(placeholder);
        }
        select.build(app, ui, move |app, id| {
            let (agent, model) = parse(id);
            on_choose(app, agent, model);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{choice_id, parse};

    #[test]
    fn a_choice_id_reads_back_as_its_agent_and_model() {
        assert_eq!(
            parse(&choice_id("claude", Some("claude-opus-6[1m]"))),
            ("claude", Some("claude-opus-6[1m]"))
        );
        // A model id may hold the separator; only the first one splits.
        assert_eq!(
            parse(&choice_id("local", Some("llama:70b"))),
            ("local", Some("llama:70b"))
        );
        assert_eq!(parse(&choice_id("shell", None)), ("shell", None));
    }
}
