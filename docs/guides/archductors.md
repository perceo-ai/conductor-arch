# Archductors: manager chats that watch your other chats

An **Archductor** is a chat that belongs to no workspace. You give it a set of
workspaces and chats to watch, and it keeps them moving: it is told when one
finishes, stalls, fails, or stops to ask a question, reads what happened,
nudges or answers the agent, and reports back to you in its own chat.

It is the "manager" Claude Code session you may already run by hand in a
terminal, driving the `archductor` CLI, made first-class.

## Create one

**Desktop.** The sidebar has an **Archductors** section above **Workspaces**.
Click its **+**, give it a name, pick the agent (any managed provider: Claude,
Codex, …), optionally write standing instructions (sent as its first message),
and choose what it watches. Select it to open its chat.

**CLI.**

```sh
archductor archductor create "Release Captain" \
  --workspace remote-listener --workspace ios-restyle \
  --chat 13 \
  --message "Keep these moving. Ping me only when something needs a decision."
archductor archductor list
```

`archductor archductors` is an alias. Every command takes an Archductor by id
or by name. `create` also takes `--provider` and `--model`; without them the
provider is the default one and the model is the provider's own choice.

## What it watches

- **A workspace** covers every chat in it, including chats started later.
- **A chat** covers just that chat (`--chat <thread id>`; `archductor status`
  lists thread ids).

Change targets at any time: **Targets** in its chat header or **Edit targets…**
on its sidebar row, or

```sh
archductor archductor watch "Release Captain" --workspace pricing-page
archductor archductor unwatch "Release Captain" --chat 13
archductor archductor unwatch "Release Captain" --all
```

A running Archductor is told when its targets change.

## Watch updates

The daemon compares each target chat's state (the same states `archductor
status` and the Attention queue use) and, when one **finishes a turn**, starts
**waiting for input**, **looks stalled** (no progress for 10+ minutes), or
**fails**, it sends one short *Watch update* into the Archductor's chat, with the
reason for a failure and how full the chat's context is, where known. That
wakes the agent; it does not poll.

A busy Archductor does not have to finish first. Claude and Codex take the
update into the turn they are running, as with `session send --immediate`;
nothing running is interrupted. Agents that take one prompt at a time get it
right after the current turn, ahead of anything else queued in the chat.

- At most one update every 30 seconds per Archductor. Changes in between are
  batched into the next one.
- The first look after creating one, changing its targets, or restarting the
  daemon is a baseline: things that were already finished are not news.
- **Pause** stops updates without unassigning anything (desktop: **Pause
  updates**; CLI: `archductor archductor pause|resume <name>`). Nothing is
  replayed on resume.

Every update costs the agent a turn, or adds to the one it is running, so a
busy board costs tokens. Pause one you are not using.

## What it can do

It runs in its own folder under the data directory
(`$XDG_DATA_HOME/archductor/archductors/<id>/`), not in any worktree. That
folder holds `AGENTS.md` and `CLAUDE.md` with its role and current targets,
rewritten whenever they change and each time its session starts, so every
provider reads them.

An Archductor manages; it does not do the work itself. Its role prompt tells it
not to investigate code, debug, edit files or open pull requests, but to
delegate that to agents in workspaces and create more workspaces when there is
work nobody owns. What it does itself is read chats and statuses, brief, nudge
and unblock agents, manage workspaces and chats, and report.

Its main tools come from the `archductor` MCP server, which serves a dedicated
**archductor profile** in its session. The tools call the same daemon requests
the CLI and desktop app use:

| Area | Tools |
|---|---|
| Read | `list_workspaces`, `list_repositories`, `list_sessions`, `list_attention`, `read_chat`, `get_summary`, `get_context_briefing`, `list_tasks`, `my_targets` |
| Workspaces | `create_workspace`, `rename_workspace`, `archive_workspace`, `restore_workspace`, `delete_workspace` (removes the worktree and branch unless `keep_worktree`/`keep_branch`) |
| Chats | `create_chat`, `rename_chat`, `archive_chat`, `reopen_chat` |
| Sessions | `start_session`, `stop_session`, `interrupt_turn` (by `thread_id` or `session_id`), `send_prompt` |

Archductor has no permanent chat delete, so `archive_chat` is the way to remove
a chat; it can be reopened. As a fallback, the `archductor` CLI is on the
agent's `PATH` (the daemon puts the CLI's directory first), so `archductor
status`, `archductor workspace …`, `archductor archcar create-chat|close-chat|kill
…` and `archductor session send …` work from its shell too.

Its role prompt also says to have an agent push a branch, or open or merge a
pull request, only when you ask. These are instructions, not enforcement. The
one hard limit is the hidden home workspace that holds the Archductors' own
chats: the daemon refuses to rename, archive, delete or add chats to it,
whichever client asks.

## Talk to it

It is a normal chat: type in its composer on desktop, or

```sh
archductor archductor send "Release Captain" "Where is the iOS restyle?"
archductor archductor chat "Release Captain" --tail 2
```

On iOS, Archductors appear at the top of the **Chats** tab. The **+** in the
navigation bar creates one: name, agent, standing instructions and targets
from the same repository-grouped picker as desktop. Long-press a row, or use
the menu in its chat, to edit targets, pause or resume updates, rename or
delete it. Its chat shows the same WATCHING strip and watch-update cards as
desktop. Chat chips on iOS show no state; the phone only knows whether a whole
workspace is busy or waiting.

The phone sends no notifications of its own for a chat that a running
Archductor watches; you hear about it from the Archductor. If the Archductor is
paused, stopped or has failed, the chat notifies as usual again. A question
that was already open when its Archductor went down is announced by the desktop
app only.

## Delete it

**Delete** (sidebar row menu, or `archductor archductor delete <name>`) stops
its agent, closes its chat and drops its target list. The workspaces and chats
it watched are not touched. The closed chat's history stays in the database
like any closed chat.
