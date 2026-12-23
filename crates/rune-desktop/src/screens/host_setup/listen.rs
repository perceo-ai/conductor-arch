//! The address a machine's background service listens on for other devices,
//! parsed once. Electron took this string apart with the same regular
//! expression in two files; the service card and phone pairing both use this.

use std::net::IpAddr;

use crate::daemon::MachineAddress;

/// Who can reach a listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Only programs on the same computer.
    ThisComputer,
    /// Other devices, on whichever networks the address is on.
    Network,
}

/// An address the service is listening on, as the service reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListenAddress {
    pub host: String,
    pub port: u16,
}

impl ListenAddress {
    /// Parse `host:port` or `[v6]:port`. `None` when it is neither.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let Ok(address @ MachineAddress::Tcp { .. }) = MachineAddress::parse(text) else {
            return None;
        };
        // A machine's address may leave the port out; a listener's may not.
        // Only text that already is the full form counts.
        if address.to_string() != text {
            return None;
        }
        match address {
            MachineAddress::Tcp { host, port } => Some(Self { host, port }),
            MachineAddress::Ssh(_) => None,
        }
    }

    fn ip(&self) -> Option<IpAddr> {
        self.host.parse().ok()
    }

    #[must_use]
    pub fn reach(&self) -> Reach {
        let loopback = self.host.eq_ignore_ascii_case("localhost")
            || self.ip().is_some_and(|ip| ip.is_loopback());
        if loopback {
            Reach::ThisComputer
        } else {
            Reach::Network
        }
    }

    /// Whether the service listens on every address the computer has, so
    /// the address itself names none of them.
    #[must_use]
    pub fn is_every_address(&self) -> bool {
        self.ip().is_some_and(|ip| ip.is_unspecified())
    }

    /// The same port on another host, in the form a client types.
    #[must_use]
    pub fn on_host(&self, host: &str) -> String {
        MachineAddress::Tcp {
            host: host.to_owned(),
            port: self.port,
        }
        .to_string()
    }
}

/// What a person typed for "where should the service listen".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListenChoice {
    /// Blank: no listener for other devices.
    Off,
    /// A port alone. The service then listens on this computer only.
    Port(u16),
    /// A host and a port.
    Address(ListenAddress),
}

/// Why typed text is not a listen address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListenError {
    /// Not a port number and not `host:port`.
    NotAnAddress,
}

impl ListenChoice {
    /// # Errors
    /// When `text` is neither blank, a port, nor `host:port`.
    pub fn parse(text: &str) -> Result<Self, ListenError> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Self::Off);
        }
        if text.bytes().all(|byte| byte.is_ascii_digit()) {
            return match text.parse::<u16>() {
                Ok(port) if port > 0 => Ok(Self::Port(port)),
                _ => Err(ListenError::NotAnAddress),
            };
        }
        ListenAddress::parse(text)
            .filter(|address| address.port > 0)
            .map(Self::Address)
            .ok_or(ListenError::NotAnAddress)
    }

    /// Who could reach the service with this choice; `None` when it has no
    /// listener.
    #[must_use]
    pub fn reach(&self) -> Option<Reach> {
        match self {
            Self::Off => None,
            Self::Port(_) => Some(Reach::ThisComputer),
            Self::Address(address) => Some(address.reach()),
        }
    }

    /// The value the daemon's install request takes.
    #[must_use]
    pub fn request_value(&self) -> Option<String> {
        match self {
            Self::Off => None,
            Self::Port(port) => Some(port.to_string()),
            Self::Address(address) => Some(address.on_host(&address.host)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ListenAddress, ListenChoice, ListenError, Reach};

    #[test]
    fn reads_the_addresses_a_service_reports() {
        let any = ListenAddress::parse("0.0.0.0:7420").unwrap();
        assert!(any.is_every_address());
        assert_eq!(any.reach(), Reach::Network);
        assert_eq!(any.on_host("100.64.0.7"), "100.64.0.7:7420");

        let v6 = ListenAddress::parse("[::]:7420").unwrap();
        assert!(v6.is_every_address());
        assert_eq!(v6.on_host("fd7a::1"), "[fd7a::1]:7420");

        for local in ["127.0.0.1:7420", "localhost:7420", "[::1]:7420", "127.0.0.9:1"] {
            let address = ListenAddress::parse(local).unwrap();
            assert_eq!(address.reach(), Reach::ThisComputer, "{local}");
            assert!(!address.is_every_address());
        }
        assert_eq!(
            ListenAddress::parse("devbox:7420").unwrap().reach(),
            Reach::Network
        );
        for bad in ["", "devbox", "devbox:port", "ssh://devbox", "7420"] {
            assert_eq!(ListenAddress::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_what_a_person_types() {
        assert_eq!(ListenChoice::parse("  "), Ok(ListenChoice::Off));
        assert_eq!(ListenChoice::parse("7420"), Ok(ListenChoice::Port(7420)));
        assert_eq!(ListenChoice::Port(7420).reach(), Some(Reach::ThisComputer));
        assert_eq!(ListenChoice::Port(7420).request_value().as_deref(), Some("7420"));
        let open = ListenChoice::parse("0.0.0.0:7420").unwrap();
        assert_eq!(open.reach(), Some(Reach::Network));
        assert_eq!(open.request_value().as_deref(), Some("0.0.0.0:7420"));
        assert_eq!(ListenChoice::Off.reach(), None);
        assert_eq!(ListenChoice::Off.request_value(), None);
        for bad in ["0", "99999", "devbox", "devbox:x", "ssh://devbox:22", "host:0"] {
            assert_eq!(ListenChoice::parse(bad), Err(ListenError::NotAnAddress), "{bad}");
        }
    }
}
