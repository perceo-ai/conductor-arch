import ArchcarKit
import SwiftUI

/// One workspace in the pane, laid out as the desktop lays it out: the pane
/// bar, then the chats as tabs with the chat on show beneath them.
///
/// The desktop puts its side panel beside the chat. A phone has no room for
/// both, so the pane bar's toggle swaps one for the other.
struct WorkspacePane: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette
    @Environment(\.verticalSizeClass) private var verticalSize
    let workspace: WorkspaceSummary
    /// Where the pane was left and what was being typed in it, and the stores
    /// behind it. Both outlive this view, which is gone whenever another page
    /// is on show.
    @Bindable var pane: WorkspacePaneState
    let stores: PaneStores

    @State private var creating = false
    /// Where a confirmed transfer is going, and whether to stop live agents.
    @State private var transferTarget: SavedDaemon?

    private var store: ChatStore { stores.chat }
    private var review: ReviewStore { stores.review }
    private var sideShown: Bool { pane.sideShown }
    private var panel: SidePanel { pane.panel.flatMap(SidePanel.init) ?? .changes }

    /// In the desktop's order: Summary, Files, Changes, Checks, then the
    /// phone's Todos, then the desktop dock's Setup, Run and Terminal.
    enum SidePanel: String, CaseIterable, Identifiable {
        case summary = "Summary"
        case files = "Files"
        case changes = "Changes"
        case checks = "Checks"
        case todos = "Todos"
        case setup = "Setup"
        case run = "Run"
        case terminal = "Terminal"
        var id: String { rawValue }
    }

    var body: some View {
        VStack(spacing: 0) {
            if !barsHidden {
                paneBar
                BarRule()
            }
            // Both stay alive, so a draft in the composer or a place in the
            // file tree survives a look at the other.
            ZStack {
                chatSide.shown(!sideShown)
                panelSide.shown(sideShown, from: .trailing)
            }
            .animation(Motion.page, value: sideShown)
        }
        .background(palette.bg)
        // Neither side goes away when the other shows, so a field on the side
        // being left would keep the keyboard, over a side with no use for it.
        .onChange(of: sideShown) { _, _ in Keyboard.dismiss() }
        .onChange(of: panel) { _, _ in Keyboard.dismiss() }
        .confirmationDialog(
            "Transfer \(workspace.name)?",
            isPresented: Binding(get: { transferTarget != nil }, set: { if !$0 { transferTarget = nil } }),
            titleVisibility: .visible,
            presenting: transferTarget
        ) { daemon in
            Button("Move to \(daemon.label)") { startTransfer(to: daemon, force: false) }
        } message: { daemon in
            Text("Pushes its branch, recreates it on \(daemon.label) with its latest chat, then archives it here. The worktree here stays on disk.")
        }
        .alert(
            "An agent is still running",
            isPresented: Binding(
                get: { pane.liveSessionTarget != nil },
                set: { if !$0 { pane.liveSessionTarget = nil } }),
            presenting: pane.liveSessionTarget
        ) { daemon in
            Button("Stop it and transfer", role: .destructive) { startTransfer(to: daemon, force: true) }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text(pane.transferError ?? "")
        }
        .alert(
            "Transfer stopped",
            isPresented: Binding(
                get: { pane.transferError != nil && pane.liveSessionTarget == nil },
                set: { if !$0 { pane.transferError = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(pane.transferError ?? "")
        }
        // While it moves, nothing here may touch the source: a turn sent now
        // would restart its agent after the transcript and branch were taken,
        // and the final archive would strand that work. The lock is the
        // workspace's, not this view's, so opening the workspace again while
        // it moves finds it still locked.
        .disabled(pane.isTransferring)
        .overlay {
            if let transferring = pane.transferringTo {
                ZStack {
                    Color.black.opacity(0.25).ignoresSafeArea()
                    ProgressView("Moving to \(transferring.label)…")
                        .padding(18)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
                }
                .contentShape(Rectangle())
            }
        }
        // What was there is already on screen; this brings it up to date.
        .task(id: ObjectIdentifier(stores)) {
            stores.rename(to: workspace.name)
            async let chat: Void = loadChat()
            await review.prime()
            await review.refreshAll()
            await chat
        }
        .onChange(of: shell.requestedChat) { _, _ in Task { await openRequestedChat() } }
        // Renamed by the daemon, often after a chat's first message.
        .onChange(of: workspace.name) { _, name in stores.rename(to: name) }
        .task(id: ObjectIdentifier(stores)) {
            // Keeps the review panels live while the workspace is open, so a
            // turn that writes files updates the changes list without a pull.
            await review.observe()
        }
    }

    private func loadChat() async {
        if await openRequestedChat() { return }
        await store.resume(last: pane.lastChat)
    }

    @discardableResult
    private func openRequestedChat() async -> Bool {
        guard let thread = shell.takeRequestedChat(workspaceID: workspace.id) else { return false }
        pane.sideShown = false
        await store.open(threadID: thread)
        return true
    }

    private func startTransfer(to daemon: SavedDaemon, force: Bool) {
        // Held by the workspace's state rather than this view, which may be
        // gone before the transfer ends.
        let state = pane
        guard state.beginTransfer(to: daemon) else { return }
        let name = workspace.name
        let workspaceID = workspace.id
        Task {
            defer { state.endTransfer() }
            do {
                try await model.transfer(workspace: name, to: daemon, force: force)
                if shell.shows(workspaceID: workspaceID) { shell.show(.attention) }
            } catch WorkspaceTransfer.Failure.liveSession(let message) {
                state.transferError = message
                state.liveSessionTarget = daemon
            } catch {
                state.transferError = UserFacingMessage.describing(error)
            }
        }
    }

    /// While typing on a phone on its side, the keyboard leaves too little
    /// height for the bars and the conversation both.
    private var barsHidden: Bool {
        shell.typing && verticalSize == .compact && !sideShown
    }

    // MARK: Pane bar

    private var paneBar: some View {
        HStack(spacing: ShellMetrics.gap) {
            Text(DisplayName.workspace(workspace.name))
                .font(Typeface.bodyStrong)
                .foregroundStyle(palette.textStrong)
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
            HStack(spacing: ShellMetrics.tight) {
                AppIcon.branch.small
                Text(workspace.branch).font(Typeface.monoSmall).lineLimit(1)
            }
            .foregroundStyle(palette.textMuted)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Branch \(workspace.branch)")
            .layoutPriority(-1)

            Spacer(minLength: 0)

            let others = model.saved.filter { $0.id != model.activeDaemon?.id }
            if !others.isEmpty {
                Menu {
                    ForEach(others) { daemon in
                        Button("Transfer to \(daemon.label)") { transferTarget = daemon }
                    }
                } label: {
                    AppIcon.transfer.image
                        .font(.system(size: ShellMetrics.icon))
                        .foregroundStyle(palette.textMuted)
                        .frame(width: ShellMetrics.sectionHeader, height: ShellMetrics.paneBar)
                        .contentShape(Rectangle())
                }
                .disabled(pane.isTransferring)
                .accessibilityLabel("Transfer workspace")
            }
            SidebarIconButton(
                icon: .sidePanel,
                label: sideShown ? "Collapse side panel" : "Expand side panel"
            ) {
                pane.sideShown.toggle()
            }
            .accessibilityAddTraits(sideShown ? .isSelected : [])
        }
        .padding(.horizontal, ShellMetrics.gap)
        .frame(height: ShellMetrics.paneBar)
    }

    // MARK: Chat

    private var chatSide: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if !barsHidden {
                    ChatTabStrip(store: store, creating: $creating)
                    BarRule()
                }
                if !store.threads.isEmpty {
                    ChatView(store: store, pane: pane)
                } else if case .failed(let reason) = store.threadList {
                    // Not "No chats yet": there may be chats, unread.
                    EmptyStateView(
                        title: "Chats did not load", systemImage: "exclamationmark.bubble",
                        detail: reason,
                        action: (label: "Try again", run: {
                            Task { await store.loadThreads(last: pane.lastChat) }
                        }))
                } else if store.threadList == .loading {
                    PatientSpinner()
                } else {
                    EmptyStateView(
                        title: "No chats yet", systemImage: AppIcon.chats.rawValue,
                        detail: "Start one to give an agent something to do.",
                        action: (label: "New chat", run: { creating = true }))
                }
            }
            // The pane bar and the tabs are the chrome here.
            .toolbar(.hidden, for: .navigationBar)
        }
        .sheet(isPresented: $creating) { NewChatSheet(store: store) }
    }

    // MARK: Side panel

    private var panelSide: some View {
        NavigationStack(path: $pane.path) {
            VStack(spacing: 0) {
                PullRequestStrip(
                    workspace: workspace, chat: store,
                    asked: { pane.sideShown = false },
                    needsChat: {
                        pane.sideShown = false
                        creating = true
                    })
                BarRule()
                PanelTabStrip(
                    items: SidePanel.allCases, title: \.rawValue,
                    selection: Binding(get: { panel }, set: { pane.panel = $0.rawValue }))
                BarRule()

                SidePanelContent(
                    panel: panel, workspace: workspace, shown: sideShown, stores: stores, pane: pane,
                    asked: { pane.sideShown = false })
                .fadesIn(on: panel)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .background(palette.bg)
            .toolbar(.hidden, for: .navigationBar)
            .navigationDestination(for: PanelRoute.self) { route in
                switch route {
                case .diff(let path):
                    DiffView(store: review, path: path, scroll: pane.scroll)
                case .directory(let prefix):
                    FilesPanel(store: stores.files, scroll: pane.scroll, prefix: prefix)
                        .navigationTitle(prefix.split(separator: "/").last.map(String.init) ?? prefix)
                case .file(let path):
                    FileEditorView(store: stores.files, pane: pane, path: path)
                }
            }
        }
    }
}

