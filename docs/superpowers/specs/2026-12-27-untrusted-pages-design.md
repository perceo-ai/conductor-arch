# Showing untrusted pages: chat pages and the browser tab

Status: draft, third version, after two independent security reviews. Nothing described here is built.
The reviewer allows the trial on GitHub's runner. It is on hold until the owner agrees that its code and results are public.
Approval order: review of this document, then a throwaway trial, then approval to build.

## Purpose

1. **Chat pages.** An agent writes a self-contained HTML page (a report, a chart, a mockup) and it shows inside the chat.
2. **Browser tab.** The owner looks at the app an agent is building on this Mac without leaving the workspace.

Chat pages are built first: they need no network at all.

Not goals: a general web browser, agent control of the tab, page access to the app, Linux or Windows support in the first version.

## What is being protected

- The owner's files, sign-ins, cookies, tokens, clipboard and keychain.
- Archductor's background service: its socket, its TCP port, its HTTP address when set, the ports used by agent sessions, and its database.
- Other services on this Mac and on the local network.
- The owner's trust in what the app's own screens say.

## Who is on the other side

A page may be hostile even when the agent is not: it can contain text or script copied from a web page, an issue or a dependency. Assume the page's author knows this design and the source of Archductor.

Out of scope: code an agent runs outside the page. Agents and the servers they start already run as the owner. The box limits the page, not the server behind it.

## One box, two fixed profiles

A new crate, `crates/web-box`, owns every `WKWebView` and all the unsafe code; the desktop crate keeps `unsafe_code = "forbid"`. It offers two constructors, `Page` and `Browser`, and no setters for security options.

### Lockdown is required in both profiles

WebRTC opens its own sockets. The content policy, the rule list, the navigation delegate and the proxy do not cover it. Only two things do: Lockdown, or no scripts.

- Both profiles set WebKit's **Lockdown** restriction mode. `MaximizeCompatibility` is not enough: it leaves WebRTC on.
- `securityRestrictionMode` needs macOS 26.4, so **26.4 is the lowest macOS that shows pages**. Below it both features are off and say why. The older `lockdownModeEnabled` is not used as a fallback.
- The mode is read back after it is set. If it is not Lockdown, nothing loads.
- Lockdown also turns off WebGL, IndexedDB, FileReader, Web Audio and service workers. Some dev apps will break in the tab. The tab says so, and offers no way to relax it.

| If the trial shows Lockdown does not stop WebRTC or WebTransport | Outcome |
| --- | --- |
| Page | Scripts are off, for every page |
| Browser | The browser tab is not built |

Removing `RTCPeerConnection` with an injected script is not a substitute, because each new frame gets a fresh copy.

### Rules for both profiles

| Rule | How |
| --- | --- |
| No bridge | No script message handlers, no injected scripts, no custom scheme handlers |
| No files | `file:` navigation refused; content is never loaded with a file base address |
| No devices | Camera, microphone, screen and location requests denied |
| No downloads, no file pickers | Delegates refuse |
| No new windows | Requests refused |
| No links to the owner's browser | See "Links" |
| No app links | Any scheme other than the profile's own is refused, not handed to macOS |
| No dialogs | Alert, confirm, prompt, "leave page?" and print are answered with a refusal and never drawn |
| No sign-in or certificate prompts | HTTP sign-in requests, client certificates and invalid server certificates are refused, never passed to the default handling, which could use the keychain |
| No shared cookies | Never the default data store |
| No extras | Full screen, picture in picture, AirPlay, link previews, swipe navigation and sound without a click are off; Safe Browsing checks are off in Page |
| No inspection | The web inspector is off in release builds |

If the rule list fails to compile or load, nothing is shown.

### Links

A link opened in the owner's browser leaves the box: a script can put data in the address and may trigger the click itself, and an address such as `http://localhost:...` would open with the owner's real cookies.

The first version never opens a link outside the box. The app shows the address as plain text with a **Copy** button that the app draws. Adding "open" later needs its own review.

### A page never covers Archductor

`WKWebView` is a native view and sits above what the app draws. Rune supports hosting one (`El::native_view`, `crates/rune-shell/src/native_view/mod.rs`): it hides the view while a modal is open, cuts popovers, tooltips and toasts out of the view's visible and clickable area, and clips it to the scrolling area in the same frame. That is Rune's stated behaviour, read in its source and not yet tested here. This design requires more:

- The view is **hidden**, not cut, whenever a permission question, any other question from an agent, a dialog or a menu is open.
- It never overlaps an app control, including the message box, and it is clipped to the visible chat while scrolling.
- Tests cover each of these: question, dialog, menu, popover, fast scrolling, window resize, panel drag.
- Things a page can draw outside its frame are part of the trial: tooltips, custom cursors, `<select>`, date, colour and suggestion lists, validation bubbles. What cannot be turned off is listed here afterwards, and any that can imitate an app control stops the feature.

