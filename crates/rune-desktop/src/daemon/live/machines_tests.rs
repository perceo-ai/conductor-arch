//! Adding and forgetting a machine through the live directory, against a
//! small server that speaks the network listener's handshake. What is
//! asserted is the file core owns: the one `archductor remote list` prints.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use archductor_core::archcar::protocol::ArchcarResponse;
use archductor_core::archcar::remote;

use super::LiveTransport;
use crate::daemon::{DaemonError, DaemonId, MachineAddress, NewMachine, Transport};
use crate::testing::scratch::Scratch;

const TOKEN: &str = "s3cret";

/// A machine that answers one request per connection once the token line
/// checks out. Returns the address it listens on.
fn machine() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        while let Ok(accepted) = remote::accept_authenticated(&listener, TOKEN) {
            let Some((stream, _)) = accepted else {
                continue;
            };
            let mut line = String::new();
            if BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap_or(0)
                == 0
            {
                continue;
            }
            let request: serde_json::Value = serde_json::from_str(&line).unwrap();
            let reply = serde_json::to_string(&ArchcarResponse::RemoteAccess {
                listen: None,
                token: TOKEN.to_owned(),
                token_path: "/state/token".to_owned(),
            })
            .unwrap();
            let mut stream = stream;
            let _ = writeln!(stream, r#"{{"id":{},"payload":{reply}}}"#, request["id"]);
        }
    });
    address
}

fn new_machine(address: &str, token: &str) -> NewMachine {
    NewMachine {
        name: "Devbox".to_owned(),
        address: MachineAddress::parse(address).unwrap(),
        token: token.to_owned(),
    }
}

#[test]
fn a_machine_is_saved_only_once_it_answers_and_where_the_cli_reads_it() {
    let scratch = Scratch::new("live-add");
    let paths = scratch.paths();
    let wire = LiveTransport::local(paths.clone());
    let address = machine();

    assert_eq!(
        wire.directory().add(&new_machine(&address, "wrong")),
        Err(DaemonError::NotAuthorized)
    );
    assert!(
        wire.directory().add(&new_machine(&address, " ")).is_err(),
        "a network address needs a token"
    );
    assert!(
        remote::load_clients(&paths).unwrap().clients.is_empty(),
        "a machine that refused is not saved"
    );

    let id = wire.directory().add(&new_machine(&address, TOKEN)).unwrap();
    // The file `archductor remote list` reads.
    let file = remote::load_clients(&paths).unwrap();
    let saved = file.find(&id).expect("the machine is saved");
    assert_eq!(
        (saved.label.as_str(), saved.address.as_str()),
        ("Devbox", address.as_str())
    );
    assert_eq!(file.active_id, None, "adding does not select");
    let listed = wire.directory().machines().unwrap();
    assert_eq!(listed.selected, DaemonId::Local);
    assert_eq!(listed.saved.len(), 1);

    // Switching proves the machine answers, then writes the selection the
    // CLI follows.
    wire.select(&DaemonId::Saved(id.clone())).unwrap();
    assert_eq!(
        remote::load_clients(&paths).unwrap().active_id,
        Some(id.clone())
    );

    wire.directory().forget(&id).unwrap();
    let file = remote::load_clients(&paths).unwrap();
    assert_eq!(
        file.clients,
        [] as [archductor_core::archcar::remote::ClientProfile; 0]
    );
    assert_eq!(file.active_id, None, "forgetting the one in use goes home");
}

#[test]
fn a_machine_that_is_not_there_is_not_saved() {
    let scratch = Scratch::new("live-add-nobody");
    let paths = scratch.paths();
    let wire = LiveTransport::local(paths.clone());
    // A port nothing listens on: bound, read, and closed again.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap().to_string();
    drop(free);
    assert!(wire.directory().add(&new_machine(&address, TOKEN)).is_err());
    assert_eq!(
        remote::load_clients(&paths).unwrap().clients,
        [] as [archductor_core::archcar::remote::ClientProfile; 0]
    );
}
