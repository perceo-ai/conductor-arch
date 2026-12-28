# Running work in parallel

The whole product exists for this case. One workspace is a nicer terminal;
five at once is the reason to install anything.

## Why worktrees instead of branches

Switching branches in one checkout mutates shared state: the working tree, the
index, `node_modules`, the dev server, the agent's idea of what it just wrote.
An agent that is mid-turn when you switch branches produces garbage, and you
find out at review time.

A Git worktree gives each branch its own directory backed by the same object
store. No stashing, no rebuilding when you switch, and an agent can keep
running in one workspace while you review another. The cost is disk and one
dependency install per workspace, which is what `[scripts] setup` is for.

## The four things that collide

Parallel workspaces break in exactly four ways. All four have a fix.

### 1. Ports

Every workspace gets a reserved block of ports. Allocation starts at **42000**,
hands out **10 ports per workspace** by default, skips blocks already claimed
by another workspace, and skips blocks where the ports are actually in use.
`$ARCHDUCTOR_PORT` is the base of the block.

```toml
[scripts]
run = "pnpm dev --port $ARCHDUCTOR_PORT"

[customization.workspace_defaults]
port_block_size = 20   # if one workspace runs app + api + db + worker
```

Derive the rest of your services from the base rather than hardcoding:

```bash
API_PORT=$((ARCHDUCTOR_PORT + 1))
DB_PORT=$((ARCHDUCTOR_PORT + 2))
```

If two workspaces fight over a port, the `run` script hardcoded one. There is
no other cause.

### 2. Gitignored local files

A new worktree contains tracked files only. Your `.env`, your local config,
your certificates — none of it is there.

Two sources of copy patterns, and they are **combined, not ranked** — the
patterns from both are concatenated and matched against the repository's
gitignored files:

| Source | Behavior |
| --- | --- |
| `.worktreeinclude` in the repository root | Its lines are added to the pattern list |
| `file_include_globs` in `.archductor/settings.toml` | Its globs are added too — having a `.worktreeinclude` does not disable it |
| Neither configured | Nothing is copied. `.env*` is scaffolded into a new `settings.toml`, but it is not a runtime fallback |

Lines starting with `!` or `#` in `.worktreeinclude` are discarded, so
gitignore-style negation does not work — once a pattern matches, the file is
copied.

Only gitignored files are ever copied. Build output and dependency directories
are not — reproduce those with `[scripts] setup`, which is both faster and
correct.

If a workspace genuinely cannot start without a file, list it in
`env_file_refs`. That turns a missing file into a launch failure with a clear
message instead of an application that boots with empty configuration.

### 3. Two agents editing the same file

Nothing stops it, and nothing should — sometimes it is what you want. What the
tool does is tell you before you merge.

The Changes panel shows **sibling conflicts**: other in-flight workspaces that
have touched files you also touched.

```bash
archductor conflicts <workspace>
```

Check this before opening the PR, not after CI turns red. When two workspaces
do overlap, the usual fix is to merge the smaller one first and rebase the
other, not to try to coordinate the two agents.

There is a lighter-weight version of the same signal inside one workspace:
declare what a session is meant to touch and get an advisory warning when two
sessions overlap.

```bash
archductor archcar session-areas <workspace> <session-id> --area src/auth
archductor archcar overlaps <workspace>
```

### 4. You

The binding constraint on parallel agent work is review capacity, not machine
capacity. Four workspaces producing diffs faster than you can read them is
worse than two, because unreviewed agent output accumulates into a merge
problem you cannot delegate.

Practical ceiling for one person: roughly as many workspaces as you can hold
the intent of at once. That is usually three to five.

## Moving between workspaces

Keyboard, in the app. These are the ones worth learning:

| Keys | Action |
| --- | --- |
| `mod+1` … `mod+9` | Jump to workspace 1–9 |
| `mod+alt+↑` / `mod+alt+↓` | Previous / next workspace |
| `mod+shift+u` | Next chat that needs you: agents that asked, failed or got stuck, then replies you have not read |
| `mod+k` | Command palette |
| `mod+n` | New workspace |
| `mod+l` | Focus the chat input |
| `mod+enter` | Send immediately (steer the running turn; ACP agents get it next, when the turn ends) |
| `mod+shift+d` | Changes / diff |
| `mod+shift+p` | Create or refresh the pull request |
| `mod+j` | Toggle the terminal panel |
| `mod+/` | Full shortcut list |

`mod` is Cmd on macOS, Ctrl elsewhere.

Rebind them in **Settings → Shortcuts** in the app. Overrides are stored
per-machine in the renderer's local preferences, not in
`.archductor/settings.toml` — a keymap is a personal choice and should not
travel with the repository. The override format is `action = chord`, one entry
per line or separated by `;` or `,`:

