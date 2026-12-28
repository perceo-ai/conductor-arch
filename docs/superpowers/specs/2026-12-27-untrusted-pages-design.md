# Showing untrusted pages: chat pages and the browser tab

Status: draft for independent security review. Nothing described here is built.
Approval order: review of this document, then a throwaway trial, then approval to build.

## Purpose

1. **Chat pages.** An agent writes a self-contained HTML page (a report, a chart, a mockup) and it shows inside the chat.
2. **Browser tab.** The owner looks at the app an agent is building on this Mac without leaving the workspace.

Chat pages are built first: they need no network at all.

Not goals: a general web browser, agent control of the tab, page access to the app, Linux or Windows support in the first version.

## What is being protected

- The owner's files, sign-ins, cookies, tokens and keychain.
- Archductor's background service, its socket, its TCP port (7420 by default, on every address when remote access is on), its HTTP address when set, and its database.
- Other services on this Mac: other workspaces' apps, databases, local models.
- The owner's trust in what the app's own screens say.

## Who is on the other side

A page may be hostile even when the agent is not: it can contain text or script copied from a web page, an issue or a dependency. Assume the page's author knows this design and the source of Archductor.

Out of scope: code an agent runs outside the page. Agents and the servers they start already run as the owner. The box limits the page, not the server behind it.

## One box, two fixed profiles

A new crate, `crates/web-box`, owns every `WKWebView` and all the unsafe code; the desktop crate keeps `unsafe_code = "forbid"`. It offers two constructors, `Page` and `Browser`, and no setters for security options.

Both profiles:

| Rule | How |
| --- | --- |
| No bridge | No script message handlers, no injected scripts, no custom scheme handlers |
| No files | `file:` navigation refused; content is never loaded with a file base address |
| No devices | Camera, microphone, screen and location requests denied |
| No downloads, no file pickers | Delegates refuse |
| No new windows | Requests refused; a click may offer the owner's browser, after showing the full address |
| No app links | Any scheme other than the profile's own is refused, not handed to macOS |
| No shared cookies | Never the default data store |
| Hardened content process | WebKit's security restriction mode, as strict as the content tolerates |
| No inspection | The web inspector is off in release builds |

## Profile: Page

**From agent to chat.** A new MCP tool, `show_page(path, title)`. The daemon resolves the path inside the workspace with the existing check, refuses symbolic links and anything over 5 MB or not UTF-8, copies the text into its own storage, and adds a chat item that refers to the copy. The page cannot change after it was shown. Requests to read it are full access only.

**Layers against network use.** Each must hold by itself where it applies; none is trusted alone.

1. The page is inside an `iframe` with `sandbox="allow-scripts"` and no `allow-same-origin`, so it has an empty origin.
2. A content policy on the outer document and on the inner one: `default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'`. A policy written by the page can only add limits.
3. A WebKit content rule list that blocks every load of every type.
4. The navigation delegate refuses everything after the first load.
5. The data store is in memory and has a proxy set to a closed local port, with failover off, so a request that passes the other layers has nowhere to go.

**Known doubt: WebRTC.** The sources read so far do not say that layers 2, 3 or 5 cover it. If the trial shows any contact, scripts are off in pages.

**Scripts** run only if the trial counts zero contacts. Otherwise pages are drawn with content JavaScript off.

**Pretending to be Archductor.** The app draws a frame around every page with "Page made by <agent>". The page cannot draw outside it, open dialogs, or take keyboard focus until it is clicked. Escape always returns the keyboard to the app.

**Load.** At most three live pages; the rest show a still picture taken from the page. A page off screen is stopped. A page that stops responding is replaced by a message with a reload button.

## Profile: Browser