/// The side panel on show. Its own view, so the pane's body does not carry
/// the type of every panel at once.
private struct SidePanelContent: View {
    let panel: WorkspacePane.SidePanel
    let workspace: WorkspaceSummary
    /// Whether the side panel is what the pane is showing.
    let shown: Bool
    let stores: PaneStores
    let pane: WorkspacePaneState
    let asked: () -> Void

    var body: some View {
        switch panel {
        case .summary:
            SummaryPanel(store: stores.summary, pane: pane, threadID: stores.chat.selectedThread?.id)
        case .setup, .run:
            ScriptPanel(
                store: stores.scripts, kind: panel == .setup ? .setup : .run,
                running: workspace.runRunning, chat: stores.chat, asked: asked)
            // One view per script, so each keeps its own polling.
            .id(panel)
        case .changes:
            ChangesPanel(store: stores.review, scroll: pane.scroll)
        case .checks:
            ChecksPanel(store: stores.review, scroll: pane.scroll)
        case .todos:
            TodosPanel(store: stores.review, pane: pane)
        case .files:
            FilesPanel(store: stores.files, scroll: pane.scroll)
        case .terminal:
            // Only built once it is the panel on show: a workspace should
            // not gain a shell because someone looked at it.
            if shown { TerminalPanel(store: stores.terminal, pane: pane) }
        }
    }
}

