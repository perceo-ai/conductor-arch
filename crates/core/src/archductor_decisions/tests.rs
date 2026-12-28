use super::{ArchductorDecision, DecisionReply, MAX_OPEN};
use crate::workspace::WorkspaceStore;

struct Install {
    _temp: tempfile::TempDir,
    store: WorkspaceStore,
    id: i64,
    thread: i64,
}

fn install() -> Install {
    let temp = tempfile::tempdir().unwrap();
    let store = WorkspaceStore::open(temp.path().join("state.db")).unwrap();
    let archductor = store.create_archductor("Captain", None).unwrap();
    Install {
        _temp: temp,
        store,
        id: archductor.id,
        thread: archductor.thread_id,
    }
}

impl Install {
    fn ask(&self, question: &str) -> ArchductorDecision {
        let options = ["Merge now".to_owned(), "Wait".to_owned()];
        self.store
            .ask_archductor_decision(self.id, question, Some("The checks are slow."), &options)
            .unwrap()
    }

    fn open(&self) -> Vec<ArchductorDecision> {
        self.store.get_archductor(self.id).unwrap().decisions
    }

    fn queued(&self) -> Vec<String> {
        let queued = self.store.list_queued_chat_inputs(self.thread).unwrap();
        queued.into_iter().map(|input| input.input).collect()
    }
}

fn answer(text: &str) -> DecisionReply {
    DecisionReply::Answer {
        text: text.to_owned(),
    }
}

#[test]
fn an_answer_settles_it_and_reaches_the_chat() {
    let install = install();
    let asked = install.ask("Merge  the release\nnow?");
    assert_eq!(asked.question, "Merge the release now?", "on one line");
    assert_eq!(install.open(), std::slice::from_ref(&asked));
    let of = install
        .store
        .reply_to_archductor_decision(asked.id, &answer(" Wait "))
        .unwrap();
    assert_eq!(of, install.id);
    assert!(install.open().is_empty());
    assert_eq!(
        install.queued(),
        ["My answer to decision 1 (\u{201c}Merge the release now?\u{201d}):\n\nWait"]
    );
}

#[test]
fn an_answer_nobody_can_vouch_for_says_so_in_the_chat() {
    let install = install();
    let asked = install.ask("Merge now?");
    let marked = crate::message_sender::Sender::Unknown.mark("Wait");
    let reply = answer(&marked);
    let reply_to = |id| install.store.reply_to_archductor_decision(id, &reply);
    reply_to(asked.id).unwrap();
    assert_eq!(
        install.queued(),
        ["[Archductor] Sent by: unknown\n\n\
          My answer to decision 1 (\u{201c}Merge now?\u{201d}):\n\nWait"]
    );
}

#[test]
fn a_comment_leaves_it_open() {
    let install = install();
    let asked = install.ask("Merge now?");
    let comment = DecisionReply::Comment {
        text: "What is slow?".to_owned(),
    };
    install
        .store
        .reply_to_archductor_decision(asked.id, &comment)
        .unwrap();
    assert_eq!(install.open(), [asked]);
    let [message] = &install.queued()[..] else {
        panic!("one message");
    };
    assert!(message.contains("still open"), "{message}");
    assert!(message.ends_with("What is slow?"), "{message}");
}

#[test]
fn leaving_it_aside_tells_the_archductor_not_to_wait() {
    let install = install();
    let asked = install.ask("Merge now?");
    install
        .store
        .reply_to_archductor_decision(asked.id, &DecisionReply::Ignore {})
        .unwrap();
    assert!(install.open().is_empty());
    assert!(install.queued()[0].contains("Do not wait"));
}

/// Answered on the phone while the card is still on the desktop.
#[test]
fn a_second_answer_is_refused_and_sends_nothing() {
    let install = install();
    let asked = install.ask("Merge now?");
    let store = &install.store;
    store
        .reply_to_archductor_decision(asked.id, &answer("Wait"))
        .unwrap();
    let again = store
        .reply_to_archductor_decision(asked.id, &answer("Merge now"))
        .unwrap_err();
    assert!(again.to_string().contains("already answered"), "{again}");
    assert_eq!(install.queued().len(), 1);
    assert!(store
        .reply_to_archductor_decision(99, &answer("Wait"))
        .is_err());
}

#[test]
fn an_answer_that_cannot_be_passed_on_does_not_settle_it() {
    let install = install();
    let asked = install.ask("Merge now?");
    install
        .store
        .conn
        .execute_batch(
            "CREATE TRIGGER no_queue BEFORE INSERT ON chat_queued_inputs
             BEGIN SELECT RAISE(ABORT, 'full'); END;",
        )
        .unwrap();
    assert!(install
        .store
        .reply_to_archductor_decision(asked.id, &answer("Wait"))
        .is_err());
    assert_eq!(install.open(), [asked]);
}

#[test]
fn an_archductor_takes_back_only_its_own() {
    let install = install();
    let store = &install.store;
    let other = store.create_archductor("Lookout", None).unwrap();
    let asked = install.ask("Merge now?");
    assert!(store
        .withdraw_archductor_decision(other.id, asked.id)
        .is_err());
    store
        .withdraw_archductor_decision(install.id, asked.id)
        .unwrap();
    assert!(install.open().is_empty());
    assert!(install.queued().is_empty(), "nobody needs telling");
}

#[test]
fn unusable_questions_are_refused() {
    let install = install();
    let ask = |question: &str, options: &[&str]| {
        let options: Vec<String> = options.iter().map(|&one| one.to_owned()).collect();
        install
            .store
            .ask_archductor_decision(install.id, question, None, &options)
    };
    assert!(ask("  ", &[]).is_err());
    assert!(ask(&"x".repeat(301), &[]).is_err());
    assert!(ask("Which?", &["a", "a"]).is_err());
    assert!(ask("Which?", &["a", " "]).is_err());
    assert!(ask("Which?", &["1", "2", "3", "4", "5", "6", "7"]).is_err());
    assert!(install
        .store
        .ask_archductor_decision(99, "Which?", None, &[])
        .is_err());
    assert!(install.open().is_empty());

    ask("Which?", &[]).unwrap();
    assert!(ask("Which?", &[]).is_err(), "asked twice");
    for round in 1..MAX_OPEN {
        ask(&format!("Which {round}?"), &[]).unwrap();
    }
    assert!(ask("One more?", &[]).is_err());
}

#[test]
fn a_deleted_archductor_leaves_no_decisions_to_the_next() {
    let install = install();
    install.ask("Merge now?");
    install.store.delete_archductor(install.id).unwrap();
    let next = install.store.create_archductor("Next", None).unwrap();
    assert_eq!(next.id, install.id, "the id is handed out again");
    assert!(next.decisions.is_empty());
}