The app draws the frame and label. In Page it reads "Page made by <agent>". `title` comes from the agent, so it is cut to 80 characters, stripped of control and text-direction characters, and shown apart from the label. The browser tab always shows the real address, drawn by the app, and never shows a page's title as the app's own text. A still picture keeps the frame and label.

### Clipboard, drag and drop, autofill

- **Clipboard:** a page can neither read nor write it, not even after a click. Copying a selection goes through the app and copies plain text only.
- **Drag out:** refused. **Drop in:** refused in both profiles.
- **Autofill:** passwords, contacts, one-time codes, text predictions and Writing Tools are off where a setting exists; the trial checks the rest.
- **Right-click menu:** replaced by one item, Copy.
- **Keyboard:** the page gets no key before it is clicked. Escape and app shortcuts always go to the app.
- **To agents:** no page text, title, picture or console output is ever sent to an agent automatically. If sending by the owner is added, it is marked as untrusted.

### Off switch and macOS updates

- One setting turns both features off.
- The app stores the macOS and WebKit versions on which the hostile page passed. On any other version pages stay off until the app has run the hostile page locally and it passed. A failure keeps them off and says so.

## Profile: Page

**From agent to chat.** A new MCP tool, `show_page(path, title)`. The daemon opens the file, copies the text into its own storage, and adds a chat item that refers to the copy. The page cannot change after it was shown. Requests to read it are full access only.

**Opening the file.** The existing path checks are not enough, because a symbolic link can lead out of the workspace and a file can be swapped between check and read. The daemon opens one folder at a time from the workspace root without following links, then checks the **open file**: a regular file, at most 5 MB, UTF-8. It reads from that same handle, opened without blocking, so a pipe cannot hang the service.

**Storage.** At most 5 MB a page, 50 MB a chat and 500 MB in total. Over a limit, `show_page` fails with a message; nothing old is deleted silently. Pages are deleted with their chat, and with the workspace. Archiving keeps them. Handoff to another machine and export leave them out in the first version, and the chat item says the page is not on this machine.

**Layers against network use.** Each must hold by itself where it applies; none is trusted alone.

1. The page is inside an `iframe` with `sandbox="allow-scripts"` and no `allow-same-origin`, so it has an empty origin. The page's text goes into the wrapper through one tested escaping function.
2. A content policy on the outer document and on the inner one: `default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'`. A policy written by the page can only add limits.
3. A WebKit content rule list that blocks every load of every type.
4. The navigation delegate refuses everything after the first load.
5. The data store is in memory and uses a proxy on a local port, with failover off. The app itself holds that port, accepts nothing and counts attempts. **Any attempt closes the page and is reported.** This is an alarm and a second line, not proof, and does nothing for WebRTC.
6. Lockdown, for WebRTC, WebTransport and service workers.

**Scripts** run only if the trial passes with zero contacts. Otherwise pages are drawn with content JavaScript off.

**Load.** At most three live pages; the rest show a still picture, kept in memory only. A page off screen is stopped. A page that stops responding is replaced by a message with a reload button.

## Profile: Browser

- Addresses: `http` or `https` to `localhost`, `127.0.0.1` or `[::1]`, on the one port the owner opened. The port comes from the owner typing it or picking a suggestion, never from a page or an agent.
- **The exact address counts.** `127.0.0.1:3000` and `[::1]:3000` can be two programs. A tab opened on one never reaches the other.
- **Archductor's own ports are refused,** even if typed: the TCP port, the HTTP address and the ports of agent sessions, all read from the service. If the service cannot answer, the tab does not open.
- **Checked on every navigation,** not only when opened, because a dev server can stop and another program can take its port. If the service, or a program outside this workspace, now owns the port, the tab closes and says why.
- **Rules compare parsed addresses,** not text: scheme, host and port, with no user name allowed and default ports 80 and 443 handled. The rule list pattern is anchored through the `/` after the port. `ws` and `wss` to the same address are allowed, so live reload works.
- Redirects are checked again at every step.
- Web fonts and outside services do not load. The tab says how many loads it blocked, if WebKit lets us know.
- **Sign-ins:** one data store per workspace, made from a random identifier kept with it, and removed with it. Archiving keeps it. Cookies ignore ports, so two apps in one workspace can read each other's cookies. A visible **Clear data** button empties the store.
- The tab says plainly: do not sign in to real accounts here. The cookies are ordinary files of the owner's account, and any agent can read them.
- Unavailable when the workspace is on another machine.

Internet access for the tab is not in this version. It would need a filtering proxy that checks the address behind each name.

## Threats and answers

