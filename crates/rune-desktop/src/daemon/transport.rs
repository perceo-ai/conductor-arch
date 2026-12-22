//! The wire to an archcar daemon. Two implementations: [`super::live`] over
//! core's `ArchcarClient`, and [`super::fake`] for tests.

use std::sync::mpsc::Receiver;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::identity::DaemonId;

/// Why a daemon call did not produce the answer asked for.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DaemonError {
    /// The daemon could not be reached, or the connection dropped.
    #[error("{0}")]
    Unreachable(String),
    /// The daemon answered, and the answer was a refusal. The message is the
    /// daemon's own and is written for people.
    #[error("{0}")]
    Refused(String),
    /// The daemon answered with a response of the wrong kind: a protocol
    /// mismatch between this build and the daemon.
    #[error("the background service sent an answer this version does not understand")]
    UnexpectedResponse,
}

/// One connection target. `send` is a blocking round trip and `subscribe`
/// opens the event stream; both are called off the UI thread.
pub trait Transport: Send + Sync + 'static {
    /// # Errors
    /// [`DaemonError::Unreachable`] when the round trip fails. A daemon-side
    /// refusal is *not* an error here: it arrives as `ArchcarResponse::Error`
    /// and [`expect_response!`](crate::expect_response) turns it into one.
    fn send(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError>;

    /// # Errors
    /// [`DaemonError::Unreachable`] when the stream cannot be opened.
    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError>;

    /// What to call this daemon in the UI: "This machine" or its address.
    fn label(&self) -> String;

    /// Which daemon this is, for anything remembered per daemon.
    fn id(&self) -> DaemonId;
}

/// Unwrap the one response variant a request is answered with.
///
/// ```ignore
/// let workspaces = expect_response!(
///     transport.send(ArchcarRequest::ListWorkspaces)?,
///     ArchcarResponse::Workspaces { workspaces } => workspaces
/// )?;
/// ```
///
/// A daemon refusal becomes [`DaemonError::Refused`] and any other variant
/// [`DaemonError::UnexpectedResponse`], so call sites never match on `Error`
/// themselves.
#[macro_export]
macro_rules! expect_response {
    ($response:expr, $pattern:pat => $value:expr) => {
        match $response {
            $pattern => ::core::result::Result::Ok($value),
            ::archductor_core::archcar::protocol::ArchcarResponse::Error { message } => {
                ::core::result::Result::Err($crate::daemon::DaemonError::Refused(message))
            }
            _ => ::core::result::Result::Err($crate::daemon::DaemonError::UnexpectedResponse),
        }
    };
}
