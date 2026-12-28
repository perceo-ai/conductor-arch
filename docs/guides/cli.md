# CLI cookbook

The CLI is not a lesser surface. It talks to the same daemon as the desktop
app, so anything it does is real product behavior, not a debug path. Use it for
automation, for scripting a repetitive setup, and for finding out what the app
is actually doing when something looks wrong.

## Two command families

```
archductor <verb> ...           # product commands: repo, workspace, session, pr, ...
archductor archcar <verb> ...   # direct daemon RPCs
```

The `archcar` namespace is the raw protocol surface. It has far more commands
and reaches things the product verbs do not expose yet. When a guide reaches
for `archductor archcar something`, that is why.

Both follow the saved remote profile, so every command here works against a
server-hosted daemon unchanged.

## Environment

```bash
archductor doctor                    # environment check
archductor setup                     # provider readiness; --recheck to re-read the environment
archductor status                    # workspaces at a glance: run script, agents, PR
archductor remote status             # which daemon this machine talks to
archductor service status            # is the background service installed and running
archductor archcar providers         # every agent this build knows, and how far it drives each
archductor archcar ship fix-auth     # take the branch to its merge; starting it approves the merge, so agents are refused
archductor archcar ship fix-auth --status    # where it stands or why it ended, and who started it
archductor archcar ship fix-auth --without-review-bot  # the automatic review did not come: go on without it, for this pull request
archductor archcar ship fix-auth --stop       # agents may do this too; a merge GitHub has accepted can still happen
archductor archcar usage             # plan quota left per signed-in provider; --refresh to re-probe
archductor archcar chat-usage 12     # how full chat 12's context is, and what it has used; --json
archductor archcar usage-summary --by model  # tokens and estimated cost; --days 30, --by day/agent/workspace/chat, --json
archductor archcar stops             # chats stopped by a usage limit, spending or sign-in; --all for past ones
archductor archcar continue 12       # continue chat 12 after its usage limit resets; --cancel to take it back
archductor archcar continue --interrupted  # continue every chat whose turn a crash or restart cut off
archductor archcar always-continue on  # do that for every limit from now on; `off` by default
archductor archcar inventory-snapshot  # repositories, workspaces, and active chats in one request
```

A release build prints one line to stderr when it is behind the latest tag:

```
update available: v0.6.2 → v0.7.0 — https://github.com/perceo-ai/conductor-arch/releases/latest
```

The daemon refreshes that answer every six hours, so the command itself never
touches the network and works offline. `ARCHDUCTOR_NO_UPDATE_NOTICE=1` turns it
off; builds from source never print it, having no release version to compare.

There is no "start the daemon" command, because you never need one: when no
daemon is running and no background service is installed, the client spawns
`archcar` itself. Any `archcar` subcommand therefore doubles as a liveness
check — `archductor archcar inventory-snapshot` is a cheap one. `archductor
archcar status` and `archductor archcar ensure` are **session** commands, not
daemon ones; they take a session id and a workspace respectively.

