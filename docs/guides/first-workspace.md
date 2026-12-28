# Your first workspace

Goal: a repository registered, an agent working on its own branch, and a merged
pull request. Budget an hour the first time, mostly spent on the repository
settings in step 3 — that is the part that pays off on every workspace after.

## 1. Pick the right artifact

Releases ship two families of artifact with confusingly similar names. Getting
this wrong is the most common first-run problem.

| You want | Artifact | Contains |
| --- | --- | --- |
| The desktop app | `archductor-desktop-<version>-x86_64.AppImage`, `archductor-desktop_<version>_amd64.deb`, `archductor-desktop-<version>.x86_64.rpm`, `.dmg`, or the Windows installer | Electron UI **plus** bundled `archcar` and `archductor` sidecars |
| CLI and daemon only | `archductor-<version>-x86_64.AppImage`, `archductor-<version>-linux-x86_64.tar.gz`, Homebrew/Linuxbrew, AUR, or Nix | `archductor` and `archcar`, no UI |

`archductor-desktop` is the app; lowercase `archductor` is the command line. The
desktop installers are self-contained — they bundle Chromium, Node, and both
sidecars, so the target machine needs no Archductor-specific runtime libraries.
Only `git`, `gh`, and your agent CLIs have to exist on the host.

`archductor` with no subcommand prints help; it does not open a window. The
GUI is a separate executable that the installers put on your desktop menu.

If you install by hand, **copy `archcar` next to `archductor`**. The CLI
resolves the daemon as a sibling of its own executable before falling back to
`PATH`, so a lone `archductor` in `/usr/local/bin` will fail to start a daemon.

APT/DNF install both surfaces only when you install `archductor` and
`archductor-desktop`. Homebrew/Linuxbrew, the CLI AppImage, tarball, AUR, and
Nix install the CLI and daemon without the Electron desktop app.

## 2. Make the tools reachable

Archductor shells out to CLIs you have already authenticated. It stores no
credentials and proxies no API calls.

```bash
gh auth login          # required for anything PR-shaped
codex login            # or: claude auth login
archductor doctor      # environment check
archductor setup       # the same readiness probe the app's first-run gate uses
```

`setup` reports per-provider readiness. `--recheck` re-reads the process
environment first, which is what you want right after installing a tool in
another terminal.

Three providers can run as managed chat sessions: **Codex**, **Claude Code**,
and **Gemini CLI** (over the Agent Client Protocol). Aider, Amp, Copilot CLI,
Grok, OpenCode, and Cursor Agent are detected and listed by
`archductor archcar providers`, but this build does not launch them as
sessions. Shell sessions always work.

You do not need any agent CLI to get value out of the tool. Isolated worktrees,
the diff surface, checks, and the PR flow work with Shell sessions alone.

## 3. Register the repository

```bash
archductor repo add ./my-app --name my-app
archductor repo doctor my-app
```

`repo doctor` is worth reading rather than skimming. It tells you whether the
default branch, remote, and worktree parent directory are what you think they
are — all three are baked into every workspace created afterwards. On macOS it
also prints a **file access** section; see below.

### macOS: let the daemon read your code

macOS guards `~/Documents`, `~/Desktop` and `~/Downloads`. The daemon is
started by launchd, which makes it its own subject as far as those guards are
concerned: it inherits nothing from the desktop app and has no window to ask
you with, so it is refused silently. A repository in one of those folders
fails to add, and `repo doctor` marks the folder `DENIED`.

Archductor asks for the permission at first open, and the app's setup panel
walks you through it. To do it by hand:

1. **System Settings → Privacy & Security → Full Disk Access**
2. Add `/Applications/archductor-desktop.app/Contents/Resources/bin/archcar`
   (in Finder, `⌘⇧G` and paste that path). The desktop app's **Reveal daemon**
   button opens it for you.
3. Restart the daemon so it re-reads the grant:

   ```bash
   launchctl kickstart -k gui/$UID/ai.perceo.archductor.archcar
   ```

Confirm with `archductor service doctor`: every root should read `ok`.

Repositories outside those three folders need none of this, and neither does a
daemon on Linux — the permission does not exist there.

