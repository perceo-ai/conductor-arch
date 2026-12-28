# Agent sessions

What separates a good session from a frustrating one is mostly knowing how
input reaches the agent and when the agent is allowed to act. That is this
page.

## The object model

- A **session** is one agent process inside a workspace.
- A **chat thread** is the durable conversation. Threads outlive processes: kill
  the session, restart the app, reconnect from another machine — the thread and
  its transcript are still there, because `archcar` owns them, not the UI.
- A **turn** is everything the agent does between one of your messages and the
  next. One tool call is not a turn.

Closing a chat only archives it. The transcript, tool calls and provider events
all stay, so a chat closed by a mis-keyed `mod+w` is recoverable: the clock-arrow
button beside the new-chat `+` lists this workspace's closed chats, newest first,
and picking one puts it back in the tab strip with its history. From the CLI the
same pair is `archcar closed-chats <workspace>` and `archcar reopen-chat
<thread-id>`. Only deleting the workspace destroys a chat.

Several sessions in one workspace is normal and share the branch on purpose.
Several workspaces is how you keep work independently reviewable. Do not reach
for a second workspace when what you want is a second chat.

## Which agents actually run

| Provider | Managed session | Notes |
| --- | --- | --- |
| Codex | Yes | Default for `session send` when the workspace has no chat yet |
| Claude Code | Yes | |
| Gemini CLI | Yes | Driven over the Agent Client Protocol |
| Devin CLI | Yes | Driven over the Agent Client Protocol (`devin acp`) |
| Shell | Yes | No agent, just a PTY in the workspace |
| Aider, Amp, Copilot CLI, Cursor Agent, Grok, OpenCode | Detected only | Listed by `archcar providers`, not launchable as sessions in this build |
| Cursor, VS Code | Editor launch only | |

```bash
archductor archcar providers   # what this build knows, and how completely
archductor setup               # what is installed and authenticated here
```

## Starting a session

```bash
archductor session start fix-auth --kind codex
archductor session start fix-auth --kind claude --model opus --plan-mode
archductor session list fix-auth
archductor session stop fix-auth
```

Options at launch: `--model`, `--plan-mode`, `--fast-mode`, `--approval-mode`,
`--reasoning-mode`, `--effort-mode`, and for Codex `--codex-personality`,
`--codex-goals`, `--codex-skills`. They are passed through to the harness, so
the accepted values are the provider's, not Archductor's.

`session open` prints or runs the equivalent command for an external terminal
instead of a managed session — useful when you want the agent's own TUI.

## When an agent stops

A chat that stopped and will not go on by itself has a red mark on its tab. Rest
on the tab to see why: signed out, a usage limit, out of credits, or cut off.
When the agent is signed out, its chat offers **Sign in**, which runs the
agent's own sign-in command in a terminal of the workspace, on the machine the
agent runs on. `archductor archcar stops` lists the same chats.

## Queueing versus steering

This is the part worth internalising.

Messages go into a **durable input queue** owned by the daemon. They are not
typed into a terminal. Consequences:

- A message survives the app closing, the daemon restarting, and you switching
  machines.
- It is delivered when the agent is ready for it, not into the middle of a
  running turn — so you can queue three follow-ups while the agent works and
  they arrive in order, each as its own turn.

```bash
archductor session send fix-auth --kind codex "Also add a regression test"
archductor archcar queue list <thread-id>
archductor archcar queue edit <queue-id> "Also add two regression tests"
archductor archcar queue remove <queue-id>
```

You can change a message while it waits. In the app, press the pencil on it:
its text opens in the message box, and your own draft comes back once you save
or cancel. Until then that message and the ones behind it are not sent, for
half an hour at most. After that they go out as they were. The line above the
queue says what it waits for: the running turn, a usage limit, or your edit.