```
palette = mod+shift+k
terminal = mod+`
```

Every chord must include a modifier. Assigning a chord that another action
already holds clears the old binding rather than leaving the keymap ambiguous.

`customization.view.keybindings` exists in the settings schema and core surfaces
it as a repository view default, but the Electron app does not read it yet;
Settings is the working path today.

## Knowing which workspace needs you

With several workspaces running, the question is not "what is each one doing"
but "which one should I look at next". The **Attention** page answers it: one
ranked list across every project and workspace, most urgent first. It is a top
level page in the desktop app (not inside a project), an **Attention** tab in the
iOS app, and `archductor archcar attention` in the CLI (`--json` for the whole
document; an empty queue prints `Nothing needs you`).

Items, most urgent first (session failed and stalled share a rank, so they interleave by workspace name):

| Kind | Means |
| --- | --- |
| agent asked | an agent is blocked on a permission prompt, question, or plan |
| session failed | an agent's last turn ended in an error, or the session died with a turn still open — killed, an unexpected exit, or a daemon restart (the headline says which). A chat that was never prompted, and a turn you interrupted yourself, raise nothing |
| stalled | an agent is alive and mid-turn but has shown no progress for 10 minutes |
| task finished | a background task reached a terminal state in the last 24 hours (a task whose timestamp cannot be parsed is kept, not dropped) |
| checks failed | a PR's checks are reported as failing |
| open pull request | a PR for the workspace is open and waiting on review (this does not read review comments or merge blockers) |
| diff ready | a workspace has changes and its agent has finished with nothing queued |
| idle | a live agent finished its turn and has nothing queued: a free lane (an exited session does not count) |

The queue is derived on demand, never stored. The sweep behind it is not cheap
(several git calls per active workspace), so the daemon serves one derivation to
every surface for a few seconds, and drops it the moment anything could have
changed the answer: a request that changes something, or an event — a turn
ending, a session dying, a question asked or answered, a background task or
chat queue moving. So a surface that has just acted always reads a fresh
queue.

Within a rank the order is total and stable (workspace, repository, session, then headline), so the list does
not shuffle between refreshes. Archived workspaces never appear.

**Stalled means suspected stuck, not proven.** The threshold is a fixed 10
minutes of silence. A long quiet tool, such as a 15-minute build, trips it
although nothing is wrong. Stalled is only reported when the daemon probed the
agent directly, so a daemon restart does not mark every agent stalled.

Things to know:

- The queue is **daemon-local**: it covers the daemon your client is pointed at,
  not every host you have paired.
- It works whether or not anything is orchestrating. It is derived from
  workspace state and needs no AI; nothing acts on it for you yet.
- Reopening the page always refetches, because three kinds are decided by the clock.
- The desktop fetches only while the page is open, refetches (after a 2 second
  settle) on daemon events, and has a Refresh button and an "as of" line. A row
  whose workspace is not known does not navigate.
- The iOS tab loads when it appears, when you switch daemon, and on
  pull-to-refresh. It does **not** refresh on daemon events; the desktop does.
  That gap is deliberate, because building the queue is expensive.
- Cost grows with the number of active workspaces, since each one runs git
  commands. On a heavily loaded machine with 30 workspaces one call took 10 to
  14 seconds.

## Arranging the sidebar

- **Order.** Drag a workspace up or down in its list, or use **Move up** and
  **Move down** under **Arrange** in its right-click menu. Pinned workspaces stay above the
  others. A workspace made after you arranged a list comes first in it.
- **Sections.** Right-click a workspace → **Arrange** → **New section…** makes a section of
  your own above the repositories. It takes workspaces from any repository: drag
  them onto it, or pick it in the same menu. **Back to its repository** takes one
  out again, and removing a section puts all of its workspaces back.
- **Several at once.** Command-click (Ctrl-click on Linux and Windows) adds or
  removes a workspace, Shift-click takes everything in between, and Escape lets
  go. Right-click any of them, or use the bar at the foot of the sidebar, to pin,
  file, archive or delete them together. Archiving can be undone from its
  message; deleting asks once and names every workspace. Dragging one of them
  drags them all.

Sections and order are kept on this device for each machine you connect to, as
pins are. The command line and the iPhone app do not show them. Repositories
themselves and your sections cannot be dragged; move a section with its menu.

## Workspace panes and splits

The workspace view is one or two panes, and a pane shows exactly one
workspace. There is no tab strip: the sidebar is the workspace list. Clicking a
workspace there (or jumping with `mod+1`…) shows it in the focused pane, or
focuses the pane that already has it. Each workspace comes back on the chat it
was last on, and every chat keeps its own unsent draft.

To see two workspaces at once, split:

- Drag a workspace from the sidebar onto the right or bottom edge of the
  workspace view, or
- right-click a workspace in the sidebar → **Open in Split Right** /
  **Open in Split Down**.

There are at most two panes. With two open, dropping a workspace on the middle
of a pane shows it there; dragging one pane's workspace (by the grip in its
header) onto the other pane swaps them. The **✕** beside that grip closes the
pane and collapses the split, as does **Close** in the sidebar's right-click
menu.

One pane is focused at a time — it is the workspace the sidebar highlights.
Clicking anywhere in a pane focuses it, and keyboard shortcuts (new chat, close
chat, review, terminal, changes…) act on the focused pane only. Both panes stay
live: a chat on screen in either pane counts as read, and a turn finishing in
the pane that is not focused still chimes, even with **Quiet for the chat on
screen** on.

Panes survive a restart: the app reopens with the same workspaces, split,
focused pane, and each workspace's last chat. They are saved per daemon in the
renderer's local preferences — like pins and keybindings, what you keep on
screen is your view, not workspace state — so switching daemons in **Clients**
swaps to that daemon's own saved panes, and a workspace deleted in between
simply does not come back. Unsent drafts do not survive a restart.

In a split, the panels around the chat — Files, Changes, Checks, the
terminal, the PR bar — show only in the focused pane; the other pane is a
plain chat column, so neither conversation gets squeezed. Click a pane and the
inspector (and, side by side, some extra width) follows. Both panes share one
panel layout (see below), so edit layouts from the focused pane. The CLI has no
pane equivalent: it has no long-lived view to split.

## Layouts

Four built-in layouts, because "review three diffs" and "watch a long agent
run" want different screens.

| Preset | Shape | Use it for |
| --- | --- | --- |
| **Code** | Chat centre, inspector right (Summary / Files / Changes / Checks), PR strip, terminal dock | Default. Driving one agent. |
| **Wide** | Files left, chat centre, inspector right, terminal along the bottom | Wide monitors; keeping the file tree visible. |
| **Review** | Files left, **Changes** centre, chat demoted into the right stack | Reading a finished diff. Chat is still there, just not the focus. |
| **Watch** | Terminal centre, chat bottom, Summary + Checks right | Long-running agent work or a flaky test loop. |

Built-ins are immutable. Dragging, hiding, or resizing a panel while one is
active forks it once into `<name> edited`, so `Code` always survives as a
recovery baseline. Preset definitions sync through `archcar`; which preset is
active and how wide your regions are stay local to the device — the same
layout should not follow you onto a laptop with a different screen.

```bash
archductor layout presets --repository my-app
archductor layout show wide
archductor layout set-default review --repository my-app   # writes settings.toml
archductor layout delete custom-my-layout
```

`set-default` writes `customization.view.default_layout_preset` into the
committed `.archductor/settings.toml`, preserving the other keys. It is a team
decision, so it belongs in the committed file.

## Splitting and joining work

**Fork a chat** when an agent's conversation is worth branching — you want to
try a second approach from message 40 without losing the first.

```bash
# Second chat, same workspace and branch:
archductor archcar fork-chat <thread-id> --through-message-id <id>