Then write the settings file. **Do this before creating workspaces**, because
a workspace copies configuration at creation time and it is faster to fix the
file than to recreate three workspaces.

```toml
# .archductor/settings.toml — committed, shared with the team

file_include_globs = """
.env
.env.local
"""

[scripts]
setup = "pnpm install"
run = "pnpm dev --port $ARCHDUCTOR_PORT"
test = "pnpm test"
lint = "pnpm lint"
```

Four things earn their keep immediately:

- **`setup`** runs once per new workspace. A fresh worktree has no
  `node_modules`, no `target/`, no `.venv` — nothing gitignored. Without a
  setup script every new workspace starts broken and you will blame the tool.
- **`file_include_globs`** lists gitignored files to copy from the main
  checkout into each new worktree. This is how `.env` reaches the workspace.
  It only ever copies gitignored files; tracked files come from Git.
- **`$ARCHDUCTOR_PORT`** is a stable per-workspace port. Use it in `run` or
  two workspaces will fight over 3000.
- **`test` and `lint`** become the workspace's checks, runnable from the
  Checks panel and from `archductor archcar run-check`.

The full schema is in [Configuring a repository](repository-settings.md).

## 4. Create the workspace

```bash
archductor workspace create my-app \
  --name fix-auth --branch fix/auth --base main
```

Or, in the app, from a prompt, a GitHub issue, a GitHub PR, or a Linear issue
(`--from-issue`, `--from-pr`, `--from-linear`, `--prompt`). Issue-sourced
workspaces seed the branch name and the first agent message from the issue,
which is worth more than it sounds when you create a dozen a day.

What you get: a Git worktree, a branch, a `.context/` directory for scratch
state, a reserved port range, and copied local files.

The branch starts from the remote's latest base, not your local copy of it.
Right before creating the worktree, Archductor fetches just that branch from
the remote (non-interactively, giving up after 20 seconds;
`ARCHDUCTOR_BASE_FETCH_TIMEOUT_SECS` changes that) and branches from
`origin/main`. Your local `main` is never moved. `--base main` (or whatever
the default branch is) also always resolves to `origin/main`, even when your
local `main` has commits the remote lacks; to start from that local work, push
it or pass another branch or a commit id that points at it. Other branches
passed by name use the remote copy unless the local branch has commits the
remote lacks. If the fetch fails — offline,
auth, timeout — the workspace starts from the last-fetched `origin/main` and
both the CLI and the app warn you that it may be behind; the warning is also on
the workspace timeline.

The naming rule that matters: **one workspace is one reviewable unit.** If two
changes should land as two pull requests, they need two workspaces. Multiple
chats inside one workspace are fine — they share the branch on purpose.

## 5. Start an agent

```bash
archductor session start fix-auth --kind codex
archductor session send fix-auth --kind codex "Fix the token expiry off-by-one in auth middleware"
```

In the app this is the Chat panel. Either way the message goes into a durable
queue owned by `archcar`, not into a terminal buffer — so it survives the app
restarting, and it is delivered when the agent is ready for it rather than
being typed into the middle of a running turn.

That queue behavior is the thing most worth understanding early; see
[Agent sessions](agent-sessions.md) for queueing versus steering, plan mode,
and permission prompts.

## 6. Review

```bash
archductor diff fix-auth                 # unstaged changes
archductor diff fix-auth --uncommitted   # staged and unstaged, vs HEAD
archductor diff fix-auth --commit <sha>  # one commit
archductor checks fix-auth
```

The daemon-level command inverts that default: `archductor archcar
workspace-diff <ws>` shows *everything against the review base* and takes
`--uncommitted` to narrow to working-tree changes. Use `archcar workspace-diff`
when you want the whole branch, `diff` when you want what you just typed.