/// Where the branch stands, and the one thing to do about it.
///
/// As on the desktop, the button asks the agent in chat rather than running
/// git: the prompt is the daemon's, from the prompts in its settings.
private struct PullRequestStrip: View {
    @Environment(\.palette) private var palette
    let workspace: WorkspaceSummary
    let chat: ChatStore?
    /// The request is in a chat; the chat is the thing to look at now.
    let asked: () -> Void
    /// The workspace has no agent chat to ask in.
    let needsChat: () -> Void

    @State private var asking = false
    @State private var failed = false

    var body: some View {
        let kind = GitStateKind.kind(for: workspace)
        HStack(spacing: ShellMetrics.gap) {
            Glyph(kind.symbolName)
                .font(.system(size: ShellMetrics.icon))
                .foregroundStyle(Color(components: kind.color(in: palette)))
                .accessibilityHidden(true)
            if let number = workspace.pullRequestNumber {
                let label = Text("#\(String(number))").font(Typeface.monoSmall)
                if let url = workspace.pullRequestURL.flatMap(URL.init(string:)) {
                    Link(destination: url) { label }
                        .tint(palette.accent)
                        .accessibilityHint("Open the pull request in the browser")
                } else {
                    label.foregroundStyle(palette.textMuted)
                }
            }
            Text(status(kind))
                .font(Typeface.secondary)
                .foregroundStyle(failed ? palette.danger : palette.text)
                .lineLimit(1)
            Spacer(minLength: 0)
            Button((kind.action ?? .createPullRequest).label) {
                guard let action = kind.action else { return }
                ask(action)
            }
            .buttonStyle(StripButtonStyle())
            // "No changes" keeps the button, as the desktop does, so the
            // strip does not jump when the first change lands.
            .disabled(kind.action == nil || asking || chat == nil)
        }
        .padding(.horizontal, ShellMetrics.gap)
        .frame(height: ShellMetrics.tabBar)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Pull request")
    }

