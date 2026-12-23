//! Something a panel reads from the daemon, and how the read stands.

/// A value on its way, here, or not coming.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Fetch<T> {
    /// Nothing has arrived yet.
    #[default]
    Loading,
    Ready(T),
    /// The first read failed. Holds the reason, written for people.
    Failed(String),
}

impl<T> Fetch<T> {
    #[must_use]
    pub const fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            Self::Loading | Self::Failed(_) => None,
        }
    }

    /// Take the answer to a read. A failed re-read keeps what is already
    /// on screen: stale and visible beats blank.
    pub fn settle(&mut self, result: Result<T, String>) {
        match result {
            Ok(value) => *self = Self::Ready(value),
            Err(reason) => {
                if self.ready().is_none() {
                    *self = Self::Failed(reason);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Fetch;

    #[test]
    fn a_failed_reread_keeps_what_was_there() {
        let mut fetch = Fetch::Loading;
        fetch.settle(Err("offline".to_owned()));
        assert_eq!(fetch, Fetch::Failed("offline".to_owned()));
        fetch.settle(Ok(1));
        fetch.settle(Err("offline".to_owned()));
        assert_eq!(fetch, Fetch::Ready(1));
    }
}