`session send` to an agent that is mid-turn does not wait for it: the message
goes into that queue and the command says so (`queued claude message #7 ...
delivers at the next turn boundary`). It fails only when the session is gone.
Either way the agent receives exactly the text you sent; a session that is
still starting is waited for rather than queued, so its first message goes in
the same way it always has.

A send that is not steering never overtakes a message already waiting, even
when the agent is idle: it joins the back of the queue instead, so messages
reach the agent in the order you wrote them.

A send reports what actually happened to it. "Sent" means the bytes reached the
agent's input, not merely that the daemon accepted the command, so a message
lost to an agent that died — or to a daemon restart — is reported as undelivered
rather than silently dropped. Where the message was yours to replay, it comes
back at the head of that chat's queue and is delivered to the next session,
which is also what happens to anything an agent was still holding when it
exited.
Without `--kind`, it messages the provider of `--thread-id`, or of the
workspace's most recent chat.

**Steering** is the opposite: deliver now, into the turn in flight.

```bash
archductor session send fix-auth --immediate "stop, you're editing the wrong file"
```

In the app that is `mod+enter`. Use it to redirect an agent that has gone the
wrong way; use the normal queue for everything else. Interrupting a good turn
to add a nice-to-have wastes the turn.

`archductor archcar interrupt <session-id>` stops the turn without sending
anything. It stops the turn, not the session: the agent stays up, the turn ends
marked interrupted, and the next message you send goes into a new turn. (In the
app that is the stop button the composer shows while a turn runs.) The command
acknowledges that the interruption was queued, not that the turn has finished.

To stop the session itself, use `archductor archcar kill <session-id>` or the
composer's **Stop session** button. The response waits for the session's exit
to be recorded and reports any known surviving processes; an error means the
stop could not be confirmed. This is different from interrupting a turn.
For daemon-managed sessions, `archductor session stop <workspace>` uses the
same confirmation and will not fall back to killing only the agent process.
Older daemons that only acknowledge the request cannot confirm the stop.

Steering needs an agent that can take input mid-turn, and Codex and Claude can.
ACP agents such as Devin and Gemini take one prompt at a time, so for them
`--immediate` does not reach the running turn: the message is held and sent as
soon as that turn ends, ahead of the queue. To stop an ACP agent going the wrong
way, send the message with `--immediate` and then interrupt the turn; ending the
turn is what lets the message through. If the session ends first, the message
moves to the chat's queue, where you can see or remove it, and is delivered when
that chat next has a ready session.

Input kinds — `user`, `review-prompt`, `control-command`, `raw-terminal` —
control how the input is framed. You rarely set them by hand; the app uses them
when staging a review comment or a failing check into a session, which is the
feature that replaces copy-pasting diffs into chat.

## Permission prompts

When an agent asks to do something that needs approval, the request becomes an
interaction the daemon holds. It does not block on a TUI you have to be looking
at.

```bash
archductor archcar interactions list --all --detail
archductor archcar interactions show <interaction-id>
archductor archcar interactions allow <interaction-id> --always
archductor archcar interactions deny <interaction-id> --message "use the existing helper"
archductor archcar interactions answer <interaction-id> --answers-json '{"choice":"b"}'
```

`--always` records the approval so the same request is not asked again.
`deny --message` is the useful form: the message reaches the agent, so it can
choose a different approach rather than just failing.

## Plan mode

Plan mode puts a chat into research-and-propose instead of build. You get a
plan to read before any file is written.

```bash
archductor archcar plan-mode <thread-id> --on
archductor archcar plan <thread-id>          # the plan it is working from
archductor archcar plan-mode <thread-id> --off
```

In the app: `mod+shift+tab` to toggle, `mod+shift+enter` to approve. Worth using
by default for anything touching more than a couple of files — reading a plan
is much cheaper than reading a diff you then have to reject.

Plans the agent saves are listed by `archductor archcar context-plans
<workspace>` and live under the workspace's `.context/plans/`.

## Mid-session controls