    private func status(_ kind: GitStateKind) -> String {
        if asking { return "Asking the agent…" }
        if failed { return "The agent could not be asked" }
        return kind.stripTitle
    }

    private func ask(_ action: PullRequestAction) {
        guard let chat else { return }
        failed = false
        Task {
            // A terminal is not a chat: the request goes to the chat on show
            // if an agent is behind it, else the workspace's first that has one.
            if chat.selectedThread.map({ $0.sessionKind == .shell }) ?? true {
                guard let thread = chat.firstAgentThread else {
                    needsChat()
                    return
                }
                await chat.select(threadID: thread.id)
            }
            asking = true
            let queued = await chat.ask(action.prompt)
            asking = false
            if queued { asked() } else { failed = true }
        }
    }
}

private struct StripButtonStyle: ButtonStyle {
    @Environment(\.palette) private var palette
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(Typeface.secondaryStrong)
            .foregroundStyle(foreground(pressed: configuration.isPressed))
            .padding(.horizontal, ShellMetrics.gap)
            .frame(height: ShellMetrics.sectionHeader)
            .background(
                background(pressed: configuration.isPressed),
                in: RoundedRectangle(cornerRadius: ShellMetrics.rowRadius, style: .continuous))
    }

    private func foreground(pressed: Bool) -> Color {
        guard isEnabled else { return palette.textQuiet }
        return pressed ? palette.textStrong : palette.accentOn
    }

    private func background(pressed: Bool) -> Color {
        guard isEnabled else { return palette.raised }
        return pressed ? palette.selected : palette.accent
    }
}

/// The workspace's chats as tabs, with the way to a new one at the end.
///
/// The tabs scroll; the buttons after them do not, as on the desktop.
private struct ChatTabStrip: View {
    @Environment(\.palette) private var palette
    let store: ChatStore
    @Binding var creating: Bool
    @Namespace private var marks

    var body: some View {
        HStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 0) {
                        ForEach(store.threads) { thread in
                            ChatTab(
                                title: thread.title.isEmpty ? "New chat" : thread.title,
                                selected: thread.id == store.selectedThreadID,
                                mark: store.mark(for: thread), marks: marks
                            ) {
                                Task { await store.select(threadID: thread.id) }
                            }
                            .accessibilityIdentifier("chat-tab-\(thread.id)")
                            .id(thread.id)
                        }
                    }
                    .animation(Motion.change, value: store.selectedThreadID)
                    .rowsMove(store.threads.map(\.id))
                }
                .onChange(of: store.selectedThreadID) { _, selected in
                    guard let selected else { return }
                    withAnimation(Motion.travel) { proxy.scrollTo(selected) }
                }
            }
            SidebarIconButton(icon: .add, label: "New chat") { creating = true }
                .padding(.trailing, ShellMetrics.tight)
        }
        .frame(height: ShellMetrics.tabBar)
        .background(palette.bg)
    }
}

private struct ChatTab: View {
    @Environment(\.palette) private var palette
    let title: String
    let selected: Bool
    let mark: ChatTabMark
    let marks: Namespace.ID
    let action: () -> Void

    private func color(of tone: ChatTabIndicator.Tone) -> Color {
        switch tone {
        case .warning: palette.warning
        case .failure: palette.danger
        case .quiet: palette.textQuiet
        }
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: ShellMetrics.tight) {
                // The desktop's marks: a spinner while the agent works, a
                // question's dot in the warning colour, a
                // stopped chat's in the error colour, unseen work faint.
                switch mark.indicator {
                case .spinner:
                    ProgressView()
                        .controlSize(.mini)
                        .tint(palette.textMuted)
                        .accessibilityHidden(true)
                case .dot(let tone):
                    Circle()
                        .fill(color(of: tone))
                        .frame(width: ShellMetrics.dot, height: ShellMetrics.dot)
                case .none:
                    EmptyView()
                }
                Text(title)
                    .font(selected ? Typeface.secondaryStrong : Typeface.secondary)
                    .foregroundStyle(selected ? palette.textStrong : palette.textMuted)
                    .lineLimit(1)
            }
                .padding(.horizontal, ShellMetrics.gap)
                .frame(maxWidth: ShellMetrics.tabMax)
                .frame(height: ShellMetrics.tabBar)
                .overlay(alignment: .bottom) {
                    if selected {
                        SelectionMark(namespace: marks) {
                            Rectangle().fill(palette.accent).frame(height: ShellMetrics.tabRule)
                        }
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityValue(mark.label ?? "")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
