# Archductor for iOS

A native SwiftUI client for the archcar daemon. Design:
`docs/superpowers/specs/2026-09-20-ios-mobile-app-design.md`.

## Layout

- `ArchcarKit/` — SwiftPM package with all protocol, transport, pairing, and
  state logic. Builds for macOS as well as iOS, so `swift test` runs on the
  host without a simulator.
- `Archductor/` — the SwiftUI app target. Views and platform integration only.

## Theme

Every colour, spacing step, radius and text style comes from the desktop app's
theme tokens (`crates/rune-desktop/src/theme`). `make ios-theme` rewrites
`Theme.swift` from them, and the desktop's own tests fail when the file is
stale. Views name roles from `Views/Theme/DesignSystem.swift` (`content`,
`textMuted`, `accent`) and never carry a colour value. The phone draws the
desktop's type scale at its "UI font size" setting of 15.

## Protocol notes

The daemon serves **one request per connection**: it reads a single line after
the token, answers it, and closes. `Subscribe` is the exception — that
connection stays open and carries the event stream. `DaemonSession` is built
around that split, and the live-daemon test suite is what keeps it honest.

## What is kept

A SwiftUI view's `@State` goes with the view, so nothing worth coming back to
lives there. Each workspace's stores, open section, scroll positions, drafts
and unsaved edits are in its `WorkspacePaneState`; the shell's own place is in
`ShellState`. A view that comes back draws what is there and refreshes behind
it.

`DaemonCache` keeps the last answers and those places across launches, in one
directory per paired machine under Application Support. The files use complete
file protection, so they are unreadable while the phone is locked, and stay out
of backups. Each directory is capped at 24 MB, least recently used first out,
and is deleted when its machine is forgotten or its address starts answering as
another daemon. Tokens stay in the Keychain. Terminal output, commands being
typed and the settings file are never written.

## Speed and motion

Every request is a round trip over a phone's link, so a screen's requests go
out together, and a reply streaming in is one refetch at a time rather than one
per event. A chat reads its newest 100 rows (`ChatStore.window`); "Show earlier
messages" adds the ones before.

Transitions are in `Views/Motion.swift`, with the durations of
`Theme.Motion`. State changes at once and only the drawing follows, so nothing
waits for an animation. With Reduce Motion on, what would slide fades instead.

## Tests

```sh
make ios-test          # ArchcarKit, including the live-daemon suite
```

The live-daemon suite boots `target/debug/archcar` against a temporary
`XDG_DATA_HOME`/`XDG_STATE_HOME`, so it never touches your real database. It
fails loudly if that binary is missing rather than skipping, because it is the
protocol-drift guard.

UI tests run on a simulator:

```sh
cd ios && xcodegen generate
xcodebuild -project Archductor.xcodeproj -scheme Archductor \
  -destination 'platform=iOS Simulator,name=iPhone 17' test
```

`VisualTourUITests` walks every screen against a live daemon and attaches a
screenshot of each one, which is how a look is reviewed — no assertion says
anything about a colour. It reads only: it opens panels that already exist and
never creates, archives, or sends anything.
Set `TEST_RUNNER_ARCHDUCTOR_UITEST_APPEARANCE=light` for the light theme; it
defaults to dark, as the app does. Point it at a scratch daemon if the images
will be shared: Settings lists the machines on the daemon's tailnet.

```sh
TEST_RUNNER_ARCHDUCTOR_UITEST_ADDRESS=127.0.0.1:7420 \
TEST_RUNNER_ARCHDUCTOR_UITEST_TOKEN="$(cat ~/.local/state/archductor/archcar.token)" \
TEST_RUNNER_ARCHDUCTOR_UITEST_WORKSPACE=<a workspace on that daemon> \
xcodebuild -project Archductor.xcodeproj -scheme Archductor \
  -destination 'platform=iOS Simulator,name=iPhone 17' \
  -resultBundlePath build/tour.xcresult \
  -only-testing:ArchductorUITests/VisualTourUITests test

xcrun xcresulttool export attachments --path build/tour.xcresult \
  --output-path /tmp/tour     # names are in the manifest.json it writes
```

`LiveDaemonUITests` pairs the real app with a real daemon, creates a chat on
it, and renders a transcript. It skips unless you point it at one; `xcodebuild`
only forwards variables prefixed with `TEST_RUNNER_`:

```sh
TEST_RUNNER_ARCHDUCTOR_UITEST_ADDRESS=127.0.0.1:17420 \
TEST_RUNNER_ARCHDUCTOR_UITEST_TOKEN=smoke-token \
TEST_RUNNER_ARCHDUCTOR_UITEST_WORKSPACE=phone-check \
xcodebuild -project Archductor.xcodeproj -scheme Archductor \
  -destination 'platform=iOS Simulator,name=iPhone 17' \
  -only-testing:ArchductorUITests/LiveDaemonUITests test
```

`SafeAreaUITests` takes the same variables. It checks where Changes, the
terminal and Settings sit against the screen's edges, their bars and the
keyboard, upright and on both sides. Its workspace needs a changed `main.rs`
whose diff is a few lines long.

`StatePersistenceUITests` takes them too, plus
`TEST_RUNNER_ARCHDUCTOR_UITEST_OTHER_WORKSPACE`. It leaves screens, turns the
phone, and ends and reopens the app, and checks that each comes back where it
was. Its workspace needs a long chat and enough changed files to scroll.

The transcript test needs a seeded conversation. Rather than run a real agent,
insert `provider_events` rows straight into the daemon's database — the
projection reads them the same way either route — and pass
`TEST_RUNNER_ARCHDUCTOR_UITEST_CHAT`, `…_USER_LINE`, and `…_CARD_TITLE` to
match what you seeded.

## Putting it on a phone

```sh
xcrun devicectl list devices            # UDID of the plugged-in phone
make ios-device DEVICE=<udid> TEAM=<team-id>
```

This builds and installs the Release configuration: a Debug build's views
take far more stack, and a phone's main thread has little of it.

The phone must be unlocked for the install to launch. First launch may need the
developer trusted under Settings → General → VPN & Device Management.

`TEAM` decides how long the build lasts. A personal (free) Apple team signs
builds that stop opening after seven days. A paid Apple Developer Program team
signs against a provisioning profile good for a year, which is the difference
between a phone client you can rely on and one that dies mid-week:

```sh
security find-certificate -c "Apple Development" -p |
  openssl x509 -noout -subject          # OU=... is the team id
```

The app is useless until it can reach a daemon, which means the daemon needs a
listener it can dial: see `docs/guides/phone-access.md`.

## Security

The transport sends a bearer token in cleartext and every client shares one
identity. Only pair with a daemon you reach over Tailscale, WireGuard, or a
trusted LAN. `RotateRemoteToken` revokes every paired client at once.
