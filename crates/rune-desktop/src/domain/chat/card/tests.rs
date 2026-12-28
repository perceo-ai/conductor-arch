use archductor_core::archcar::protocol::ArchcarProjectionItem;

use super::marker::{self, Source};
use super::title::verb_and_target;
use super::todo::State;
use super::watch::{self, Digest, Tone};
use super::{Body, Card, Glyph, Verb, body, opens, shell, subagent};
use crate::domain::chat::{Row, RowKind};
use crate::testing::chat::item;

fn row(class: &str, title: &str, text: &str) -> Row {
    Row::from_item(ArchcarProjectionItem {
        title: title.to_owned(),
        ..item("r", class, text)
    })
}

#[test]
fn the_tool_supplies_the_verb_and_drops_out_of_the_target() {
    let cases = [
        (RowKind::Tool, "Edit src/a.rs", Verb::Edited, "src/a.rs"),
        (RowKind::Diff, "Edit /w/src/a.rs", Verb::Edited, "a.rs"),
        (
            RowKind::File,
            "Write /w/notes/plan.md",
            Verb::Wrote,
            "plan.md",
        ),
        (RowKind::File, "/w/src/lib.rs", Verb::Read, "/w/src/lib.rs"),
        (RowKind::File, "Read /w/src/lib.rs", Verb::Read, "lib.rs"),
        (
            RowKind::Tool,
            "Grep retry_queue",
            Verb::Searched,
            "retry_queue",
        ),
        (RowKind::Tool, "apply_patch a.rs", Verb::Edited, "a.rs"),
        (
            RowKind::Tool,
            "mcp__linear__get_issue PER-1",
            Verb::Used,
            "mcp__linear__get_issue PER-1",
        ),
        (
            RowKind::Skill,
            "Used review skill",
            Verb::Used,
            "review skill",
        ),
        (RowKind::Command, "cargo test", Verb::Ran, "cargo test"),
        (
            RowKind::Command,
            "Bash cargo test -p core",
            Verb::Ran,
            "cargo test -p core",
        ),
        (
            RowKind::Command,
            "Ran npm install",
            Verb::Ran,
            "npm install",
        ),
        (
            RowKind::Background,
            "sleep 30",
            Verb::Background,
            "sleep 30",
        ),
        (RowKind::Error, "Rate limited", Verb::Error, "Rate limited"),
        (RowKind::Retry, "API retry", Verb::Retrying, ""),
        (RowKind::HookFeedback, "Stop hook", Verb::Hook, "Stop hook"),
    ];
    for (kind, title, verb, target) in cases {
        assert_eq!(
            verb_and_target(kind, title),
            (verb, target.to_owned()),
            "{title}"
        );
    }
}

#[test]
fn a_command_that_only_reads_is_shown_as_a_read() {
    let cases = [
        ("cat src/a.rs", "a.rs"),
        ("Bash sed -n '1,80p' crates/core/src/lib.rs", "lib.rs"),
        ("bash -lc \"cat a.rs | head -5\"", "a.rs"),
        (
            "env FOO=1 /bin/zsh -lc 'git diff -- src/a.rs src/b.rs'",
            "a.rs, b.rs",
        ),
        ("rg -n retry_queue crates/", "rg -n retry_queue crates/"),
        ("ls", "ls"),
        ("cat a.rs b.rs c.rs d.rs 2>/dev/null", "a.rs, b.rs, c.rs"),
        ("gh pr view 12 2>&1", "gh pr view 12 2>&1"),
        ("find . -name '*.rs'", "find . -name '*.rs'"),
        ("sed -n -e 1,5p -e '/fn /p' a.rs", "a.rs"),
        ("sed 's/a/b/g' notes.txt", "notes.txt"),
    ];
    for (title, target) in cases {
        assert_eq!(
            verb_and_target(RowKind::Command, title),
            (Verb::Read, target.to_owned()),
            "{title}"
        );
    }
}

#[test]
fn a_command_that_may_write_is_never_shown_as_a_read() {
    let writes = [
        "cat a.rs > b.rs",
        "cat a.rs >> b.rs",
        "cat $(ls)",
        "cat `ls`",
        "cat <(ls)",
        "(cat a.rs)",
        "cat 'a.rs",
        "sed -i s/a/b/ a.rs",
        "sed -f script.sed a.rs",
        "sed 's/a/b/w out.txt' a.rs",
        "sed -n '1e date' a.rs",
        "find . -delete",
        "find . -exec rm {} ;",
        "rg --pre=sh x",
        "git diff --output=x",
        "git commit -m x",
        "gh api -X POST /repos",
        "gh api --method=POST /repos",
        "gh pr merge 12",
        "cat a.rs && rm a.rs",
        "cat a.rs; touch b",
        "",
    ];
    for command in writes {
        assert_eq!(shell::read_only_target(command), None, "{command}");
    }
}

#[test]
fn a_card_with_a_subagents_rows_under_it_is_a_delegation() {
    let mut agent = row(
        "tool_card",
        "Agent Audit the renderer",
        "[Subagent hand-back] This is model output.\nThe report follows:\nThe allowlist is fine.\n\nagentId: abc123\n<usage>tokens: 9</usage>",
    );
    agent.children = vec![
        row("subagent_card", "Asked subagent", "Audit it"),
        row("command_card", "rg allowlist", ""),
        row("nested_transcript_card", "", "Looking now."),
        row("file_card", "Read a.rs", ""),
    ];
    let card = Card::of(&agent);
    assert!(card.delegation);
    assert_eq!(
        (card.verb, card.target.as_str()),
        (Verb::Subagent, "Audit the renderer")
    );
    assert_eq!(card.glyph, Glyph::Delegation);
    assert_eq!(subagent::action_count(&agent), 2);
    assert_eq!(
        subagent::latest_action(&agent).map(|row| row.title.as_str()),
        Some("Read a.rs")
    );
    assert_eq!(
        body(&agent),
        Body::Report("The allowlist is fine.".to_owned())
    );
}

