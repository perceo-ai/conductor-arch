//! What this computer's daemon says about reaching it from another device,
//! decoded once: where it listens, and the access token as a [`Secret`].

use archductor_core::archcar::protocol::ArchcarResponse;

use super::super::listen::{ListenAddress, Reach};
use super::super::secret::Secret;
use crate::daemon::DaemonError;
use crate::expect_response;

/// Where the daemon accepts connections, as far as pairing cares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listening {
    /// Not on the network at all.
    Off,
    At(ListenAddress),
    /// The daemon named an address this build cannot read. Holds its text,
    /// which is an address and not a secret.
    Unreadable(String),
}

/// The daemon's answer. `Debug` is safe to print: the token is a [`Secret`].
#[derive(Debug)]
pub struct Access {
    pub listening: Listening,
    pub token: Secret,
    /// The file the token is kept in, on this computer.
    pub token_path: String,
}

/// Whether a phone can be paired, and if not, the one thing in the way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    Ready(ListenAddress),
    /// The service is not listening on the network.
    NotListening,
    /// It listens, but only to this computer.
    ThisComputerOnly,
    /// There is no access token to put in the code.
    NoToken,
    /// The listen address could not be read.
    Unreadable,
}

impl Access {
    /// The response becomes an `Access` here and nowhere else, so the token
    /// is a plain string for exactly one expression.
    ///
    /// # Errors
    /// The daemon's refusal, or [`DaemonError::UnexpectedResponse`] for any
    /// other answer.
    pub fn decode(response: ArchcarResponse) -> Result<Self, DaemonError> {
        expect_response!(
            response,
            ArchcarResponse::RemoteAccess { listen, token, token_path } => Self {
                listening: match listen.as_deref().map(str::trim) {
                    None | Some("") => Listening::Off,
                    Some(text) => ListenAddress::parse(text)
                        .map_or_else(|| Listening::Unreadable(text.to_owned()), Listening::At),
                },
                token: Secret::new(token),
                token_path,
            }
        )
    }

    #[must_use]
    pub fn readiness(&self) -> Readiness {
        match &self.listening {
            Listening::Off => Readiness::NotListening,
            Listening::Unreadable(_) => Readiness::Unreadable,
            Listening::At(address) if address.reach() == Reach::ThisComputer => {
                Readiness::ThisComputerOnly
            }
            Listening::At(_) if self.token.is_empty() => Readiness::NoToken,
            Listening::At(address) => Readiness::Ready(address.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use archductor_core::archcar::protocol::ArchcarResponse;

    use super::{Access, Readiness};

    fn access(listen: Option<&str>, token: &str) -> Access {
        let decoded = Access::decode(ArchcarResponse::RemoteAccess {
            listen: listen.map(str::to_owned),
            token: token.to_owned(),
            token_path: "/state/remote-token".to_owned(),
        });
        decoded.expect("a remote access answer decodes")
    }

    #[test]
    fn readiness_names_the_one_thing_in_the_way() {
        assert_eq!(access(None, "t").readiness(), Readiness::NotListening);
        assert_eq!(access(Some(" "), "t").readiness(), Readiness::NotListening);
        assert_eq!(
            access(Some("127.0.0.1:7420"), "t").readiness(),
            Readiness::ThisComputerOnly
        );
        assert_eq!(access(Some("0.0.0.0:7420"), "").readiness(), Readiness::NoToken);
        assert_eq!(access(Some("nonsense"), "t").readiness(), Readiness::Unreadable);
        assert!(matches!(
            access(Some("0.0.0.0:7420"), "t").readiness(),
            Readiness::Ready(_)
        ));
    }

    #[test]
    fn printing_the_answer_does_not_print_the_token() {
        let printed = format!("{:?}", access(Some("0.0.0.0:7420"), "tok-never-printed"));
        assert!(!printed.contains("tok-never-printed"), "{printed}");
    }
}