The exception is an installed background service (`archductor service
install`). When that service owns the endpoint and the client cannot connect,
the client does **not** spawn a daemon of its own. It waits up to 20 seconds
for the service to come back. The service is usually just restarting (after
an app update, for example), and a daemon spawned at that moment would win
the race for the socket. It would then outlive app updates as an orphan while
the service failed to start. If the service still has not answered after 20
seconds, the client names the installed unit file and tells you to run
`archductor service status`. See [Service and remote](#service-and-remote) for
`service status` and `service doctor`.

## Watching the board from a script

Two commands answer "what is every agent doing" without reading a log. Both
are small by default, ASCII only, and have a versioned `--json` form, so a
caller on a slow link (an agent polling through `ssh` or a VM guest agent) can
use one short call per question.

```bash
archductor status                          # one line per workspace
archductor status fix-auth --json          # one JSON document; omit the name for every workspace
archductor chat fix-auth                   # the last 2 turns of the most recent chat
archductor chat fix-auth --tail 5 --no-thinking
archductor chat fix-auth --session 9 --since 2026-09-30T08:00:00Z --json
```

`status` separates the workspace **run script** (`run:stopped`) from the
**agents** (`agent working`, `agents 1 working, 2 finished`). A chat whose
last turn failed gets a line of its own with the reason. Liveness comes from
the daemon, which holds each agent process; if the daemon cannot be reached the
recorded PID is checked instead and `liveness_source` says `pid`.

An agent's `state` is one of:

| state | meaning |
| --- | --- |
| `working` | alive and mid-turn: thinking, streaming, or running a tool |
| `stalled` | alive and mid-turn, but nothing has moved for 10 minutes. Suspected stuck, not proven: a long silent tool such as a 15-minute build reads the same. Only reported when the daemon probed the agent itself, never on the recorded-PID fallback |
| `awaiting_input` | alive and blocked on a person: a permission prompt, a question, a plan to approve, or a fresh chat with no task yet |
| `finished` | the last turn completed successfully (idle, or exited) |
| `failed` | the last turn ended in an error, or the daemon marked the session failed (even if its last turn succeeded) |
| `stopped` | not running, and the last turn did not finish |

`status --json` (`schema_version` 2; version 1 had no `stalled` state, so a consumer that matched on the state list must handle it):

```json
{"schema_version":2,"generated_at":"2026-09-30T09:09:58Z","workspaces":[
  {"workspace":"fix-auth","repository":"my-app","status":"active","branch":"fix/auth",
   "has_upstream":true,"ahead":2,"behind":0,"additions":140,"deletions":8,"open_todos":0,
   "run_script":"stopped","state":"working",
   "pr":{"number":150,"state":"open","url":"https://github.com/o/r/pull/150","checks":"passing"},
   "pr_url":"https://github.com/o/r/pull/150",
   "sessions":[{"session_id":9,"thread_id":12,"kind":"claude","title":"Fix token expiry",
     "alive":true,"liveness_source":"daemon","state":"working",
     "last_activity":"2026-09-30T09:09:59Z","idle_seconds":0,
     "current_tool":"Bash: cargo test --all","turn_outcome":"running","turns":4,
     "pending_interactions":0,"queued_inputs":0,
     "pr_url":"https://github.com/o/r/pull/150"}]}]}
```

Fields that do not apply are left out rather than `null`. `sessions` lists every
live agent plus the three most recent stopped ones (live ones only, for an
archived workspace). `pr_url` is the workspace PR, else the newest PR an agent
opened in its chat (`gh pr create` output), so "is it done, and where is the PR"
needs no log search. `turn_outcome` is `running`, `success`, `failed`,
`interrupted`, or `unknown` (an older turn with no recorded end).

`archductor archcar attention` lists what needs you across every project and
workspace, most urgent first, one line per item with a glyph for its kind
(`?` agent asked, `!` session failed, `~` stalled, `+` task finished, `x`
checks failed, `o` open pull request, `*` diff ready, `.` idle). `--json` prints
the whole queue document. An empty queue prints `Nothing needs you`. See
[Running work in parallel](parallel-workspaces.md#knowing-which-workspace-needs-you).

`chat` prints one line per step: `user:` requests, `assistant:` prose, a tool
call as `Bash: cargo test --all` with its result clipped on the next line
(`-> ...`), `ERROR` for failed calls, `PROMPT` for a waiting permission prompt,
and thinking as a one-line marker. Clipped text ends in `...[+N chars]`; a busy
turn shows its request and last `--steps` (10) steps. `--full` turns clipping
off.

`chat --json` is JSON Lines: a `chat` record, then one `turn` record per turn.
The embedded `session.state` can now be `stalled`; this document's `schema_version` stays 1.

```json
{"type":"chat","schema_version":1,"workspace":"fix-auth","thread_id":12,"title":"Fix token expiry","provider":"claude","session":{...same as a status session...},"turns_total":4,"turns_shown":2,"other_threads":[11,10]}
{"type":"turn","turn":4,"started_at":"2026-09-30T09:07:24Z","outcome":"running","elided":3,"entries":[
  {"kind":"user","at":"2026-09-30T09:07:24Z","text":"run the tests","status":"running"},
  {"kind":"tool","tool":"Bash","text":"cargo test --all","status":"complete","result":"test result: ok. 3 passed"},
  {"kind":"error","tool":"Edit","text":"src/auth.rs","status":"failed","result":"File has not been read yet."}],
 "pr_urls":["https://github.com/o/r/pull/150"]}
```

Entry `kind` is `user`, `assistant`, `thinking`, `tool`, `prompt`, `error`, or
`event` (plans, background tasks, notifications). `truncated: true` marks a
clipped entry and `nested: true` a subagent's step. `archductor logs <ws>
--session` remains the raw provider stream.

## Archductors

Manager chats that belong to no workspace and watch the workspaces and chats
you assign ([guide](archductors.md)). Name an Archductor by id or name.

```sh
archductor archductor create "Release Captain" --workspace berlin --chat 13 \
  [--provider codex] [--message "first instruction"]
archductor archductor list [--json]
archductor archductor show "Release Captain" [--json]
archductor archductor watch "Release Captain" --workspace paris
archductor archductor unwatch "Release Captain" --chat 13   # or --all
archductor archductor pause "Release Captain"               # resume to undo
archductor archductor send "Release Captain" "status please"
archductor archductor chat "Release Captain" --tail 2
archductor archductor rename "Release Captain" Captain
archductor archductor delete Captain   # closes its chat; watched work untouched
```

## Schedules

A schedule runs a prompt at set times on this machine, in a new workspace each
time or in one chat. The desktop app has the same on its Schedules page.

```bash
archductor schedule create "Morning look" --every weekday --at 09:00 --repo app \
  --prompt "Look at yesterday's changes for bugs and fix the clear ones" --draft-pr
archductor schedule create "Inbox" --every hour --at :15 --chat 42 --prompt "Anything new?"
archductor schedule list                 # what runs next and when, and the last run
archductor schedule history "Morning look"
archductor schedule edit "Morning look" --every mon,thu --at 08:30
archductor schedule run "Morning look"   # now; its times stay as they are
archductor schedule pause "Morning look" # or --all for everything
archductor schedule resume --all
archductor schedule delete "Morning look"
```

- Only you can create, change, delete, run or resume a schedule. Agents, and
  requests over `POST /rpc`, may look and pause.
- A schedule cannot start "Ship it", and its agent is told not to merge
  anything. With `--draft-pr` a run opens a draft pull request when something
  changed.
- A schedule never has two runs at once: a time that comes while the last run
  is still at work is skipped. Over all schedules, two runs work at a time and
  the others wait. A run that waits for a usage limit or for your answer lets
  the others go first.
- The computer is not kept awake. A run that was due while it slept begins when
  it is back, up to 12 hours late, and only the latest one. Older ones are
  noted as missed.
- An agent that is still at work after three hours counts as stuck: it is
  stopped, the run has failed, and its workspace stays. Time that it waited for
  a usage limit or for you does not count.
- After three failures in a row a schedule pauses itself and tells you. It also
  does when its repository or chat is gone.
- Of the workspaces its runs made, the newest and the last five with changes
  stay. Older ones are archived. The folder is removed only when nothing in it
  is just on this computer and no pull request is open; notes in `.context` and
  files that git ignores do not count. A workspace whose agent worked again
  after the run stays, and so does one you started "Ship it" on.

## Repositories

```bash
archductor repo add ./my-app --name my-app --default-branch main
archductor repo list
archductor repo doctor my-app
archductor repo update my-app
archductor repo settings my-app export --output team.toml
archductor repo settings my-app export --local --output my-overrides.toml
archductor repo settings my-app import team.toml

archductor settings export --output app-settings.toml   # app-level, not repository
archductor settings import app-settings.toml
```

Against a remote daemon use `archductor archcar add-repository <path>` instead —
paths resolve on the daemon's filesystem.

## Workspaces

```bash
archductor workspace create my-app --name fix-auth --branch fix/auth --base main   # fetches, branches from origin/main
archductor workspace create my-app --from-issue 431
archductor workspace create my-app --from-pr 512
archductor workspace create my-app --from-linear PER-88      # needs LINEAR_API_KEY
archductor workspace create my-app --prompt "Add rate limiting to the public API"

archductor workspace list --active
archductor workspace rename fix-auth auth-expiry
archductor workspace duplicate fix-auth fix-auth-alt --branch fix/auth-alt
archductor workspace archive fix-auth                       # hide from the sidebar; disk untouched
archductor workspace restore fix-auth                       # back into the sidebar
archductor workspace delete fix-auth                        # remove the worktree and the local branch
archductor workspace delete fix-auth --keep-branch          # ...but keep the branch
archductor workspace discard fix-auth                       # archive + remove worktree + delete branch
archductor workspace timeline fix-auth --kind pr

archductor workspace branch fix-auth create feature/x
archductor workspace branch fix-auth checkout feature/x
archductor workspace branch fix-auth rename feature/y
archductor workspace branch fix-auth delete feature/x
archductor workspace branch fix-auth continue               # after its pull request is merged: a new branch from the latest base

archductor workspace link-dir frontend backend-api
archductor workspace linked-dirs frontend
archductor workspace unlink-dir frontend backend-api
```

Archive and delete are different things:

- **Archive** hides a workspace from the sidebar. Its record, chats, branch, and
  worktree all stay; it lives in History until `restore` brings it back. It
  stops the workspace's running sessions and does not remove or change the
  worktree or branch itself — only your repository's `archive` script, if you
  configured one, runs in it. (`--remove-worktree` is retired: it is ignored
  with a warning.)
- **Delete** removes the worktree from disk and drops the record, archived or
  not. Uncommitted changes go with it — a dirty or locked worktree is
  force-removed, and the command prints how many changes it discarded (or that
  it could not count them). The local branch goes too, so a deleted workspace
  leaves nothing behind in the repository; `--keep-branch` keeps it, and
  anything pushed to the remote is untouched either way. It stops the
  workspace's sessions first and refuses, naming the pid and command, if any
  other process is still working inside the worktree, since that process
  would recreate the directory. It checks the directory is gone before it
  reports success. `--keep-worktree` drops the record and leaves the files.
- **Discard** is archive plus removing the worktree plus deleting the branch,
  keeping an archived record in History. It overlaps `delete`, which keeps no
  record.

`archductor workspace delete` waits for the whole delete — stopping sessions,
removing the worktree, deleting the branch — and only then reports, so on a
large worktree (a `target/` or `node_modules/` tree) it can take a while. The
desktop app's delete is different: the daemon answers as soon as the workspace
has left the listings and does the disk work in the background, so the
workspace disappears immediately; if that background work fails before
anything is removed, the workspace comes back where it was.

`archductor workspace branch <workspace> continue [branch]` starts the next piece
of work in the same workspace once its pull request is merged. It makes a new
branch from the latest base and keeps the chats and the old branch. Without a
name, the new branch is the old one with a number: `fix/auth-2`. It refuses while
the pull request is not merged or the worktree has uncommitted changes. In the
app it is **New branch**, beside a merged pull request; the app also
refuses while an agent works, which this command does not check.

## Sessions

```bash
archductor session start fix-auth --kind codex --model gpt-5 --plan-mode
archductor session list fix-auth
archductor session send fix-auth --kind codex "Add a regression test"
archductor session send fix-auth --immediate "wrong file, stop"
archductor session attach fix-auth --print-pty-path
archductor session open fix-auth --kind claude --print-command
archductor session stop fix-auth

archductor archcar chat-threads fix-auth
archductor archcar chat-transcript <thread-id>
archductor archcar chat-projection <thread-id>          # the timeline the desktop draws, one line per card
archductor archcar chat-projection <thread-id> --full   # every body in full: command output, subagent reports
archductor archcar chat-projection <thread-id> --limit 150 # newest 150 top-level rows and their nested cards
archductor archcar create-chat fix-auth
archductor archcar close-chat <thread-id>
archductor archcar closed-chats fix-auth                # chats closed here, newest first
archductor archcar reopen-chat <thread-id>              # bring one back with its history
archductor archcar fork-chat <thread-id> --through-message-id <id>

archductor archcar queue list <thread-id>
archductor archcar queue edit <queue-id> <text>
archductor archcar queue remove <queue-id>
archductor archcar interactions list --all
archductor archcar interactions allow <id> --always
archductor archcar plan-mode <thread-id> --on

archductor archcar save-attachment <thread-id> ./screenshot.png
archductor archcar save-attachment <thread-id> ./dump.bin --label crash-dump.bin --kind file
```

`chat-projection` prints each card's title with a one-line preview. Rows a
subagent produced are indented under the Agent card that spawned it, and
backgrounded commands and agents appear as their own cards. Pass `--full` to
print bodies untruncated, for example to read a command's whole output. Pass
`--limit` to fetch the newest top-level rows; the header reports the total.

`save-attachment` copies a local file into the chat's attachment directory —
the same place the desktop composer puts a pasted image or file — and prints
the repo-relative `@` path to reference it with:

```
@.context/archductor/<thread-id>/screenshot-a1b2c3d4.png
```

It stores the file and prints that path; it does not send a message. Pass the
path to `session send` (or paste it into a chat) to put it in front of the
agent. `--label` overrides the stored filename and `--kind` (`file` or
`image`) overrides the type guessed from the extension. Attachments are capped
at 25 MiB.

## Running and checking

```bash
archductor run fix-auth               # the configured run script
archductor stop fix-auth
archductor logs fix-auth --run
archductor runs fix-auth
archductor archcar processes fix-auth # every process the daemon believes it owns

archductor archcar check-list fix-auth
archductor archcar run-check fix-auth test
archductor archcar check-log fix-auth
archductor checks fix-auth
```

## Reviewing

```bash
archductor diff fix-auth                        # unstaged
archductor diff fix-auth --uncommitted          # staged and unstaged, vs HEAD
archductor diff fix-auth --file src/auth.rs
archductor diff fix-auth --name-only
archductor archcar workspace-diff fix-auth      # everything vs the review base
archductor archcar workspace-diff fix-auth --ignore-whitespace
archductor archcar workspace-changes fix-auth --all
archductor archcar mark-viewed fix-auth src/auth.rs          # until the file changes; --undo takes it back

archductor conflicts fix-auth                   # sibling workspaces touching the same files
archductor archcar commits fix-auth
archductor archcar commit-diff fix-auth <sha>
archductor archcar commit-draft fix-auth        # suggested commit message
archductor archcar commit fix-auth "fix: token expiry" --stage-all

archductor review add fix-auth src/auth.rs --line 42 needs a test
archductor review add fix-auth src/auth.rs --line 42 --end-line 47 split this up
archductor review list fix-auth
archductor review resolve <id>

archductor todo add fix-auth "handle the 401 path"
archductor todo list fix-auth
archductor todo done <id>
archductor todo sync fix-auth                   # pull todos out of the agent's own list

archductor checkpoint create fix-auth "before the refactor"
archductor checkpoint list fix-auth
archductor checkpoint compare fix-auth <id>
archductor checkpoint restore fix-auth <id>
```

## Pull requests

```bash
archductor archcar push-branch fix-auth              # --force after a rebase (push with lease)
archductor pr create fix-auth --title "Fix auth" --draft
archductor pr create fix-auth --from-context         # title and body from the generated draft
archductor pr view fix-auth                          # re-reads GitHub: "checks: failing (19/20 passed, 1 failed)"
archductor pr checks fix-auth
archductor pr next fix-auth                          # the one step towards the merge, such as "Wait for the checks: build"
archductor pr next fix-auth --take                   # do it too, where no agent is needed: lost checks, a draft, the merge
archductor pr check-log fix-auth <check-url>         # why a GitHub Actions check stopped, and the end of its log
archductor pr rerun fix-auth <check-url>             # run that job again
archductor pr summary fix-auth --agent-prompt
archductor pr resolve-thread fix-auth <thread-id>
archductor pr reopen-thread fix-auth <thread-id>
archductor pr merge fix-auth --method squash          # refuses unless GitHub has the workspace's exact commit

archductor archcar pr-draft fix-auth
archductor archcar pr-readiness fix-auth
archductor archcar workflow-runs fix-auth            # GitHub Actions runs for the branch
```

## Layouts

```bash
archductor layout presets --repository my-app
archductor layout show wide
archductor layout set-default review --repository my-app
archductor layout delete custom-my-layout
```

## Service and remote

```bash
archductor service setup --listen 0.0.0.0:7420
archductor service install              # reinstall: keeps the installed listen address and environment
archductor service install --no-listen  # reinstall without the TCP listener
archductor service status
archductor service doctor
archductor service token --rotate
archductor service uninstall
```

Named access tokens are the credential to hand to someone (or something)
else: each has its own access level, optional expiry, and individual
revocation, where the shared `service token` is always full access and
rotating it revokes every client at once. Levels: `read` sees that the
daemon is up and what state the work is in (version, health, repository
and workspace listings, session and check status — a short allowlist whose
replies are rebuilt to ids, names, status, counts and timestamps only),
`manage` adds leaving todos and review comments for the owner, and
everything else is `full`. The table, with reasons and what the owner
might widen later, is in [docs/access-levels.md](../access-levels.md).
New tokens are `read` unless you say otherwise.

```bash
archductor token create --name laptop                 # read-only, no expiry
archductor token create --name ci --level manage --expires-days 30
archductor token list                                 # names and levels, never bodies
archductor token revoke ci                            # applies from the next connection
```

The daemon enforces the level before dispatch: a request above it is refused
with an error naming the level it needs, an unclassified request is refused
below `full`, and responses to sub-`full` connections are redacted. Revoking
a token also drops its open subscriptions. Revoking it or letting it expire
also forgets the phones it registered for notifications: an expired token's
phones stop receiving pushes within about a second, or as soon as the daemon
starts if it expired while the daemon was down. The local socket, SSH, and the
shared token stay full access.

`service doctor` answers for **the daemon**, not for your shell — the two differ
in exactly the cases worth diagnosing. It prints the PATH the service unit
recorded, every tool resolved against it, and on macOS a `file access` section:

```
file access:
     ok  /Users/you/Desktop
 DENIED  /Users/you/Documents
  Grant Full Disk Access to the archcar binary, then restart the daemon.
```

A `DENIED` root is macOS refusing the daemon, not a broken repository. Grant
Full Disk Access to
`/Applications/archductor-desktop.app/Contents/Resources/bin/archcar`, then
`launchctl kickstart -k gui/$UID/ai.perceo.archductor.archcar`.

If no daemon is running, the section is labeled *probed by this shell, not the
daemon* — your shell usually has access the daemon lacks, so treat that reading
as unproven. The command never starts a daemon to answer, because a daemon it
started would inherit your shell's access and report the wrong thing.

```bash
archductor remote connect ssh://you@server --label build
archductor remote list
archductor remote use build
archductor remote status
archductor remote import fix-auth --thread-id 12 --clone-into ~/src/my-app
archductor remote update --all --check   # every daemon's version and how it updates
archductor remote update build           # update one daemon in place and restart it
archductor remote disconnect
```

`remote update` works on any saved daemon without switching to it; see
[Running the daemon on a server](remote-daemon.md#updating-daemons) for what it
does per install channel, and `archductor archcar auto-update on` to let a
daemon keep itself current.

```bash
archductor archcar keep-awake           # is this Mac kept awake, and why
archductor archcar keep-awake off       # let it sleep; `on` turns it back on
```

While an agent is in the middle of a turn the daemon stops its Mac from going
to sleep when idle, with the app open or closed. The screen still turns off, and
closing the lid still sleeps. It lets go when the last turn ends or an agent
waits for you, and below 10% battery. It is on by default, and macOS only.

```bash
archductor archcar disk                 # what conversations and logs take up
archductor archcar disk free-up         # list what would be deleted
archductor archcar disk free-up --yes   # delete it and shrink the database
```

Once a day the daemon deletes by itself, and only this:

| What | When |
|---|---|
| Logs of programs that have ended, in **archived** workspaces | 30 days after the program ended, the log was last written and the workspace was archived |
| Logs of **deleted** workspaces | 30 days after the workspace was deleted, and 30 days after they were last written. The deletion date is written down when a workspace is deleted; a log without one is never deleted by itself |
| Answered or withdrawn agent questions of **archived** workspaces | 30 days after they were settled, and 30 days after archiving. Those of a deleted workspace go when it is deleted, with its chats |
| `desktop.log`, left by the desktop app before this one | 30 days after it was last written |

It does not touch anything of an active workspace. In an archived one the newest
log of each kind stays, and so does the log of a session whose conversation was
recorded nowhere else.

`free-up` (or **Settings → Advanced → Free up space**) goes further, and says
first what goes. It deletes the same things from active workspaces too, again
only after 30 days, logs of that age that no workspace knows, and the raw copies
of what an agent's CLI sent, which are kept to look into faults and never shown. Then it writes the database file
afresh, which is the only way it gets smaller the first time. That last step
waits until no agent is in the middle of a turn, gives way if one starts, and
needs free space of about twice the database's size. Afterwards the file shrinks
by itself.

Neither ever deletes chat messages, attachments, drafts, notes, files, branches
or commits.

## MCP and skills

```bash
archductor mcp serve --profile session
archductor mcp register --client claude
archductor mcp unregister
archductor mcp status fix-auth
archductor mcp setup

archductor archcar skills
archductor archcar skill-catalog
archductor archcar install-skill <name>
archductor archcar sync-plan
archductor archcar sync
```

## History and import

```bash
archductor history list --workspace fix-auth
archductor history show <process-id>          # saved messages; `chat --session <id>` for the whole conversation
archductor import conductor --source <path>   # migrate from a Conductor setup
archductor open fix-auth --editor cursor      # open in an editor
```

## Achievements

```bash
archductor archcar achievements            # earned badges and the discovery score
archductor archcar achievements --locked   # also list badges with no tier yet
archductor archcar achievements --names    # also list the workspace-name pool
```

Every number is derived on demand from what the connected daemon already keeps,
so a remote connection shows that machine's achievements. `--locked` does not
spoil secret badges: they stay hidden until their first tier is earned, and only
a count of them is shown. `--names` marks each generated workspace name `[x]`
once it has been used on that daemon; custom names do not count. In the desktop
app, the same page is the trophy button in the sidebar.

## Scripting notes

- Most `archcar` commands print JSON-shaped responses, so `jq` works. The
  product verbs print human text.
- Exit codes are meaningful. `service setup` in particular exits non-zero when
  the daemon did not come up, so provisioning scripts can trust it.
- Set `ARCHDUCTOR_ARCHCAR_REMOTE` and `ARCHDUCTOR_ARCHCAR_TOKEN` in a CI job to
  target a daemon without writing a profile to disk. Environment wins over the
  saved profile.
- `archductor archcar stdio-proxy` is what an `ssh://` client runs on the far
  side. It is not something to invoke by hand.
