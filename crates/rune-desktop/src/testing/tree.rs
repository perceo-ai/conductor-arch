//! The element tree as assistive technology sees it, typed.

use rune::rune_json::Value;

/// One element: what it is, what it is called, and what can be done to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Node {
    pub role: String,
    /// The `.key(..)` the view gave it, when it has one.
    pub key: Option<String>,
    /// What a screen reader says.
    pub name: Option<String>,
    pub description: Option<String>,
    pub value: Option<String>,
    /// How deep a tree item sits: 1 for the top of the tree.
    pub level: Option<u64>,
    /// `selected`, `disabled`, `expanded`, `focused`...
    pub states: Vec<String>,
    /// `click`, `focus`, `expand`...
    pub actions: Vec<String>,
    /// `[x, y, width, height]` in window points.
    pub bounds: [f32; 4],
    pub children: Vec<Node>,
}

impl Node {
    pub(super) fn from_json(value: &Value) -> Self {
        let text = |field: &str| value.get(field).and_then(Value::as_str).map(str::to_owned);
        let list = |field: &str| -> Vec<String> {
            value
                .get(field)
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        let mut bounds = [0.0; 4];
        if let Some(numbers) = value.get("bounds").and_then(Value::as_array) {
            for (slot, number) in bounds.iter_mut().zip(numbers) {
                #[allow(clippy::cast_possible_truncation)]
                let number = number.as_f64().unwrap_or_default() as f32;
                *slot = number;
            }
        }
        Self {
            role: text("role").unwrap_or_default(),
            key: text("key"),
            name: text("name"),
            description: text("description"),
            value: text("value"),
            level: value.get("level").and_then(Value::as_u64),
            states: list("states"),
            actions: list("actions"),
            bounds,
            children: value
                .get("children")
                .and_then(Value::as_array)
                .map(|children| children.iter().map(Self::from_json).collect())
                .unwrap_or_default(),
        }
    }

    /// This node and everything under it, depth first.
    pub fn walk(&self) -> impl Iterator<Item = &Self> {
        let mut pending = vec![self];
        std::iter::from_fn(move || {
            let node = pending.pop()?;
            pending.extend(node.children.iter().rev());
            Some(node)
        })
    }

    /// The node with this key.
    #[must_use]
    pub fn find(&self, key: &str) -> Option<&Self> {
        self.walk().find(|node| node.key.as_deref() == Some(key))
    }

    /// The first node with this role and name.
    #[must_use]
    pub fn find_role(&self, role: &str, name: &str) -> Option<&Self> {
        self.walk()
            .find(|node| node.role == role && node.name.as_deref() == Some(name))
    }

    #[must_use]
    pub fn has_state(&self, state: &str) -> bool {
        self.states.iter().any(|have| have == state)
    }

    #[must_use]
    pub fn can(&self, action: &str) -> bool {
        self.actions.iter().any(|have| have == action)
    }

    /// Every accessible name under this node, in reading order.
    #[must_use]
    pub fn names(&self) -> Vec<&str> {
        self.walk()
            .filter_map(|node| node.name.as_deref())
            .collect()
    }
}