```bash
archductor archcar model <session-id> <model>
archductor archcar effort <session-id> <level>
archductor archcar fast <session-id>          # --off to disable
archductor archcar permission-mode <session-id> <mode>
archductor archcar interrupt <session-id>
archductor archcar kill <session-id>
archductor archcar screen <session-id>        # current PTY screen
archductor archcar messages <thread-id>      # a thread id, not a session id
```

Switching model mid-thread is the common one: start cheap, escalate when the
agent is clearly out of its depth, without losing the conversation.

## Naming a new chat

A new chat starts as `New chat` in a workspace wearing a codename (`lisbon`) on
a branch to match (`lc/lisbon`). Sending the first message names all three.

The name comes from a dedicated call to the same provider the chat uses —
`claude -p` or `codex exec`, run once, in the background, with a prompt whose
only job is to return the names. It does not depend on the coding agent
volunteering anything mid-turn, so a chat gets the same treatment every time:

```
lisbon                       -> stripe-webhook-retry
lc/lisbon                    -> lc/stripe-webhook-retry
New chat                     -> Stripe Webhook Retry With Exponential Backoff
```

The branch keeps the configured prefix (see
[repository settings](repository-settings.md)); only the slug after it changes.
A workspace is renamed once — later chats in it retitle themselves and leave the
workspace and branch alone.

While the call is out, the tab shows the opening words of your request so it is
never blank. That placeholder is provisional: it is replaced when the real name
arrives. If the provider is missing or logged out, the call fails, and after a
few more sends Archductor keeps the derived name rather than waiting forever.

Renaming a workspace moves its branch too, so avoid pushing during the first
turn of a brand new chat.

## Keeping track of who did what

With several sessions in one workspace, "which agent wrote this" stops being
obvious. The daemon tracks it.

```bash
archductor archcar contributions <workspace>          # per-session touched files
archductor archcar session-runs <workspace> <id>      # commands and checks that session ran
archductor archcar snapshot-contribution <workspace> <id> \
  --risk "migration is not reversible"
archductor archcar diff-contributions <workspace>
```

A snapshot writes a durable patch under
`.context/archductor/contributions/`, records the commands the daemon ran, and
keeps any risks or blockers you attach. Those risks then appear in the
generated PR body, which is the point — the person reviewing should not have to
excavate them from chat.

Tasks and summaries are the same idea at workspace scale:

```bash
archductor archcar tasks <workspace>
archductor archcar create-task <workspace> "Migrate the session table"
archductor archcar update-task <workspace> <task-id> --status blocked \
  --review-notes "waiting on schema review"
archductor archcar draft-summary <workspace>          # do not store
archductor archcar refresh-summary <workspace> --scope-type workspace
archductor archcar context-briefing <workspace>
```

`context-briefing` is the one to hand a fresh agent that is picking up someone
else's workspace.

## Background tasks

Fire-and-forget: create the workspace, run the agent, run the checks, write the
summary, optionally open the PR — without you watching.

```bash
archductor archcar start-background-task my-app \
  "Upgrade the http client to hyper 1.x and fix the fallout" \
  --provider codex --open-pr

archductor archcar background-tasks --active-only
archductor archcar background-task <id>
archductor archcar cancel-background-task <id>
archductor archcar tick-background-tasks     # advance now instead of waiting
```

`--model <id>` starts the primary agent on a specific model; without it the
provider picks. Extra agents (`--agent`) always start on their provider's own
choice.

A supervisor thread ticks every 10 seconds and moves the task through
`pending → running → checking → summarizing → opening_pr → ready`, or to
`failed` / `cancelled`. Liveness comes from real session state, not from
guessing at terminal output. The desktop shows an OS notification on
`ready` and `failed`.

`--agent provider[=prompt]` (repeatable) runs additional agents in the same
workspace, each with its own session and optionally its own prompt. All of them
link to the workspace task, so per-agent provenance still works.

Constraints worth knowing before you rely on it:

