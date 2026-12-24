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
    /// The chat to show first; the newest one otherwise.
    var opening: Int64?

    @State private var sideShown = false
    @State private var panel: SidePanel = .changes
    @State private var store: ChatStore?
    @State private var review: ReviewStore?
    @State private var files: FilesStore?
    @State private var terminal: TerminalStore?
    @State private var summary: SummaryStore?
    @State private var scripts: ScriptsStore?
    @State private var creating = false
    /// Where a confirmed transfer is going, and whether to stop live agents.
    @State private var transferTarget: SavedDaemon?

    /// Drafts and a transfer under way, which outlive this view: it is
    /// rebuilt whenever another of the workspace's chats is opened, or the
    /// workspace is left and opened again.
    private var paneState: WorkspacePaneState {
        model.paneStates.state(daemon: model.activeDaemon?.id ?? "", workspace: workspace.id)
    }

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
                Rectangle().fill(palette.border).frame(height: ShellMetrics.border)
            }
            // Both stay alive, so a draft in the composer or a place in the
            // file tree survives a look at the other.
            ZStack {
                chatSide.shown(!sideShown)
                panelSide.shown(sideShown)
            }
        }
        .background(palette.bg)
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
                get: { paneState.liveSessionTarget != nil },
                set: { if !$0 { paneState.liveSessionTarget = nil } }),
            presenting: paneState.liveSessionTarget
        ) { daemon in
            Button("Stop it and transfer", role: .destructive) { startTransfer(to: daemon, force: true) }
            Button("Cancel", role: .cancel) {}
        } message: { _ in
            Text(paneState.transferError ?? "")
        }
        .alert(
            "Transfer stopped",
            isPresented: Binding(
                get: { paneState.transferError != nil && paneState.liveSessionTarget == nil },
                set: { if !$0 { paneState.transferError = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(paneState.transferError ?? "")
        }
        // While it moves, nothing here may touch the source: a turn sent now
        // would restart its agent after the transcript and branch were taken,
        // and the final archive would strand that work. The lock is the
        // workspace's, not this view's, so opening the workspace again while
        // it moves finds it still locked.
        .disabled(paneState.isTransferring)
        .overlay {
            if let transferring = paneState.transferringTo {
                ZStack {
                    Color.black.opacity(0.25).ignoresSafeArea()
                    ProgressView("Moving to \(transferring.label)…")
                        .padding(18)
                        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
                }
                .contentShape(Rectangle())
            }
        }
        .task {
            guard store == nil, let session = model.session else { return }
            let store = ChatStore(session: session, workspace: workspace.name)
            self.store = store
            let review = ReviewStore(session: session, workspace: workspace.name)
            self.review = review
            files = FilesStore(session: session, workspace: workspace.name)
            // The shell is only spawned when the Terminal panel is opened; a
            // workspace should not gain a process because someone looked at it.
            terminal = TerminalStore(session: session, workspace: workspace.name)
            summary = SummaryStore(session: session, workspace: workspace.name)
            scripts = ScriptsStore(
                session: session, workspace: workspace.name, repository: workspace.repositoryName)
            await store.loadThreads(opening: opening)
            await review.refreshAll()
        }
        // Renamed by the daemon, often after a chat's first message: the
        // stores carry on under the new name, and nothing on screen is lost.
        .onChange(of: workspace.name) { _, name in
            store?.rename(to: name)
            review?.rename(to: name)
            files?.rename(to: name)
            terminal?.rename(to: name)
            summary?.rename(to: name)
            scripts?.rename(to: name)
        }
        // Keyed on the store, which the task above makes: started alongside
        // it, this one would find nothing to watch and never run again.
        .task(id: review.map(ObjectIdentifier.init)) {
            // Keeps the review panels live while the workspace is open, so a
            // turn that writes files updates the changes list without a pull.
            guard let review else { return }
            await review.observe()
        }
    }

    private func startTransfer(to daemon: SavedDaemon, force: Bool) {
        // Held by the workspace's state rather than this view, which may be
        // gone before the transfer ends.
        let state = paneState
        guard state.beginTransfer(to: daemon) else { return }
        let name = workspace.name
        let workspaceID = workspace.id
        Task {
            defer { state.endTransfer() }
            do {
                try await model.transfer(workspace: name, to: daemon, force: force)
                if shell.shows(workspaceID: workspaceID) { shell.route = .attention }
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
                .disabled(paneState.isTransferring)
                .accessibilityLabel("Transfer workspace")
            }
            SidebarIconButton(
                icon: .sidePanel,
                label: sideShown ? "Collapse side panel" : "Expand side panel"
            ) {
                sideShown.toggle()
            }
            .accessibilityAddTraits(sideShown ? .isSelected : [])
        }
        .padding(.horizontal, ShellMetrics.gap)
        .frame(height: ShellMetrics.paneBar)
    }

    // MARK: Chat

    @ViewBuilder
    private var chatSide: some View {
        if let store {
            NavigationStack {
                VStack(spacing: 0) {
                    if !barsHidden {
                        ChatTabStrip(store: store, creating: $creating)
                        Rectangle().fill(palette.border).frame(height: ShellMetrics.border)
                    }
                    if !store.threads.isEmpty {
                        ChatView(store: store, drafts: paneState.drafts)
                    } else if case .failed(let reason) = store.threadList {
                        // Not "No chats yet": there may be chats, unread.
                        EmptyStateView(
                            title: "Chats did not load", systemImage: "exclamationmark.bubble",
                            detail: reason,
                            action: (label: "Try again", run: {
                                Task { await store.loadThreads(opening: opening) }
                            }))
                    } else if store.threadList == .loading {
                        ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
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
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    // MARK: Side panel

    private var panelSide: some View {
        NavigationStack {
            VStack(spacing: 0) {
                PullRequestStrip(
                    workspace: workspace, chat: store,
                    asked: { sideShown = false },
                    needsChat: {
                        sideShown = false
                        creating = true
                    })
                Rectangle().fill(palette.border).frame(height: ShellMetrics.border)
                PanelTabStrip(items: SidePanel.allCases, title: \.rawValue, selection: $panel)
                Rectangle().fill(palette.border).frame(height: ShellMetrics.border)

                SidePanelContent(
                    panel: panel, workspace: workspace, shown: sideShown, chat: store, review: review,
                    files: files, terminal: terminal, summary: summary, scripts: scripts,
                    asked: { sideShown = false })
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
            .background(palette.bg)
            .toolbar(.hidden, for: .navigationBar)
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
    let chat: ChatStore?
    let review: ReviewStore?
    let files: FilesStore?
    let terminal: TerminalStore?
    let summary: SummaryStore?
    let scripts: ScriptsStore?
    let asked: () -> Void

    var body: some View {
        switch panel {
        case .summary:
            if let summary {
                SummaryPanel(store: summary, threadID: chat?.selectedThread?.id)
            } else {
                ProgressView()
            }
        case .setup, .run:
            if let scripts {
                ScriptPanel(
                    store: scripts, kind: panel == .setup ? .setup : .run,
                    running: workspace.runRunning, chat: chat, asked: asked)
                // One view per script, so each keeps its own polling.
                .id(panel)
            } else {
                ProgressView()
            }
        case .changes:
            if let review { ChangesPanel(store: review) } else { ProgressView() }
        case .checks:
            if let review { ChecksPanel(store: review) } else { ProgressView() }
        case .todos:
            if let review { TodosPanel(store: review) } else { ProgressView() }
        case .files:
            if let files { FilesPanel(store: files) } else { ProgressView() }
        case .terminal:
            // Only built once it is the panel on show: a workspace should
            // not gain a shell because someone looked at it.
            if let terminal, shown { TerminalPanel(store: terminal) } else { ProgressView() }
        }
    }
}

private extension View {
    /// Keeps a view alive but out of sight, out of reach and unspoken.
    func shown(_ shown: Bool) -> some View {
        opacity(shown ? 1 : 0)
            .allowsHitTesting(shown)
            .accessibilityHidden(!shown)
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

    var body: some View {
        HStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 0) {
                        ForEach(store.threads) { thread in
                            ChatTab(
                                title: thread.title.isEmpty ? "New chat" : thread.title,
                                selected: thread.id == store.selectedThreadID,
                                mark: store.mark(for: thread)
                            ) {
                                Task { await store.select(threadID: thread.id) }
                            }
                            .accessibilityIdentifier("chat-tab-\(thread.id)")
                            .id(thread.id)
                        }
                    }
                }
                .onChange(of: store.selectedThreadID) { _, selected in
                    guard let selected else { return }
                    withAnimation(.easeOut(duration: Theme.Motion.base)) { proxy.scrollTo(selected) }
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
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: ShellMetrics.tight) {
                // The desktop's marks: a spinner while the agent works, a
                // question's dot in the warning colour, unseen work faint.
                switch mark.indicator {
                case .spinner:
                    ProgressView()
                        .controlSize(.mini)
                        .tint(palette.textMuted)
                        .accessibilityHidden(true)
                case .dot(let tone):
                    Circle()
                        .fill(tone == .warning ? palette.warning : palette.textQuiet)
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
                        Rectangle().fill(palette.accent).frame(height: ShellMetrics.tabRule)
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

struct NewChatSheet: View {
    @Environment(\.palette) private var palette
    let store: ChatStore
    @Environment(\.dismiss) private var dismiss
    @Environment(AppModel.self) private var model
    @State private var provider = "codex"
    @State private var title = ""
    @State private var working = false
    @State private var providers: [AgentProvider] = []

    var body: some View {
        NavigationStack {
            ThemedForm {
                Picker("Agent", selection: $provider) {
                    // The registry comes from the daemon, so an agent added
                    // there shows up here without an app update.
                    ForEach(providers) { agent in
                        Text(agent.displayName).tag(agent.providerKey)
                    }
                }
                TextField("Title", text: $title)
                if let guidance = providers.first(where: { $0.providerKey == provider })?.authGuidance,
                   !guidance.isEmpty {
                    Text(guidance).font(Typeface.micro).foregroundStyle(palette.textMuted)
                }
            }
            .task {
                guard providers.isEmpty, let session = model.session else { return }
                providers = await AgentProviderCatalog.launchable(session: session)
                if let first = providers.first, !providers.contains(where: { $0.providerKey == provider }) {
                    provider = first.providerKey
                }
            }
            .navigationTitle("New chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        working = true
                        Task {
                            let name = title.trimmingCharacters(in: .whitespacesAndNewlines)
                            _ = await store.createThread(
                                provider: provider,
                                title: name.isEmpty ? "From phone" : name)
                            working = false
                            dismiss()
                        }
                    }
                    .disabled(working)
                }
            }
        }
    }
}
