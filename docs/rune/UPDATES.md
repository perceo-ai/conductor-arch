# Updates, packaging and releases of the Rune desktop app

How the Rune app (`crates/rune-desktop`) updates itself, how it is packaged
and signed, how a release is made, and how people on the Electron app get to
it. Work package WP-29; the plan it came from is in `PARITY.md`.

## What a person sees

- The app looks for a newer version 10 seconds after it starts and every
  6 hours, downloads it in the background and checks it.
- When it is ready, and no agent or run script is live in any workspace, a
  toast offers "Restart to update". It stays until answered. Closing it is
  "not now" for that version, on this run and later ones.
- While anything is running the toast stays down. If an agent starts after
  the toast went up, pressing the button says so and does nothing else.
- Settings > Advanced > App updates always shows where things stand and is
  the way back to an update whose toast was closed.
- An update that fails a check is never installed and is said out loud,
  once, with what to do: not signed by Archductor, damaged in transit, or
  older than a release this copy has already seen.
- A copy that cannot replace itself (a Debian package; an app in a folder
  it may not write to) is offered "Download" instead of a restart.
- A build from source does not update. Settings says so and still reports
  the latest version, which it asks the background service for.

## How it works

| Part | Where |
| --- | --- |
| When to offer, what the states are | `src/domain/updates.rs` |
| The feed's address, the release key, the Apple team, every timing | `src/os/updater/identity.rs` |
| The macOS, Linux and Windows backends | `src/os/updater/platform.rs` |
| Telling one failure from another | `src/os/updater/verdict.rs` |
| What the executable does when the updater starts it | `src/os/updater/helper.rs` |
| The toast and its buttons | `src/os/updater/prompt.rs` |
| Words | `src/strings/updates.rs` |

The updater is Rune's `rune-update`. The feed is one JSON file,
`archductor-desktop-update.json`, on the latest GitHub release. Each
download it lists carries an Ed25519 signature over the app, channel,
version, size, digest and the feed's sequence number. The app has the public
key compiled in and accepts nothing else; nothing at run time can change the
feed's address or the key.

- **The sequence must rise.** The app remembers the highest sequence it has
  accepted and refuses a lower one, so an old release cannot be served again.
  The release workflow uses the time of signing.
- **macOS** also requires the downloaded app to be signed by Archductor's
  Developer ID team and to pass Gatekeeper.
- **Rollback.** A helper (the app's own executable) swaps the versions and
  starts the new one. If the new one has not drawn a frame in 45 seconds on
  macOS and Windows, the old one is put back. On Linux the wait is fixed at
  5 seconds by the pinned Rune revision; see "Known limits".
- **The background service and the command line tool** ship inside the app
  and are not stopped by an update: the service owns every running agent.
  After the app has updated, Settings > Host setup offers to restart the
  service onto its new version, which it refuses while a turn is running.
- **Failures are typed.** Which check refused, and what the updater was
  doing at the time, decide what the person is told. No code reads the text
  of an error.

## Packaging

`scripts/rune-package.sh` packages an already built executable with
`rune bundle`. Names are the Electron app's, so an install is the same app
to the system: bundle id `ai.perceo.archductor`, executable and Linux
package `archductor-desktop`.

| System | Files | Updates by |
| --- | --- | --- |
| macOS (Apple silicon) | `Archductor.app`, `archductor-desktop-macos-aarch64.app.zip`, `.dmg`; Developer ID signed, hardened runtime, notarized and stapled | the zip |
| Linux x86-64 | `archductor-desktop-linux-x86_64.AppImage`, `archductor-desktop_<version>_amd64.deb` | the AppImage replaces itself; the deb is told and linked |
| Windows x86-64 | `archductor-desktop-windows-x86_64.zip`, `...-setup.exe` | the zip |

The service and the CLI go to `Contents/Resources/bin` (macOS),
`usr/share/archductor-desktop/bin` (Linux) and beside the executable
(Windows). `src/daemon/sidecar.rs` looks in the same places.

## Making a release

The `Rune Desktop Release` workflow builds all three systems, signs and
notarizes the macOS app with the same secrets the Electron release uses,
and signs the feed with `RUNE_UPDATE_SIGNING_KEY`. It is started by hand:

- `publish` off (the default): installers and feed are kept as workflow
  artifacts. Nothing is attached to a release.
- `publish` on: they are attached to the existing release for `v<version>`,
  the feed last.

The Mac package is built by a workflow of its own, `Rune Mac Package`, which
the release workflow starts and waits for. GitHub sometimes has no Mac machine
and cancels the job after 15 minutes; `scripts/mac-package.sh` then runs it
again, up to 20 times, and stops at any other failure. If it still ends without
a package, rerun the failed jobs of the release run: what is finished is kept.

Until the switch-over (WP-30), a `v*` tag still publishes the Electron app,
and both apps name their Debian package the same, so do not publish both to
one release. At the switch-over this workflow takes the tag trigger.

The signing seed never leaves the secret: the signing tool reads it from
the environment, and no script prints it or passes it as an argument.

## Proving it

`scripts/rune-update-proof.sh`, run by the `Rune Update Proof` workflow on
macOS, Linux and Windows, builds the real app at two versions against a feed
served on the machine and signed with a key made for the run. It checks that
the older version installs the newer and starts it with the background
service still running, and that a feed signed with another key, a changed
download, an app from another team (macOS) and an older feed are refused.
It never uses the release key or a published feed. The test feed and key are
compiled into the two throwaway builds.

## People on the Electron app

The Electron app does not update itself into the Rune app. Its updater reads
Electron's own feed files and installs Electron's own installer types (an
NSIS installer on Windows), which the Rune release does not produce. The
step is by hand, once:

1. Download the Rune build for your system from the release page.
2. Install it as you installed the old one. On macOS, drag it over the old
   `Archductor.app`. On Linux, replace the AppImage or `dpkg -i` the deb. On
   Windows, uninstall "Archductor" from Apps & features, then run the setup
   program.
3. Start it. Workspaces, chats, settings and running agents are untouched:
   they belong to the background service and its files, not to the app.

From then on the app updates itself. The last Electron release must say this
in its notes and in the app (its update notice already links to the release
page). See "Open decisions" for doing it automatically.

## Known limits

- **Linux gives a new version 5 seconds to draw.** The wait is not
  configurable at the pinned Rune revision. A slow first start after an
  update is rolled back to the old version, which is safe but leaves the
  update not installed. Raise it when Rune allows.
- **Linux needs the system's `libssl`** (3 or 1.1) for the updater. Without
  it, update checks fail and say so; the app runs.
- **No rpm.** `rune bundle` does not make one. Fedora and openSUSE use the
  AppImage.
- **The deb declares no dependencies.** `rune bundle` has no setting for
  them; `git`, `gh` and `openssh-client` are checked by the app's setup
  screen instead.
- **Windows files are not Authenticode signed**, as today. The feed
  signature and digest are what protect an update.
- **The Windows executable has no icon of its own yet**; the installer's
  shortcuts carry it.
- **Apple silicon and x86-64 Linux and Windows only**, as today.

## Open decisions

- **Automatic hand-off from Electron.** `rune-update` can read Electron's
  feed format, and Electron's updater could be served the Rune AppImage and
  macOS zip under its own feed names. Windows would still need an NSIS
  installer. Worth doing only if the manual step is not acceptable.
- **Install on quit.** Off: an update is installed when the person says so.
