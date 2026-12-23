//! Keystrokes on their way to a shell, in order.
//!
//! One request per key, none awaited, lets requests overtake each other:
//! typing faster than the round trip arrived transposed. So a terminal has
//! at most one send in flight, and everything typed meanwhile travels
//! together in the next one. That also turns a paste into one request.
//!
//! Keys typed before the shell has started wait here and are sent once it
//! has; the Electron app dropped them.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputQueue {
    waiting: String,
    in_flight: bool,
}

impl InputQueue {
    /// Add bytes to send.
    pub fn push(&mut self, bytes: &str) {
        self.waiting.push_str(bytes);
    }

    /// Take everything waiting, if nothing is in flight. The caller must
    /// send it and call [`Self::sent`] when the daemon answers.
    pub fn take(&mut self) -> Option<String> {
        if self.in_flight || self.waiting.is_empty() {
            return None;
        }
        self.in_flight = true;
        Some(std::mem::take(&mut self.waiting))
    }

    /// The send in flight was answered, well or badly. A failed send is not
    /// retried: the shell is gone, or the next key will reach it.
    pub const fn sent(&mut self) {
        self.in_flight = false;
    }

    /// Forget everything not yet sent: the shell has ended.
    pub fn clear(&mut self) {
        self.waiting.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::InputQueue;

    #[test]
    fn one_send_at_a_time_and_the_rest_travels_together() {
        let mut queue = InputQueue::default();
        queue.push("p");
        assert_eq!(queue.take().as_deref(), Some("p"));
        queue.push("r");
        queue.push("intf");
        assert_eq!(queue.take(), None, "the first send is still in flight");
        queue.sent();
        assert_eq!(queue.take().as_deref(), Some("rintf"));
        queue.sent();
        assert_eq!(queue.take(), None);
    }

    #[test]
    fn clearing_drops_what_was_not_sent() {
        let mut queue = InputQueue::default();
        queue.push("exit\r");
        queue.clear();
        assert_eq!(queue.take(), None);
    }
}
