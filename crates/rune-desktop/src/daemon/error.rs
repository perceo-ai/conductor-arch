//! Why a daemon call failed, as a type. Screens branch on the variant and
//! show `to_string()`, which is always a sentence from `strings.rs`.
//!
//! Core reports failures as `anyhow` chains written for logs. [`classify`]
//! is the one place those become typed; nothing downstream reads the text.

use archductor_core::archcar::client::{ArchcarEndpoint, ArchcarEndpointUnresponsive};

use crate::strings::connection as copy;

/// Why a daemon call did not produce the answer asked for.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DaemonError {
    /// Nothing answered. Holds the technical detail, for the log only.
    #[error("{}", copy::NOT_ANSWERING)]
    Unreachable(String),
    /// No answer within the request bound.
    #[error("{}", copy::TIMED_OUT)]
    TimedOut,
    /// Something is listening but would not serve the request in time.
    #[error("{}", copy::BUSY)]
    Busy,
    /// A service manager owns this computer's daemon and it is not up.
    #[error("{}", copy::SERVICE_NOT_STARTED)]
    ServiceNotStarted,
    /// The daemon answered, and the answer was a refusal. The message is the
    /// daemon's own.
    #[error("{0}")]
    Refused(String),
    /// The machine rejected the access token.
    #[error("{}", copy::WRONG_TOKEN)]
    NotAuthorized,
    /// An answer this build cannot decode: the daemon is newer or older.
    #[error("{}", copy::NOT_UNDERSTOOD)]
    UnexpectedResponse,
    /// The daemon took the request and hung up without a word, or said it does
    /// not know it. That is how one older than this app treats a new request.
    #[error("{}", copy::NOT_KNOWN)]
    NotKnown,
    /// The SSH connection failed.
    #[error("{0}")]
    Ssh(SshFailure),
    /// The app switched to another machine while this was in flight. The
    /// answer, if any, was about the old one and has been dropped.
    #[error("{}", copy::SWITCHED)]
    Superseded,
    /// The environment pins the app to one machine.
    #[error("{}", copy::PINNED)]
    Pinned,
    /// No saved machine has this id any more.
    #[error("{}", copy::UNKNOWN_MACHINE)]
    UnknownMachine,
    /// What the person typed cannot be used. Holds the sentence that says
    /// what to enter instead.
    #[error("{0}")]
    Invalid(&'static str),
    /// The saved-machines file could not be read or written. Holds the
    /// technical detail, for the log only.
    #[error("{}", copy::MACHINES_NOT_SAVED)]
    Storage(String),
}

impl DaemonError {
    /// Whether the connection itself is down, as opposed to one request
    /// having been turned away.
    #[must_use]
    pub const fn is_outage(&self) -> bool {
        matches!(
            self,
            Self::Unreachable(_)
                | Self::TimedOut
                | Self::Busy
                | Self::ServiceNotStarted
                | Self::NotAuthorized
                | Self::NotKnown
                | Self::Ssh(_)
        )
    }
}

/// What went wrong with `ssh`, which reports only through its stderr text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SshFailure {
    #[error("{}", copy::SSH_UNKNOWN_HOST)]
    UnknownHost,
    #[error("{}", copy::SSH_KEY_REFUSED)]
    KeyRefused,
    #[error("{}", copy::SSH_PROGRAM_MISSING)]
    ProgramMissing,
    #[error("{}", copy::SSH_NOT_INSTALLED)]
    NotInstalled,
    #[error("{}", copy::SSH_FAILED)]
    Other,
}

impl SshFailure {
    /// The one place ssh's own wording is read. It has no exit codes that
    /// tell these apart, so the text is all there is.
    fn from_text(text: &str) -> Self {
        if text.contains("Host key verification failed") {
            Self::UnknownHost
        } else if text.contains("Permission denied") {
            Self::KeyRefused
        } else if text.contains("command not found") || text.contains("No such file or directory") {
            Self::ProgramMissing
        } else if text.contains("is the OpenSSH client installed") {
            Self::NotInstalled
        } else {
            Self::Other
        }
    }
}