# Second chat in a new workspace, branched off the source branch:
archductor archcar fork-chat <thread-id> --through-message-id <id> \
  --new-workspace --workspace-name try-b --workspace-branch try/b
```

The fork carries the conversation up to that point, so the new agent starts
with the context instead of a summary of it. In the app, every finished turn
ends with a line that says how long the agent worked and has a **⋯** menu:
**Copy last message**, **Fork to new chat** and **Fork to new workspace**.

An Archductor cannot be forked, from the app or the command line. Its turns
show the time and can be copied.

**Link workspaces** when one needs to read another's checkout — a frontend
workspace that needs the backend branch that is still in flight. The target
workspace is symlinked into `.context/linked-directories/<target>`.

```bash
archductor workspace link-dir frontend backend-api
archductor workspace linked-dirs frontend
```

Both workspaces must be active. This is a read path for agents and build
tooling; it is not a substitute for multi-repo projects, which the product
model does not have (one project wraps one repository).

**Duplicate a workspace** when you want the same starting point twice:

```bash
archductor workspace duplicate fix-auth fix-auth-alt --branch fix/auth-alt
```

## Testing the change in your real environment

Some setups only exist in the main checkout — a simulator, a docker-compose
stack, a seeded database. Spotlight testing applies one workspace's tracked
changes onto the root checkout so you can exercise them there, and reverts
cleanly afterwards.

```toml
spotlight_testing = true
```

```bash
archductor archcar spotlight-start <workspace>
archductor archcar spotlight-status <workspace>
archductor archcar spotlight-stop <workspace>
```

It requires a clean root working tree and refuses if the workspace has no
tracked changes. One repository has at most one active spotlight session;
starting a second stops the first. A checkpoint is taken before the patch is
applied.

## Workspace names

When you do not name a workspace, it gets a city name (`madrid`, `lisbon`, …)
picked from the ones not currently in use, rather than `workspace-3`. Names are
how you find things a week later, so this matters more than it looks.

```toml
[customization.naming]
workspace_name_style = "city"   # any other value falls back to workspace, workspace-1, …

[customization.workspace_defaults]
branch_prefix = "pk"            # default "lc"; issue workspaces become pk/gh-issue-431
```

Explicit `--name` and `--branch` always win over both.