In the app the Changes panel is the same data, and the number on the Changes tab
is always the number of files the panel lists, in whichever view it is showing:
"All changes" (everything since the branch forked, committed or not, including
untracked files but not Archductor's own `.context/`), "Uncommitted", or a
single commit. `archductor checks` counts the "All changes" list the same way. Review the diff in the app
rather than in your editor when you can: the panel also carries todos, local
review comments, sibling-workspace conflicts, PR checks, and GitHub PR
comments — and any of them can be pushed straight back into the agent's input
queue instead of being copy-pasted.

To read through a long list, filter it by path, and press "Viewed" on a file's
diff when you are done with it. The mark shows in the list and goes away by
itself when the file changes. The button beside it hides changes that are only
in spaces, and "Next comment" goes from one open review comment to the next,
across files.

Drag over the line numbers of a diff and press "+" to comment on those lines.
Open comments stand under their lines, and "Resolve" settles one. Agents have
tools for this too: they can read the open comments, leave their own, and mark
one as resolved once it is done.

The panel, an open diff, the PR strip and the sidebar's +/- badge keep
themselves current. The daemon watches each active workspace's files and git
state, skips anything `.gitignore` excludes (so a build writing to `target/` or
`node_modules/` costs nothing), and re-reads a workspace within about a second
of a burst of writes settling — whether the agent, your editor, or a terminal
made them. An idle workspace runs no git at all. `archductor archcar workspaces`
reads the same numbers. If a filesystem cannot be watched (or you set
`ARCHDUCTOR_DISABLE_GIT_WATCH=1` for the daemon), the daemon falls back to
re-reading every 15 seconds.

Sibling conflicts are the underrated one. If another in-flight workspace has
touched the same files, you see it here, before the merge.

## 7. Ship

```bash
archductor archcar push-branch fix-auth      # PR creation needs an upstream
archductor pr create fix-auth --title "Fix auth token expiry" --draft
archductor pr checks fix-auth
archductor pr merge fix-auth --method squash
archductor workspace archive fix-auth
```

`pr create --from-context` fills the title and body from the workspace's
generated draft — the summary, the tasks, per-agent contributions, check
results, and recorded risks. It is better than a hand-written stub when the
work spanned several sessions.

`pr merge` merges one exact commit. The workspace must be at the commit GitHub
has for the pull request, so push or pull first if they differ, and GitHub
refuses the merge if something is pushed in between. The app's **Merge** action
hands the agent the same pinned command, together with the checks of that very
commit; if GitHub cannot be reached it stops with an error instead. In a
repository with a merge queue, the pull request stays open here until GitHub
has really merged it.

Merge blockers are enforced by `pr merge`. Two are on by default, which
surprises people the first time:

| Rule | Default |
| --- | --- |
| `block_on_open_todos` | **on** |
| `block_on_open_comments` | **on** |
| `block_on_failed_checks` | off |
| `block_on_pending_checks` | off |

So an unfinished todo will refuse the merge until you close it or turn the rule
off:

```toml
[customization.merge_rules]
block_on_open_todos = false
block_on_failed_checks = true
```

Archiving hides the workspace from the sidebar and keeps everything: record,
transcripts, branch, and worktree. `archductor workspace restore` brings it
back. To reclaim the disk, `archductor workspace delete fix-auth` removes the
worktree and the local branch (add `--keep-branch` to keep the branch).

## When it goes wrong

Work down this list; it is ordered by how often it is the answer.

| Symptom | Check |
| --- | --- |
| Workspace launch fails immediately | An `env_file_refs` entry points at a file that does not exist. That is a hard failure by design — a missing `.env` should not silently produce a half-working workspace. |
| New workspace has no dependencies | No `[scripts] setup`, or setup failed. `archductor logs <workspace>`. |
| Agent starts and dies | The provider CLI is not on the daemon's `PATH`. `archductor setup`, and `archductor service doctor` if the daemon runs as a service. |
| Two workspaces fight over a port | The `run` script hardcodes a port instead of using `$ARCHDUCTOR_PORT`. |
| PR commands fail | `gh auth status`. Or the branch has no upstream — `archductor archcar push-branch <workspace>`. |
| Everything looks stale | `archductor archcar inventory-snapshot` forces a round-trip through the daemon; the client spawns it if it is not running. If that fails, `archductor service status` and `archductor service doctor`. |

`archductor archcar processes <workspace>` lists every setup, run, check, and
session process the daemon believes it owns, which is the fastest way to find
a process that outlived its session.
