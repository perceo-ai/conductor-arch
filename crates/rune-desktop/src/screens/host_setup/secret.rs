//! A credential the app holds: a machine's access token.
//!
//! Whoever has the token can drive every workspace on that machine, so it
//! must not reach a log line, a test snapshot or a screen reader by accident.
//! The type makes that hard to get wrong: it has no `Display`, no `Clone` and
//! no serde, and its `Debug` prints a placeholder. The value leaves through
//! [`Secret::expose`] only, and each caller of that is a deliberate exit:
//! the clipboard, the pairing code, and the token a person asked to see.

use std::fmt;

/// See the module documentation.
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub const fn new(value: String) -> Self {
        Self(value)
    }

    /// Whether there is no token at all, which the daemon reports as an
    /// empty string.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.trim().is_empty()
    }

    /// The value. Call this only where the secret is meant to leave.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(hidden)")
    }
}

impl Drop for Secret {
    /// Overwrite the value before the memory is handed back, so it does not
    /// sit in a freed allocation.
    fn drop(&mut self) {
        let length = self.0.len();
        self.0.clear();
        self.0.extend(std::iter::repeat_n('\0', length));
    }
}

#[cfg(test)]
mod tests {
    use super::Secret;

    #[test]
    fn debug_never_prints_the_value() {
        let secret = Secret::new("tok-4f1c9a".to_owned());
        let printed = format!("{secret:?} {:?}", Some(&secret));
        assert!(!printed.contains("tok-4f1c9a"), "{printed}");
        assert_eq!(secret.expose(), "tok-4f1c9a");
    }

    #[test]
    fn a_blank_token_is_no_token() {
        assert!(Secret::new(String::new()).is_empty());
        assert!(Secret::new("  ".to_owned()).is_empty());
        assert!(!Secret::new("t".to_owned()).is_empty());
    }
}