/// What core's refusal line says when the token is wrong. Core keeps it
/// private; it is matched whole, here only.
const AUTH_REFUSAL: &str = "archcar authentication failed";

/// What core's client says when the daemon closed without an answer, and how
/// serde begins when a request is not one it knows. The rest of that sentence
/// names every request there is.
const NO_ANSWER: &str = "empty response from archcar sidecar";
const UNKNOWN_REQUEST: &str = "unknown variant `";

/// Turn a refusal the daemon sent as a normal reply into an error.
pub(super) fn refusal(message: String) -> DaemonError {
    if message == AUTH_REFUSAL {
        DaemonError::NotAuthorized
    } else if message.contains(UNKNOWN_REQUEST) {
        DaemonError::NotKnown
    } else {
        DaemonError::Refused(message)
    }
}

/// Turn a failure from core's client into a typed error. `endpoint` is where
/// the call was going and `service_owned` whether a service manager is
/// responsible for the daemon there.
pub(super) fn classify(
    error: &anyhow::Error,
    endpoint: &ArchcarEndpoint,
    service_owned: bool,
) -> DaemonError {
    let detail = format!("{error:#}");
    let hung_up = error.chain().any(|cause| cause.to_string() == NO_ANSWER);
    if matches!(endpoint, ArchcarEndpoint::Ssh(_)) && !hung_up {
        return DaemonError::Ssh(SshFailure::from_text(&detail));
    }
    if error
        .downcast_ref::<ArchcarEndpointUnresponsive>()
        .is_some()
    {
        return DaemonError::Busy;
    }
    if error.chain().any(is_timeout) {
        return DaemonError::TimedOut;
    }
    if error.chain().any(is_undecodable) {
        return DaemonError::UnexpectedResponse;
    }
    if hung_up {
        return DaemonError::NotKnown;
    }
    if service_owned {
        return DaemonError::ServiceNotStarted;
    }
    DaemonError::Unreachable(detail)
}