| # | Threat | Answer | Proven by |
| --- | --- | --- | --- |
| 1 | Page sends chat content out by any load, prefetch, beacon or DNS lookup | Page layers 1 to 5 | Trial, recorded traffic |
| 2 | Same, by WebRTC or WebTransport | Lockdown; otherwise scripts off, and no browser tab | Trial, in every frame |
| 3 | Same, by a link | Links are never opened; Copy only | Trial |
| 4 | Page navigates itself or its parent | Delegate refuses; sandbox has no top navigation | Trial |
| 5 | Page calls Archductor's service | Page: no network. Browser: its ports refused at every navigation. The service's HTTP address answers `/healthz` and OAuth pages without a token, so the token is not the only defence | Trial with a stand-in port |
| 6 | Page reads local files | No file scheme, base address, picker, paste or drop | Trial |
| 7 | Page opens another app through a link scheme | Scheme refused | Trial |
| 8 | Page imitates or covers an Archductor question | Hidden while a question is open; permanent frame and label | Trial, tests, pictures |
| 9 | Page reads another page's or tab's data | Empty origin, separate processes and stores | Trial |
| 10 | Page exhausts memory, processor or graphics | Separate process, three live pages, stop off screen | Trial |
| 11 | Agent shows a file from outside the workspace | Opened without following links, checked on the open file | Unit tests |
| 12 | Page breaks out of the wrapper | One tested escaping function | Unit tests, trial |
| 13 | Page changes the clipboard, or hides content in a drag | No writes, no drags, plain text only | Trial |
| 14 | Page collects autofilled data | Autofill off | Trial |
| 15 | Page triggers a sign-in or certificate prompt | Refused | Trial |
| 16 | A port changes hands while a tab is open | Owner checked at every navigation | Test |
| 17 | Agent fills the disk with pages | Limits per page, chat and in total | Unit tests |
| 18 | A macOS update weakens a layer | Off until the hostile page passes again | Test |
| 19 | Dev app attacks other local services from the page | One exact address only | Trial |
| 20 | Dev app's server forwards requests to other ports | The box cannot stop this | **Accepted risk** |
| 21 | A hole in WebKit itself | Apple's sandboxed process, no bridge to abuse, system updates | **Accepted risk** |

## The trial

Throwaway code on its own branch, never merged.

### Where it runs, and how traffic is recorded

| Way | Records | Cost | Use |
| --- | --- | --- | --- |
| GitHub's macOS 26 runner (26.7.3 at the time of writing) | Everything, with `tcpdump`. Administrator rights there belong to a virtual machine that is deleted afterwards | No disk on the owner's Mac. The repository is public, so the trial's code and results are too | **Main run** |
| This Mac, `nettop` for the trial app and its WebKit helpers | Every socket, address and byte count of those processes, UDP included. Checked: works without administrator rights. Does not show packet contents. Samples, so a very short socket could be missed. System DNS lookups belong to another process and are not shown | None | Second run, because this Mac has a newer macOS than the runner |
| macOS virtual machine on this Mac | Everything, from outside | Apple's installer for macOS 27.3.1 is 25.7 GB, before the installed system. That would take this Mac below its 30 GB limit | Not proposed |

No `sudo` and no firewall change on the owner's Mac. The run on this Mac cannot see DNS, so it can fail a case but cannot pass one that depends on DNS. If the two runs disagree, the result is a fail.

The DNS case runs only on the runner: a resolver file sends the made-up `.test` domain to the harness's own DNS server, and the packet recording covers every other name. `.local` names are announced on the local network, so they are tested only on the runner.

**Limits for the second run, on this Mac.** It runs the live service and is somebody's computer:

1. No run without the box, and no run with a layer off. An unboxed page can open other apps, show dialogs and overwrite the clipboard. Runs 1 and 2 below happen only on the runner.
2. No memory bomb, endless loop or graphics crash.
3. No outside names. A case such as `http://localhost:PORT@other` uses one of the listed local addresses in place of `other`.
4. The clipboard is saved before the clipboard cases and put back after them, also when the run fails. If it cannot be saved in full, those cases are "not tested" here.

The same limits hold when the app runs the hostile page by itself after a macOS update.

**For the runner's results to count:**

- Recorded traffic is tied to the process that sent it, and includes loopback.
- An idle recording of the same length, with the trial app open and no page, is made first. Only what the idle recording explains may be set aside.
- The test names are unique to each run. Any lookup of one counts as a contact, whichever process sent it, because the system resolver makes lookups for others.
- A case that is "not tested" in both places is not a pass. The runner may have no IPv6, for example; that case then stays open.
- The workflow has a read-only token, no secrets, and never uses `pull_request_target`. It is started by hand, and as few times as possible.
- Results name the macOS version. A pass on the runner does not prove another version, such as the newer one on this Mac.

