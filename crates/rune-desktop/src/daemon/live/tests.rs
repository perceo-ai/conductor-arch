//! The live transport over a real Unix socket, against a small server that
//! speaks the wire format: newline-delimited JSON envelopes, one request per
//! connection, one long-lived connection for events.
//!
//! The server binds wherever core says this state directory's endpoint is.
//! Nothing here computes a socket path, so these tests fail if the transport
//! ever looks anywhere core would not.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use archductor_core::archcar::protocol::{
    ArchcarEvent, ArchcarRequest, ArchcarResponse, RpcEnvelope,
};

use super::LiveTransport;
use crate::daemon::{Bounded, DaemonError, DaemonId, Transport};
use crate::testing::scratch::Scratch;

/// What the server does with one request, given its `type`.
enum Reply {
    /// Send this payload, as JSON text.
    Payload(String),
    /// Read the request and never answer.
    Silence,
}

type Script = Arc<dyn Fn(&str) -> Reply + Send + Sync>;

struct Server {
    _scratch: Scratch,
    wire: LiveTransport,
    /// Lines to send down the open event stream; `None` closes it.
    stream: Sender<Option<String>>,
}

fn payload(response: &ArchcarResponse) -> Reply {
    Reply::Payload(serde_json::to_string(response).unwrap())
}

impl Server {
    fn start(name: &str, script: impl Fn(&str) -> Reply + Send + Sync + 'static) -> Self {
        let scratch = Scratch::new(name);
        let paths = scratch.paths();
        let endpoint = paths.archcar_endpoint_path();
        std::fs::create_dir_all(endpoint.parent().unwrap()).unwrap();
        let _ = std::fs::remove_file(&endpoint);
        let listener = UnixListener::bind(&endpoint).unwrap();
        let (stream, lines) = channel();
        let lines = Arc::new(Mutex::new(lines));
        let script: Script = Arc::new(script);
        std::thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                let (script, lines) = (Arc::clone(&script), Arc::clone(&lines));
                std::thread::spawn(move || serve(connection, &script, &lines));
            }
        });
        Self {
            _scratch: scratch,
            wire: LiveTransport::local(paths),
            stream,
        }
    }

    fn push(&self, line: &str) {
        self.stream.send(Some(line.to_owned())).unwrap();
    }

    fn close_stream(&self) {
        self.stream.send(None).unwrap();
    }
}

fn serve(connection: UnixStream, script: &Script, lines: &Mutex<Receiver<Option<String>>>) {
    let mut reader = BufReader::new(connection.try_clone().unwrap());
    let mut connection = connection;
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let request: serde_json::Value = serde_json::from_str(&line).unwrap();
    let id = request["id"].as_str().unwrap().to_owned();
    let kind = request["payload"]["type"].as_str().unwrap().to_owned();
    let mut write = |payload: &str| {
        let _ = writeln!(connection, r#"{{"id":"{id}","payload":{payload}}}"#);
    };
    match kind.as_str() {
        // Core checks a local daemon answers before trusting it.
        "list_provider_interactions" => write(
            &serde_json::to_string(&ArchcarResponse::ProviderInteractions {
                interactions: Vec::new(),
            })
            .unwrap(),
        ),
        "subscribe" => {
            let lines = lines.lock().unwrap();
            while let Ok(Some(event)) = lines.recv() {
                write(&event);
            }
        }
        other => match script(other) {
            Reply::Payload(text) => write(&text),
            Reply::Silence => std::thread::sleep(Duration::from_secs(60)),
        },
    }
}

const PATIENCE: Duration = Duration::from_secs(5);

fn no_workspaces(_: &str) -> Reply {
    payload(&ArchcarResponse::Workspaces {
        workspaces: Vec::new(),
    })
}

#[test]
fn a_request_gets_its_reply_at_the_endpoint_core_names() {
    let server = Server::start("wire-reply", no_workspaces);
    assert_eq!(
        server.wire.send(ArchcarRequest::ListWorkspaces),
        Ok(ArchcarResponse::Workspaces {
            workspaces: Vec::new()
        })
    );
    assert_eq!(server.wire.identity(), DaemonId::Local);
}

#[test]
fn an_error_reply_is_an_err_not_a_response() {
    let server = Server::start("wire-refusal", |_| {
        payload(&ArchcarResponse::Error {
            message: "no workspace named ghost".into(),
        })
    });
    assert_eq!(
        server.wire.send(ArchcarRequest::ListWorkspaces),
        Err(DaemonError::Refused("no workspace named ghost".into()))
    );
}

#[test]
fn a_reply_type_from_a_newer_daemon_is_an_error_not_a_crash() {
    let server = Server::start("wire-unknown-reply", |_| {
        Reply::Payload(r#"{"type":"from_a_newer_daemon","shiny":true}"#.into())
    });
    assert_eq!(
        server.wire.send(ArchcarRequest::ListWorkspaces),
        Err(DaemonError::UnexpectedResponse)
    );
}

#[test]
fn a_daemon_that_never_answers_times_out_at_the_bound() {
    let server = Server::start("wire-silence", |_| Reply::Silence);
    let bound = Duration::from_millis(300);
    let wire = Bounded::new(Arc::new(server.wire), bound);
    let started = std::time::Instant::now();
    assert_eq!(
        wire.send(ArchcarRequest::ListWorkspaces),
        Err(DaemonError::TimedOut)
    );
    assert!(started.elapsed() < PATIENCE);
}

fn event_line(event: &ArchcarEvent) -> String {
    serde_json::to_string(event).unwrap()
}

#[test]
fn an_event_type_from_a_newer_daemon_is_skipped_and_the_stream_goes_on() {
    let server = Server::start("wire-unknown-event", no_workspaces);
    let events = server.wire.subscribe().unwrap();
    server.push(r#"{"type":"from_a_newer_daemon","shiny":true}"#);
    server.push("not even json");
    server.push(&event_line(&ArchcarEvent::ArchductorsChanged {}));
    assert_eq!(
        events.recv_timeout(PATIENCE),
        Ok(ArchcarEvent::ArchductorsChanged {})
    );
}

#[test]
fn a_closed_stream_ends_and_a_new_one_can_be_opened() {
    let server = Server::start("wire-drop", no_workspaces);
    let events = server.wire.subscribe().unwrap();
    server.push(&event_line(&ArchcarEvent::ArchductorsChanged {}));
    assert!(events.recv_timeout(PATIENCE).is_ok());

    server.close_stream();
    assert!(events.recv_timeout(PATIENCE).is_err(), "the stream ended");

    let again = server.wire.subscribe().unwrap();
    server.push(&event_line(&ArchcarEvent::SessionReady {
        session_id: 7,
        thread_id: 9,
    }));
    assert_eq!(
        again.recv_timeout(PATIENCE),
        Ok(ArchcarEvent::SessionReady {
            session_id: 7,
            thread_id: 9
        })
    );
}

#[test]
fn a_wire_envelope_round_trips_through_cores_types() {
    let envelope = RpcEnvelope {
        id: "1".to_owned(),
        payload: ArchcarRequest::ListWorkspaces,
    };
    let text = serde_json::to_string(&envelope).unwrap();
    assert_eq!(text, r#"{"id":"1","payload":{"type":"list_workspaces"}}"#);
}