fn is_timeout(cause: &(dyn std::error::Error + 'static)) -> bool {
    cause.downcast_ref::<std::io::Error>().is_some_and(|error| {
        matches!(
            error.kind(),
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
        )
    })
}

/// A reply that arrived whole and is not a response this build knows. A
/// reply cut short is a dropped connection instead.
fn is_undecodable(cause: &(dyn std::error::Error + 'static)) -> bool {
    cause
        .downcast_ref::<serde_json::Error>()
        .is_some_and(|error| error.is_data() || error.is_syntax())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use archductor_core::archcar::remote::parse_ssh_address;

    use super::*;

    fn local() -> ArchcarEndpoint {
        ArchcarEndpoint::Local(PathBuf::from("/tmp/archductor-test.sock"))
    }

    fn ssh() -> ArchcarEndpoint {
        ArchcarEndpoint::Ssh(parse_ssh_address("ssh://devbox").unwrap().unwrap())
    }

    #[test]
    fn a_wrong_token_is_its_own_error_and_other_refusals_keep_their_message() {
        assert_eq!(refusal(AUTH_REFUSAL.to_owned()), DaemonError::NotAuthorized);
        assert_eq!(
            refusal("no workspace named x".to_owned()),
            DaemonError::Refused("no workspace named x".to_owned())
        );
    }

    #[test]
    fn a_service_that_does_not_know_a_request_may_need_an_update() {
        // What an older service does: it hangs up, whoever keeps it running.
        for owned in [true, false] {
            let hung_up = anyhow::anyhow!("empty response from archcar sidecar");
            assert_eq!(classify(&hung_up, &local(), owned), DaemonError::NotKnown);
            assert_eq!(classify(&hung_up, &ssh(), owned), DaemonError::NotKnown);
        }
        let listed = "unknown variant `search_workspace_text`, expected one of `ping`, `subscribe`";
        assert_eq!(refusal(listed.to_owned()), DaemonError::NotKnown);
        let shown = DaemonError::NotKnown.to_string();
        assert!(
            shown.contains("Update") && !shown.contains("ping"),
            "{shown}"
        );
    }

    #[test]
    fn a_socket_timeout_is_timed_out() {
        let error = anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::TimedOut))
            .context("read archcar sidecar response");
        assert_eq!(classify(&error, &local(), false), DaemonError::TimedOut);
    }

    #[test]
    fn an_unknown_reply_type_is_not_understood_but_a_cut_off_reply_is_an_outage() {
        let unknown = serde_json::from_str::<archductor_core::archcar::protocol::ArchcarResponse>(
            r#"{"type":"from_a_newer_daemon"}"#,
        )
        .unwrap_err();
        assert_eq!(
            classify(&unknown.into(), &local(), false),
            DaemonError::UnexpectedResponse
        );
        let cut = serde_json::from_str::<archductor_core::archcar::protocol::ArchcarResponse>(
            r#"{"type":"work"#,
        )
        .unwrap_err();
        assert!(matches!(
            classify(&cut.into(), &local(), false),
            DaemonError::Unreachable(_)
        ));
    }

    #[test]
    fn a_dead_local_endpoint_depends_on_who_owns_it() {
        let refused =
            || anyhow::Error::new(std::io::Error::from(std::io::ErrorKind::ConnectionRefused));
        assert!(matches!(
            classify(&refused(), &local(), false),
            DaemonError::Unreachable(_)
        ));
        assert_eq!(
            classify(&refused(), &local(), true),
            DaemonError::ServiceNotStarted
        );
    }

    #[test]
    fn ssh_failures_are_told_apart_by_what_ssh_printed() {
        let failure = |text: &str| classify(&anyhow::anyhow!("{text}"), &ssh(), false);
        assert_eq!(
            failure("ssh transport failed: Host key verification failed."),
            DaemonError::Ssh(SshFailure::UnknownHost)
        );
        assert_eq!(
            failure("ssh transport failed: me@box: Permission denied (publickey)."),
            DaemonError::Ssh(SshFailure::KeyRefused)
        );
        assert_eq!(
            failure("ssh transport failed: bash: archductor: command not found"),
            DaemonError::Ssh(SshFailure::ProgramMissing)
        );
        assert_eq!(
            failure("run ssh for box (is the OpenSSH client installed?)"),
            DaemonError::Ssh(SshFailure::NotInstalled)
        );
        assert_eq!(
            failure("ssh exited with exit status: 255 before the daemon answered"),
            DaemonError::Ssh(SshFailure::Other)
        );
    }

    #[test]
    fn every_error_reads_as_a_sentence_without_internal_names() {
        let errors = [
            DaemonError::Unreachable("connect archcar /tmp/x.sock: refused".into()),
            DaemonError::TimedOut,
            DaemonError::Busy,
            DaemonError::ServiceNotStarted,
            DaemonError::NotAuthorized,
            DaemonError::UnexpectedResponse,
            DaemonError::NotKnown,
            DaemonError::Ssh(SshFailure::UnknownHost),
            DaemonError::Ssh(SshFailure::KeyRefused),
            DaemonError::Ssh(SshFailure::ProgramMissing),
            DaemonError::Ssh(SshFailure::NotInstalled),
            DaemonError::Ssh(SshFailure::Other),
            DaemonError::Superseded,
            DaemonError::Pinned,
            DaemonError::UnknownMachine,
            DaemonError::Storage("write /x/clients.json".into()),
        ];
        for error in errors {
            let text = error.to_string();
            for jargon in ["archcar", "daemon", "ARCHDUCTOR_", "RPC", ".sock", ".json"] {
                assert!(!text.contains(jargon), "{error:?} says {jargon:?}: {text}");
            }
            assert!(
                text.chars().next().is_some_and(char::is_uppercase),
                "{text}"
            );
        }
    }
}