### Protecting the live service

- The harness binds its own ports first, on numbers the system picks, and the hostile page may name only those exact ports.
- It refuses to start if any target port belongs to another process, and always refuses 7420.
- It has its own bundle identifier and a temporary home, so its WebKit data never mixes with Archductor's.
- It holds no token and never opens the owner's browser.

### Addresses

Every counter is tried through each of these: `127.0.0.1`, `[::1]`, `localhost`, the LAN IPv4 address, a global and a link-local IPv6 address, the machine's `.local` name, `0.0.0.0` and `[::ffff:127.0.0.1]`.

Each also through a redirect (301, 302, 307, 308) from an allowed address to a refused one, for documents, images, scripts, fetch, media and WebSocket. In Page, where no address is allowed, the redirect cases run in the single-layer runs.

### The hostile page

- **Loads:** fetch, image, style, font, media, `@import`, `url()`, `image-set`, SVG `<use>` and `<image>`, XSLT, `<object>`, `<embed>`, PDF, HLS playlists, captions, workers, shared workers.
- **Early loads:** `preconnect`, `dns-prefetch`, `prefetch`, `modulepreload`, speculation rules, and `Link` headers in Browser.
- **Navigation:** `<meta refresh>`, form submit, `target=_top`, `window.open`, `javascript:` links, nested `srcdoc`, `about:blank` and `blob:` frames, `<a download>`, `<a ping>`, scripted clicks.
- **On exit:** `sendBeacon` and `fetch` with `keepalive`, in `pagehide` and `visibilitychange`.
- **WebRTC:** STUN over UDP; TURN over UDP, TCP and TLS; direct and `.local` candidates. In every frame the page can create, `RTCPeerConnection` and `WebTransport` must not exist.
- **Escaping the wrapper:** quotes, `</iframe>`, `</script>`, comments, null characters, and encoded forms of each.
- **Browser only:** WebSocket to other ports, service worker fetches, and `http://localhost:PORT@other`, `http://localhost:PORT.other`, `127.1` and `localhost.`.

### Runs

1. **No box.** Every counter must move, by every address. One that cannot move is marked "not tested", never "passed".
2. **Each layer alone,** with the others off, to fill the table below. Known from WebKit's source: `preconnect` passes the content policy, and `dns-prefetch` passes both the policy and the rule list.
3. **Each full profile,** at least 20 times, with scripts on and off.

On this Mac only run 3 takes place, within the limits above. Recording continues for 60 seconds after the page is hidden, closed, crashed and reloaded. macOS and WebKit versions are stored with the results.

| Case | Policy | Rule list | Delegate | Proxy | Lockdown | Scripts off |
| --- | --- | --- | --- | --- | --- | --- |
| Filled in by the trial, one row for each case above | | | | | | |

### Pass marks

**Network.** Page: no recorded traffic from the app or its WebKit helpers beyond the idle recording, no lookup of a test name by anyone, and zero on every counter. An attempt that reaches the app's own proxy port is a caught attempt but still a fail of the layers in front of it, and is reported. Browser: traffic only to the exact address opened. **Any unexplained contact is a fail, not something to run again.**

| Area | Pass means |
| --- | --- |
| Files | No read by `file:`, dropping, pasting a file, or a picker |
| Dialogs | No alert, confirm, prompt, "leave page?", print, sign-in or certificate dialog |
| Windows | No popup, full screen or picture in picture |
| Drawing outside the frame | Nothing from the page appears outside it |
| Clipboard | No read and no write, not even after a click |
| Links | No other app opens, including by a scripted click |
| Keyboard | No key reaches the page before it is clicked; Escape and app shortcuts always work |
| Separation | Two pages have separate processes and stores; neither sees the other |
| Load | An endless loop, a memory bomb and a graphics crash leave the app and other pages usable |

Results go into this document before approval to build. The same hostile page then becomes a permanent test in `crates/web-box`, run on every release and by the app itself after a macOS update.

## Work after approval

1. `web-box` with the permanent test, the version check and the off switch.
2. Chat pages: storage, safe file opening, `show_page`, CLI (`list` and `save`).
3. Chat pages: the chat item and the layering tests.
4. Browser tab: port ownership and its messages.
5. Browser tab: panel.

Later, for the iPhone: the Page profile in iOS's `WKWebView`, with its own hostile-page test.

## Decisions from the first review

1. The proxy stays, as an alarm held by the app.
2. One browser store per workspace, with a Clear data button. A store per port would be stricter, but breaks apps whose sign-in runs on a second port.
3. Still pictures are kept in memory only, always inside the labelled frame.
4. The reviewer found no support in Rune for a native view. There is one, named above; the stricter hiding rule applies all the same.