- **Codex and Claude only.** A shell has no idle signal, so there is nothing to
  advance the task on.
- `--no-checks` skips the repository's configured checks.
- `--open-pr` opens a draft; add `--ready-pr` for a ready-for-review PR.

## Knowing when a chat is done

The desktop app posts a system notification when a chat finishes, fails or
asks for something and you are not looking at it. The title names the
workspace and chat, or the Archductor. Click it to open that chat. On macOS
this also works after the app was quit; on Windows and Linux a click is only
heard while the app that posted it is still running. A notification about a
chat on another machine says so instead of opening a chat here.

A chat an Archductor watches, by itself or with its whole workspace, posts no
notification, plays no sound and sends nothing to your phone. The Archductor is
told what happens in it, and you hear from the Archductor. This holds for
messages you send such a chat yourself too. The marks in the sidebar still
show. The notifications come back while the Archductor's watch is paused, and
whenever the Archductor is not running or its last turn failed. Questions that
were still open when it went down are announced then, about half a minute later.

The desktop app plays a short chime when a chat stops generating, in any
chat, including ones you are not looking at and while the window is in the
background. "Stopped" means nothing in the chat is working any more:

- the main agent is not streaming, calling tools, or starting, **and**
- no subagent is running, including an agent Claude has put in the
  background. A main agent that ends its turn while a background agent works
  does not chime; the chime comes when that agent finishes.

A backgrounded shell command (a dev server, a watch build) does not hold the
chime back. An agent stopping to ask you something also chimes, because the
chat is waiting on you. Each chat chimes once per stop: reconnecting, switching
chats, or refreshing does not repeat it.

A finished chat you have not seen also changes its workspace's sidebar row: the
git status icon is replaced by a blinking circle while any chat in that
workspace is waiting to be read. Having the chat on screen in a focused window
acknowledges it, and the git status comes back once none are left. A chat that
is working again, or waiting on your answer, does not count.

Two settings live under **Settings → General → Sounds**. Both are stored per
machine with the app's other preferences:

| Setting | Default | Effect |
| --- | --- | --- |
| Sound when a chat finishes | On | Turns the chime off entirely. |
| Quiet for the chat on screen | Off | Skips the chime for the focused chat while Archductor is focused. Chats in the other pane still chime. |

The chime respects the OS's do-not-disturb where the platform exposes it:
GNOME (and desktops built on its notification settings) on Linux. macOS Focus
and Windows Focus Assist have no public API, so on those platforms use the
setting above.

The CLI has no equivalent yet. It has no long-running command that watches a
chat finish; `archductor status` shows each agent's state (`working`,
`finished`, `awaiting_input`) when you ask.

## How much usage is left

**Settings → Usage** shows the plan quota left for each provider signed in on
the daemon's machine, as one bar per limit window — the same numbers Claude
Code shows behind `/usage`, without opening a session to ask.

Archductor reads the credentials each provider's CLI already stored on that
machine and asks that provider's own account endpoint. Nothing extra to log
into, and no API key of Archductor's own.

| Provider | What it reports |
| --- | --- |
| Claude Code | Weekly and session windows, per-model scoped windows, and extra usage credits when they are enabled. With only `ANTHROPIC_API_KEY` set there is no plan quota, so it says so instead. |
| Codex | The ChatGPT plan's rolling windows. An API-key sign-in, stored or through `OPENAI_API_KEY` or `OPENAI_API_TOKEN`, bills per token and has no plan quota, so it says so instead. |
| Devin | Daily and weekly quota, plus ACUs on plans that meter them. |

A provider that is not signed in says that rather than showing an empty bar.
The daemon caches one snapshot for a minute so every client shares it, and
clients asking at the same moment share one set of provider requests;
**Refresh** probes again. If the request itself fails, the pane says why and
offers **Try again**, keeping any bars it already had. On macOS, a Keychain
lookup that gets no answer within 12 seconds reports an error for Claude Code
only.

From the CLI:

```bash
archductor archcar usage             # one block per provider
archductor archcar usage --refresh   # skip the cache
```

### What a chat has used

The daemon records what each Claude Code and Codex turn used:

```bash
archductor archcar chat-usage 12          # chat 12: context, tokens, cost
archductor archcar chat-usage 12 --json
```

The context is what the agent sent with its last request, against the size of
the model's window. It goes down when a conversation is compacted. The tokens
and the cost are for the whole chat, counted from the first turn after the
update that added this. Figures an agent does not report are shown as not
reported, not as zero.

For everything over a time, by day, agent, model, workspace or chat:

```bash
archductor archcar usage-summary                      # last 30 days, by day
archductor archcar usage-summary --days 7 --by model
archductor archcar usage-summary --days 90 --by workspace --json
```

The cost is an estimate at pay-per-use prices. On a subscription it is not what
you pay. Claude Code states its own estimate. For Codex it is the tokens times
the prices in `model-corpus.json`, at the standard rates; Codex does not say
which requests were charged at another rate. Tokens of a model without a price
are counted, and the cost says that it is incomplete. A deleted workspace keeps
its name and figures. Agents run outside Archductor are not counted.

### When a chat stops at a limit

When Claude Code or Codex refuses to go on with a turn, the daemon keeps the
reason with the chat until its next turn starts:

```bash
archductor archcar stops             # chats stopped now, and why
archductor archcar stops --all       # also the ones that have gone on since
archductor archcar stops --all --json
```

| Reason | What it means |
| --- | --- |
| Usage limit | A plan window is used up. The reset time is shown when the provider gave one. |
| Spending | Credits or a spending limit ran out. Waiting does not help. |
| Signed out | The provider no longer accepts this machine's sign-in. |
| Too many requests | A short rate limit, which the agent's own CLI retries. |
| Cut off | The agent crashed, or Archductor was closed or restarted, in the middle of the turn. |
| Not recognised | Anything else. Archductor does not guess from the wording of a message. |

At a usage limit, messages waiting in the chat's queue stay there instead of
being sent and refused one after another. About a minute after the reset they go
out by themselves, one chat at a time for each provider. A chat also waits for a
limit that another chat of the same provider ran into: a used-up weekly limit
holds the chats that ran into the 5-hour one. (A weekly limit of a single model
holds only the chats that ran into that one.) If the provider refuses again after
the reset without naming a new time, the other chats pause for an hour.

If the computer slept through the reset, the messages still go out up to twelve
hours late, a minute after it wakes. They wait until you send another message
when it is later than that, when the provider gave no usable reset time, when you
stopped the chat yourself, or when you closed the chat or archived its workspace.

Sending a message always tries at once, starting with the oldest one waiting.
That counts for your own messages only: what another agent sends, with the
`send_prompt` tool or `archductor session send`, waits with the rest. A message
let out of the queue that the provider refuses before the agent has begun goes
back to the front of the queue. Any other reason, "Not recognised" included,
leaves the queue working as usual.

The refused turn itself is not repeated unless you say so. `stops` marks a chat
that can continue:

```bash
archductor archcar continue 12            # after the reset, or now if it has passed
archductor archcar continue 12 --cancel   # before it has happened
```

If Archductor itself was killed, an agent can go on working without it. The
next start ends such an agent, but only when it is certain which process it is.
Otherwise it is left alone, the chat names the process, and the chat gets no new
agent until that process has ended.
On Windows that is never certain, so there such an agent is always left alone.
End the process yourself, or restart the computer.

A turn that was cut off can be continued the same way, at once. This continues
all of them, for example after a restart:

```bash
archductor archcar continue --interrupted
```

It leaves out a chat that was cut off again within ten minutes of being resumed,
because that chat may be the reason. Continue it by its number if you want to.
The agents start one after the other, 20 seconds apart for each provider. If one
cannot be started, its chat is offered to you again. That holds after a usage
limit too, also for a chat that was to continue without being asked.

