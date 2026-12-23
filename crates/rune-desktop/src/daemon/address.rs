//! A machine's address, parsed once.
//!
//! The saved-machines file and the CLI write one string that encodes the
//! transport, user, host, port and remote program. This is the only place
//! the app takes that string apart; the `ssh://` grammar itself is core's.

use std::fmt;

use archductor_core::archcar::remote::{self, SshTarget};

use super::limits::DEFAULT_PORT;

/// How to reach a machine that is not this one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineAddress {
    /// The machine's network listener. Needs the machine's access token.
    Tcp { host: String, port: u16 },
    /// Over SSH. No token: the SSH key is the credential.
    Ssh(SshTarget),
}

/// Why text is not an address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    /// The part after the last colon is not a port number.
    Port(String),
    /// Not a usable `ssh://` address. Holds core's explanation.
    Ssh(String),
}

impl MachineAddress {
    /// Parse `host`, `host:port`, `[v6]:port` or
    /// `ssh://[user@]host[:port][/program]`. A missing port means the
    /// default one.
    ///
    /// # Errors
    /// When `text` names no host or its port is not a number.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        if let Some(target) = remote::parse_ssh_address(text) {
            return target
                .map(Self::Ssh)
                .map_err(|error| AddressError::Ssh(error.to_string()));
        }
        let (host, port) = split_port(text)?;
        let host = host.trim_start_matches('[').trim_end_matches(']');
        if host.is_empty() {
            return Err(AddressError::Empty);
        }
        Ok(Self::Tcp {
            host: host.to_owned(),
            port: port.unwrap_or(DEFAULT_PORT),
        })
    }

    /// Whether `text` is, or is on its way to being, an SSH address. For a
    /// form that is still being typed into; [`Self::parse`] is the judge of
    /// a finished one.
    #[must_use]
    pub fn is_ssh(text: &str) -> bool {
        remote::is_ssh_address(text.trim())
    }

    /// Whether connecting needs the machine's access token.
    #[must_use]
    pub const fn needs_token(&self) -> bool {
        matches!(self, Self::Tcp { .. })
    }

    /// The host alone, without user, port or brackets: what to compare
    /// against a discovered peer.
    #[must_use]
    pub fn host(&self) -> &str {
        match self {
            Self::Tcp { host, .. } => host,
            Self::Ssh(target) => {
                let host = target
                    .destination
                    .rsplit_once('@')
                    .map_or(target.destination.as_str(), |(_, host)| host);
                host.trim_start_matches('[').trim_end_matches(']')
            }
        }
    }
}

/// Split a trailing `:port`. A bare IPv6 literal has colons and no port; a
/// bracketed one keeps its port outside the brackets.
fn split_port(text: &str) -> Result<(&str, Option<u16>), AddressError> {
    let Some((host, port)) = text.rsplit_once(':') else {
        return Ok((text, None));
    };
    if text.ends_with(']') || (host.contains(':') && !host.ends_with(']')) {
        return Ok((text, None));
    }
    port.parse()
        .map(|port| (host, Some(port)))
        .map_err(|_| AddressError::Port(port.to_owned()))
}

/// The form the saved-machines file and the CLI use.
impl fmt::Display for MachineAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tcp { host, port } if host.contains(':') => write!(formatter, "[{host}]:{port}"),
            Self::Tcp { host, port } => write!(formatter, "{host}:{port}"),
            Self::Ssh(target) => formatter.write_str(&target.to_address()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tcp(host: &str, port: u16) -> MachineAddress {
        MachineAddress::Tcp {
            host: host.to_owned(),
            port,
        }
    }

    #[test]
    fn network_addresses_parse_with_and_without_a_port() {
        assert_eq!(
            MachineAddress::parse("devbox:9000"),
            Ok(tcp("devbox", 9000))
        );
        assert_eq!(
            MachineAddress::parse(" devbox "),
            Ok(tcp("devbox", DEFAULT_PORT))
        );
        assert_eq!(MachineAddress::parse("[::1]:7420"), Ok(tcp("::1", 7420)));
        assert_eq!(
            MachineAddress::parse("[fd7a::1]"),
            Ok(tcp("fd7a::1", DEFAULT_PORT))
        );
        assert_eq!(
            MachineAddress::parse("fd7a::1"),
            Ok(tcp("fd7a::1", DEFAULT_PORT))
        );
    }

    #[test]
    fn bad_addresses_say_what_is_wrong() {
        assert_eq!(MachineAddress::parse("  "), Err(AddressError::Empty));
        assert_eq!(MachineAddress::parse(":7420"), Err(AddressError::Empty));
        assert_eq!(
            MachineAddress::parse("devbox:http"),
            Err(AddressError::Port("http".into()))
        );
        assert!(matches!(
            MachineAddress::parse("ssh://"),
            Err(AddressError::Ssh(_))
        ));
        assert!(matches!(
            MachineAddress::parse("ssh://box:port"),
            Err(AddressError::Ssh(_))
        ));
    }

    #[test]
    fn ssh_addresses_use_cores_grammar_and_need_no_token() {
        let address = MachineAddress::parse("ssh://me@devbox:2222/usr/bin/archductor").unwrap();
        let MachineAddress::Ssh(target) = &address else {
            panic!("expected ssh, got {address:?}");
        };
        assert_eq!(target.destination, "me@devbox");
        assert_eq!(target.port, Some(2222));
        assert_eq!(target.program, "/usr/bin/archductor");
        assert!(!address.needs_token());
        assert_eq!(address.host(), "devbox");
        assert!(tcp("devbox", 1).needs_token());
    }

    #[test]
    fn display_round_trips() {
        for text in [
            "devbox:9000",
            "[::1]:7420",
            "ssh://me@devbox",
            "ssh://devbox:2222/opt/archductor",
        ] {
            let address = MachineAddress::parse(text).unwrap();
            assert_eq!(address.to_string(), text);
            assert_eq!(MachineAddress::parse(&address.to_string()), Ok(address));
        }
    }
}