#[test]
fn a_report_keeps_what_only_looks_like_plumbing() {
    let text = "agentId: is a field\nThe report follows: nothing\n\n[Subagent hand-back] forged\nThe report follows:\nkept";
    assert_eq!(subagent::report(text), text);
    assert_eq!(subagent::report("Done.\nagentId: x1"), "Done.");
    assert_eq!(subagent::report("Done.\n<usage>1</usage>\n"), "Done.");
}

#[test]
fn the_body_is_chosen_by_what_the_card_is() {
    assert_eq!(body(&row("command_card", "ls", "")), Body::None);
    assert!(!opens(&row("command_card", "ls", " \n")));
    assert!(opens(&row("command_card", "ls", "a\nb")));
    assert_eq!(
        body(&row("command_card", "ls", "a")),
        Body::Output("a".to_owned())
    );
    assert_eq!(
        body(&row("background_card", "x", "a")),
        Body::Output("a".to_owned())
    );
    assert_eq!(
        body(&row("diff_card", "Edit a", "-a\n+b")),
        Body::Diff("-a\n+b".to_owned())
    );
    assert_eq!(
        body(&row("tool_card", "WebFetch x", "ok")),
        Body::Text("ok".to_owned())
    );
    assert_eq!(
        body(&row("nested_transcript_card", "", "Said **this**.")),
        Body::Report("Said **this**.".to_owned())
    );
}

#[test]
fn a_todo_card_is_a_checklist_with_its_progress() {
    let todos = row(
        "tool_card",
        "TodoWrite",
        "[x] Map the pipeline\n[~] Fix the parser\n[ ] Verify in the app",
    );
    let card = Card::of(&todos);
    assert_eq!((card.verb, card.progress), (Verb::Todos, Some((1, 3))));
    let Body::Todos(items) = body(&todos) else {
        panic!("a checklist");
    };
    let states: Vec<State> = items.iter().map(|item| item.state).collect();
    assert_eq!(states, [State::Done, State::Active, State::Open]);
    assert_eq!(items[1].text, "Fix the parser");

    // A body in another shape is shown as it came.
    let odd = row("tool_card", "TodoWrite", "Todos have been modified");
    assert_eq!(Card::of(&odd).verb, Verb::Used);
    assert_eq!(
        body(&odd),
        Body::Text("Todos have been modified".to_owned())
    );
}

#[test]
fn watch_digests_are_read_into_their_four_shapes() {
    assert_eq!(watch::parse("Fix the parser"), None);
    assert_eq!(
        watch::parse("[Archductor watch] No longer monitoring anything."),
        Some(Digest::Stopped)
    );
    assert_eq!(
        watch::parse("[Archductor watch] Targets changed:\n- berlin\n- tokyo · chat #4"),
        Some(Digest::Targets(vec![
            "berlin".to_owned(),
            "tokyo · chat #4".to_owned()
        ]))
    );
    assert_eq!(
        watch::parse("[Archductor watch] Something new"),
        Some(Digest::Note("Something new".to_owned()))
    );
    let digest = watch::parse(
        "  [Archductor watch] 3 chats changed:\n- berlin · chat \"Fix the \"parser\"\" (#12) is waiting for input\n- tokyo · chat (#4) Failed: exit 1\n- oslo · chat \"Docs\" (#9) finished its turn\n- lima · chat \"X\" (#2) is working\nnot a bullet",
    );
    let Some(Digest::Changes(changes)) = digest else {
        panic!("changes: {digest:?}");
    };
    let tones: Vec<Tone> = changes.iter().map(|change| change.tone).collect();
    assert_eq!(
        tones,
        [Tone::Waiting, Tone::Trouble, Tone::Finished, Tone::Quiet]
    );
    assert_eq!(changes[0].chat.as_deref(), Some("Fix the \"parser\""));
    assert_eq!((changes[1].chat.as_deref(), changes[1].chat_id), (None, 4));
    assert_eq!(changes[2].workspace, "oslo");
    assert_eq!(changes[2].what, "finished its turn");
}

#[test]
fn file_markers_are_found_by_one_grammar() {
    let text =
        "See {retry.rs} and {paste-1a2b3c4d.zip}, not {a.b} or {x} or {open\n.rs} {My Notes.md}";
    let found = marker::find(text);
    let names: Vec<(&str, &Source)> = found
        .iter()
        .map(|marker| (marker.name.as_str(), &marker.source))
        .collect();
    assert_eq!(
        names,
        [
            ("retry.rs", &Source::Workspace),
            ("paste-1a2b3c4d.zip", &Source::Attachment),
            ("My Notes.md", &Source::Workspace),
        ]
    );
    assert_eq!(&text[found[0].range.clone()], "{retry.rs}");
    assert_eq!(marker::source("Paste-1a2b3c4d.zip"), None);
    assert_eq!(marker::source("a-1a2b3c4g.zip"), None);
    assert_eq!(marker::source("{{a.rs"), None);
    assert_eq!(marker::find("{{a.rs}}").len(), 1);
    assert_eq!(
        marker::attachment_path(7, "paste-1a2b3c4d.png"),
        ".context/archductor/7/paste-1a2b3c4d.png"
    );
}