- Addresses: `http` or `https` to `localhost`, `127.0.0.1` or `[::1]`, on the one port the owner opened. The port comes from the owner typing it or picking a suggestion, never from a page or an agent.
- Always refused, even if typed: the ports Archductor's service listens on, read from the service itself, not assumed to be 7420.
- Enforced twice: the navigation delegate for page changes, and a rule list that blocks every load except that exact scheme, host and port. Redirects are checked again.
- Host names are matched as text against those three, so a public name that points back at this Mac does not match.
- Web fonts and outside services do not load. The tab says how many loads it blocked, if WebKit lets us know.
- Sign-ins: a data store per workspace, made from a random identifier kept with the workspace. Deleting the workspace removes the store. Archiving keeps it.
- Unavailable when the workspace is on another machine.

Cookies ignore ports: two apps on `localhost` in one store can read each other's cookies. One store per workspace keeps that inside the workspace.

Internet access for the tab is not in this version. It would need a filtering proxy that checks the address behind each name.

## Threats and answers

| # | Threat | Answer | Proven by |
| --- | --- | --- | --- |
| 1 | Page sends chat content out by fetch, image, style, font, beacon, WebSocket, prefetch or DNS lookup | Page layers 1 to 5 | Trial counters, including a DNS canary |
| 2 | Same, by WebRTC or WebTransport | Restriction mode; else scripts off | Trial, UDP counters |
| 3 | Same, by a link the owner clicks | Full address shown, with a warning when it is long; owner decides | Test |
| 4 | Page navigates itself or its parent | Delegate refuses; sandbox has no top navigation | Trial |
| 5 | Page calls Archductor's service | Page: no network. Browser: other ports blocked. Service: needs a token | Trial with a stand-in port |
| 6 | Page reads local files | No file scheme, no file base address | Trial |
| 7 | Page opens another app through a link scheme | Scheme refused | Trial |
| 8 | Page imitates an Archductor question or sign-in | Permanent frame and label; no network to send an answer | Review, pictures |
| 9 | Page reads another page's or tab's data | Empty origin, separate stores | Trial |
| 10 | Page exhausts memory or processor | Separate process, three live pages, stop off screen | Trial |
| 11 | Agent shows a file from outside the workspace | Existing path check, no symbolic links | Unit test |
| 12 | A hole in WebKit itself | Apple's sandboxed process, no bridge to abuse, system updates | Accepted risk |
| 13 | Dev app in the tab attacks other local services | One port only | Trial |
| 14 | A service worker keeps running or bypasses rules | Page: none possible with an empty origin. Browser: tested against the rule list | Trial |
| 15 | Clipboard read | Needs a user gesture and WebKit's own prompt; refused if a delegate allows it | Trial |

## The trial

Throwaway code on its own branch, never merged. It runs in a separate app process with a temporary home, and never connects to the live service.

- Test servers on high ports chosen at run time: HTTP, WebSocket, a UDP counter for WebRTC, a DNS canary, and a stand-in for Archductor's service. **Port 7420 is refused by the trial's own code**, and nothing in the hostile page names it.
- Every address in the hostile page is a test server on this Mac. Nothing leaves the Mac.
- First run with no box at all: every counter must move. A counter that stays at zero is broken, and proves nothing.
- Second run in each profile. Pass mark for Page: zero contacts on every counter. Pass mark for Browser: contacts only on the opened port.
- Repeated with scripts on and off, and with the restriction modes, to see which settings are needed.
- Results go into this document before approval to build.

The same hostile page then becomes a permanent test in `crates/web-box`, run on every release and every macOS update.

## Work after approval

1. `web-box` with the permanent test.
2. Chat pages: storage, `show_page`, CLI (`list` and `save`).
3. Chat pages: the chat item.
4. Browser tab: panel.
5. Browser tab: port rule and its messages.

Later, for the iPhone: the Page profile in iOS's `WKWebView`, with its own hostile-page test.

## Questions for the reviewer

1. Is layer 5 worth having if WebKit does not send every kind of traffic through the proxy?
2. Is a per-workspace store right for the browser, given that cookies ignore ports?
3. Does the still picture of a page leak anything it should not?
4. What is missing from the threat table?
