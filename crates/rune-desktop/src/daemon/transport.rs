//! The wire to an archcar daemon. Two implementations: [`super::live`] over
//! core's `ArchcarClient`, and [`super::fake`] for tests.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use archductor_core::archcar::protocol::{ArchcarEvent, ArchcarRequest, ArchcarResponse};

use super::directory::Directory;
use super::error::{DaemonError, refusal};
use super::identity::DaemonId;
use super::machines::Machine;

/// One connection target. `send` is a blocking round trip and `subscribe`
/// opens the event stream; both are called off the UI thread.
pub trait Transport: Send + Sync + 'static {
    /// One raw round trip. Implement this; call [`Transport::send`].
    ///
    /// # Errors
    /// When no reply arrived or it could not be decoded. A refusal is still
    /// `Ok` here, as the wire sends it: a reply of type `error`.
    fn exchange(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError>;

    /// Send one request. This is the one place the wire's "failure as a
    /// successful reply" becomes an `Err`, so no caller can forget to check.
    ///
    /// # Errors
    /// [`DaemonError::Refused`] when the daemon turned the request down, and
    /// whatever [`Transport::exchange`] failed with otherwise.
    fn send(&self, request: ArchcarRequest) -> Result<ArchcarResponse, DaemonError> {
        match self.exchange(request)? {
            ArchcarResponse::Error { message } => Err(refusal(message)),
            response => Ok(response),
        }
    }

    /// Open the event stream. It has no replay: after a gap, re-read.
    ///
    /// # Errors
    /// When the stream cannot be opened.
    fn subscribe(&self) -> Result<Receiver<ArchcarEvent>, DaemonError>;

    /// Which daemon a call made now would reach. Read fresh each time: the
    /// CLI can change the selection under a running app.
    fn identity(&self) -> DaemonId;

    /// What to call that daemon in the UI: "This computer" or its saved name.
    fn label(&self) -> String;

    /// The machines saved on this computer, without their tokens: what the
    /// machine switcher lists beside this computer. A wire that keeps no
    /// list has none.
    ///
    /// # Errors
    /// [`DaemonError::Storage`] when the saved list cannot be read.
    fn machines(&self) -> Result<Vec<Machine>, DaemonError> {
        Ok(Vec::new())
    }

    /// A wire that always reaches `daemon`, whatever is selected later. For
    /// work that spans two machines, or must not follow a switch.
    ///
    /// # Errors
    /// [`DaemonError::UnknownMachine`] when `daemon` is not saved any more.
    fn pinned(&self, daemon: &DaemonId) -> Result<Arc<dyn Transport>, DaemonError>;

    /// Make `daemon` the selected one, for this app and for the CLI. The
    /// target must answer first; if it does not, nothing changes.
    ///
    /// # Errors
    /// [`DaemonError::Pinned`] under an environment pin, and the target's
    /// own failure when it does not answer.
    fn select(&self, daemon: &DaemonId) -> Result<(), DaemonError>;

    /// The saved machines this wire chooses among.
    fn directory(&self) -> &dyn Directory;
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
/// Any other variant is [`DaemonError::UnexpectedResponse`]. Refusals never
/// get this far: [`Transport::send`] has already made them errors.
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
