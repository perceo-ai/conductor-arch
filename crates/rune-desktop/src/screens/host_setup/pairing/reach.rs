//! How a phone reaches this computer: the name to show for it, and the host
//! to dial when the service listens on every address and so names none.
//!
//! Rune has no call for either, so this asks the operating system: the
//! `hostname` program for the name, and the routing table for the address.
//! The routing question is asked by aiming a UDP socket at an address and
//! reading back which of this computer's addresses it would leave from. No
//! packet is sent.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

use super::super::listen::ListenAddress;
use crate::os::Host;
use crate::os::host::Invocation;

/// An address inside every Tailscale network. A route to it means this
/// computer is on one.
const TAILNET_PROBE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(100, 100, 100, 100)), 53);
/// An address reserved for documentation, which no network hosts: the
/// route to it is the default route.
const DEFAULT_ROUTE_PROBE: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 0, 2, 1)), 9);

/// What the pairing code says about this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advertised {
    /// The computer's own name, when it has one.
    pub name: Option<String>,
    /// The host a phone should dial, when one could be worked out.
    pub host: Option<String>,
}

/// Work out the name and the host. Blocks on a program and two sockets, so
/// it runs through `os::run`, off the UI thread.
#[must_use]
pub fn advertise(host: &Host, listening: &ListenAddress) -> Advertised {
    let name = hostname(host);
    let dial = if listening.is_every_address() {
        // Prefer the tailnet address (it works from anywhere the phone is
        // signed in), then the local network's, then the name.
        routed(host).or_else(|| name.clone())
    } else {
        Some(listening.host.clone())
    };
    Advertised { name, host: dial }
}

fn hostname(host: &Host) -> Option<String> {
    host.run(&Invocation::new("hostname", &[]))
        .ok()
        .map(|printed| printed.trim().to_owned())
        .filter(|name| !name.is_empty())
}

/// This computer's own address on the tailnet, or else on the local
/// network. A scripted host has no network, so tests get the name.
fn routed(host: &Host) -> Option<String> {
    if !host.is_threaded() {
        return None;
    }
    let tailnet = source_towards(TAILNET_PROBE).filter(|address| is_tailnet(*address));
    let local = || {
        source_towards(DEFAULT_ROUTE_PROBE)
            .filter(|address| !address.is_loopback() && !address.is_unspecified())
    };
    tailnet.or_else(local).map(|address| address.to_string())
}

fn source_towards(target: SocketAddr) -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(target).ok()?;
    socket.local_addr().ok().map(|address| address.ip())
}

/// Whether an address is in the range Tailscale hands out (100.64.0.0/10).
fn is_tailnet(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(v4) => {
            let [first, second, ..] = v4.octets();
            first == 100 && second & 0xC0 == 64
        }
        IpAddr::V6(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{Advertised, ListenAddress, advertise, is_tailnet};
    use crate::os::Host;

    fn listening(text: &str) -> ListenAddress {
        ListenAddress::parse(text).expect("a listen address")
    }

    #[test]
    fn a_named_address_is_dialled_as_it_is() {
        let host = Host::scripted();
        host.answer("hostname", "", Ok("studio.local\n"));
        assert_eq!(
            advertise(&host, &listening("10.0.0.5:7420")),
            Advertised {
                name: Some("studio.local".to_owned()),
                host: Some("10.0.0.5".to_owned()),
            }
        );
    }

    #[test]
    fn every_address_falls_back_to_the_computers_name() {
        let host = Host::scripted();
        host.answer("hostname", "", Ok("studio.local\n"));
        let advertised = advertise(&host, &listening("0.0.0.0:7420"));
        assert_eq!(advertised.host.as_deref(), Some("studio.local"));
        let nameless = advertise(&Host::scripted(), &listening("0.0.0.0:7420"));
        assert_eq!(nameless.host, None, "nothing to dial is said, not guessed");
    }

    #[test]
    fn the_tailnet_range_is_recognised() {
        assert!(is_tailnet("100.64.0.1".parse().expect("an address")));
        assert!(is_tailnet("100.127.255.254".parse().expect("an address")));
        assert!(!is_tailnet("100.128.0.1".parse().expect("an address")));
        assert!(!is_tailnet("192.168.1.4".parse().expect("an address")));
    }
}
