# Reach Archductor from your phone

The iOS app in `ios/` is a client of an archcar daemon, the same way the desktop
app is. It lists your workspaces with live status; driving agents, reviewing
changes, and notifications arrive in later phases.

## Before you start

The daemon must listen on an address your phone can reach, and the token it
hands out travels **unencrypted**. Anyone who can reach that port and holds the
token can run commands on that machine, read the repository, and push branches.

Only do this over Tailscale, WireGuard, or a LAN you trust.

## Enable phone access

Install the background service with a listen address:

```sh
archductor service install --listen 0.0.0.0:7420
archductor service status
```

`status` reports the address the daemon is serving. If you run `archcar` by
hand instead, set `ARCHDUCTOR_ARCHCAR_LISTEN=0.0.0.0:7420` in its environment.

The address is saved next to the token (`archcar.listen` in the state
directory), not only inside the service definition, so **every** daemon on the
machine serves it — including the one the desktop app spawns for itself. That
matters because only one daemon can hold the local socket: whichever starts
first wins, and before the address was saved outside the unit, remote access
worked only when the installed service happened to win that race.

A daemon binds the port once, at startup. So a daemon that was already running
when you installed the service keeps serving nothing until it exits: **quit and
reopen the desktop app** after enabling phone access. `service install` says so
in a warning when it detects that case.

## Pair the phone

1. Desktop app → Settings → **Pair a phone** → **Show pairing code**. The card
   says up front whether this machine is reachable, and what to fix if not. The
   code opens in its own window because it carries a live token.
2. In the iOS app: More → Pair a daemon → Scan pairing code.
3. Hide the code once the phone has paired. It contains a live token, so it is
   worth treating like a password on screen.

No desktop nearby? Use **Or enter it by hand** with the address from
`archductor service status` and the token from `archductor service token`. A
non-loopback address makes the app ask you to confirm you understand the token
is sent in the clear.

### Pair the other daemons on your tailnet

Once one daemon is paired, **More → On your tailnet** lists the other
Archductor daemons that daemon can see on Tailscale (pull to refresh). The
phone cannot run `tailscale` itself, so it asks the paired daemon, which is on
the same tailnet. Only daemons with phone access enabled (a TCP listener) are
listed, since the phone has no SSH transport; already-paired ones are left
out. Tap one to open the pairing sheet with its name and address filled in,
then scan its pairing code or paste its token. The paired daemon needs this
release or later to answer.

## Chats that stopped

A chat that a usage limit stopped, or whose turn was cut off by a crash or a
restart, shows a card above the message field. It says when the limit resets
and what is waiting, and offers the same as the desktop: continue after the
reset, take that back, resume the chat, or resume all that were cut off. The
tab of every stopped chat has a red dot. **Settings → Usage** has the switch
that continues chats after a limit without asking. Cut-off chats
and the switch need a paired daemon of this release or later. With 1.1.4 the
phone shows only chats that a usage limit stopped, and the red dots.

## Move a workspace to another daemon

With two or more daemons paired, a workspace's toolbar has a **Transfer**
menu listing the others. A transfer runs from the phone — the daemons never
talk to each other — and does what `archductor remote transfer` does: stops
the workspace's agents (it asks first if one is mid-turn), commits and pushes
its branch, recreates it on the other daemon with its latest chat, hands that
chat to a fresh session there, and archives the original. Moving a workspace
back to a daemon it came from restores that archived original rather than
making a second copy. See [Moving a workspace between
daemons](remote-daemon.md#moving-a-workspace-between-daemons) for the details
and refusals.

## Enable push notifications

The iOS app asks for notification permission and registers its APNs device token
with the daemon when it is connected. The daemon sends remote pushes only when
APNs signing settings are present; otherwise it keeps local notifications only.

A notification names the workspace and chat, or the Archductor, it is about, and
a tap opens it, also when the app was closed.

Set these in the daemon environment:

```sh
ARCHDUCTOR_APNS_TEAM_ID=YOUR_TEAM_ID
ARCHDUCTOR_APNS_KEY_ID=YOUR_KEY_ID
ARCHDUCTOR_APNS_KEY_PATH=/absolute/path/AuthKey_YOUR_KEY_ID.p8
```

And pick the APNs environment explicitly (there is no default — a TestFlight
or App Store build registers production tokens, and the sandbox endpoint can
never reach them):

```sh
ARCHDUCTOR_APNS_ENV=production        # or development (Xcode/debug builds)
```

Optional settings:

```sh
ARCHDUCTOR_APNS_TOPIC=ai.perceo.archductor.ios
ARCHDUCTOR_APNS_ENDPOINT=https://...  # test override
```

The machine running the daemon also needs `openssl` and a `curl` build with
HTTP/2 support. Keep the `.p8` key out of this repository.

## Turn phone access off

```sh
archductor service uninstall            # remove the service entirely
archductor service install --no-listen  # keep the service, drop the listener
```

Either clears the saved address, so the next daemon binds no TCP port. The
daemon running right now already owns the port and keeps answering on it until
it exits — the command warns when that is the case. Quit and reopen the desktop
app (or stop the daemon) to actually close the port, and rotate the token if
the point was to lock someone out.

## Revoke a phone

```sh
archductor service token --rotate
```

Rotation also forgets every registered notification device, so revoked phones
stop receiving APNs pushes. Phones you keep re-register their device token the
next time they connect with the new daemon token.

That invalidates every paired client at once, including the desktop, so pair
them again afterwards.

## Building the app

The app is not distributed yet. To run it yourself:

```sh
brew install xcodegen
cd ios && xcodegen generate
open Archductor.xcodeproj
```

`make ios-test` runs the logic tests, including a suite that boots a real
`archcar` and round-trips the protocol against it.