The agent is then told to continue where it left off, ahead of anything else in
the queue. The offer is made for each limit anew, and never for the other
reasons. Stopping or closing the chat ends an accepted offer. Taking it back
leaves the chat as it was: one you had stopped stays stopped.

To have every chat continue without being asked:

```bash
archductor archcar always-continue        # is it on
archductor archcar always-continue on     # `off` turns it back off
```

It is off until you turn it on, and is also under Settings, General in the
desktop app. It counts for limits reached from then on: a chat that is stopped
already keeps the answer it has. You can still take each "Continue" back, and
stopping a chat ends it as before. When the provider names no usable reset time,
or the computer slept more than twelve hours past it, the chat asks after all.

`--json` includes the shape of what the provider sent: field names, codes and
numbers, never message text. The last 200 past stops are kept. The desktop and
iPhone apps do not show the reason yet.

## MCP

Archductor is an MCP server, so an agent can query and drive Archductor itself.

```bash
archductor mcp serve                      # full surface, 31 tools
archductor mcp serve --read-only          # mutating tools hidden
archductor mcp serve --profile session    # the seven context tools
archductor mcp register                   # register with claude and codex on this machine
archductor mcp unregister --client codex
archductor mcp status <workspace>
```

If the app is moved or renamed, an existing registration points at a binary that
is gone. The daemon repairs it the next time it starts, keeping its profile. It
never adds a registration you removed or replaces one that works.

Two profiles, for two different jobs:

- **`full`** — an external client driving Archductor: workspaces, tasks,
  sessions, prompts, summaries, context, changes and diffs, checks, review
  status, PR draft and create, background tasks.
- **`session`** — what an agent needs to keep *its own* workspace context
  current and to answer a review, and nothing else: `set_workspace_context`,
  `set_chat_context`, `get_context_briefing`, `get_summary`, `list_tasks`,
  `create_task`, `update_task`, `list_review_comments`, `add_review_comment`,
  `resolve_review_comment`. This is the right default for `mcp register`, because an agent
  that can archive its own workspace is a hazard, not a feature.

An agent keeps two handoff notes. The **workspace summary**
(`set_workspace_context`) covers the whole workspace: every change on the
branch, whichever chat made it. Each session is told which files the branch has
changed so far so the note can account for all of them. The **chat summary**
(`set_chat_context`) covers one chat: what was asked in it, its tasks, and where
each stands. It shows as **Current chat** in the Summary tab and in
`archductor archcar context-briefing <workspace> --thread-id <id>`. Both are
agent-authored, so the automatic refresh never overwrites them, and a session
can only write the summary of its own chat.

Because the tools are archcar requests, an MCP client can drive a *remote*
daemon by pointing it at one — see
[Running the daemon on a server](remote-daemon.md).

The server deliberately exposes no presentation state. Layouts, panel
positions, and theme are not MCP tools.

## Skills and MCP servers across agents

Different agents keep skills and MCP servers in different places, so installing
something in one does not give it to the others. `sync` fixes that with a union:
whatever any provider has, every selected provider gets.

```bash
archductor archcar skills           # what is installed here
archductor archcar skill-catalog    # what is installable
archductor archcar install-skill <name>
archductor archcar sync-plan        # exactly what would be written
archductor archcar sync             # write it
```

It only ever adds and overwrites; nothing is deleted, and any file it replaces
is copied to `<name>.archductor-backup` first. Run `sync-plan` before `sync` —
the preview is the whole point of them being separate commands.

## Known rough edges

- Terminal rendering handles common ANSI and control redraws but is not a full
  terminal emulator. Programs that assume one may render wrong.
- PR review-thread resolve and reopen are CLI-only
  (`archductor pr resolve-thread`, `archductor pr reopen-thread`).
- There is no product policy yet for Codex unsafe-approval / sandbox bypass.
  Treat approval modes as something you set deliberately, per session.
