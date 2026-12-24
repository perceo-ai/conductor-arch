import ArchcarKit
import SwiftUI

/// One conversation: the transcript, what is queued behind it, and whatever the
/// agent is currently blocked on.
struct ChatView: View {
    @Environment(\.palette) private var palette
    let store: ChatStore
    /// What a caller adds around the conversation; the Archductor screen uses
    /// it for its title, its WATCHING strip and its menu.
    let chrome: ChatChrome?
    @State private var draft = ""
    @State private var showQueue = false
    @FocusState private var composerFocused: Bool
    /// Whether the end of the transcript is on screen. Only read when the
    /// composer takes focus: opening the keyboard should keep the newest
    /// message in view, but not drag back someone who had scrolled up to read.
    @State private var isAtTail = false
    @State private var keepTail = false

    init(store: ChatStore, chrome: ChatChrome? = nil) {
        self.store = store
        self.chrome = chrome
    }

    var body: some View {
        VStack(spacing: 0) {
            chrome?.header
            transcript
            // Below the transcript rather than inset over it: `scrollTo` does
            // not count an inset, so the newest message would land behind the
            // composer. The dock's fade supplies the overlap.
            dock
        }
        .background(palette.content.ignoresSafeArea())
        .navigationTitle(chrome?.title ?? store.selectedThread?.title ?? "Chat")
        .navigationBarTitleDisplayMode(.inline)
        // A conversation is a full-screen surface: leaving the tab bar up
        // squeezes the composer against it and wastes the only vertical space
        // a phone has.
        .toolbar(.hidden, for: .tabBar)
        .toolbarBackground(palette.content, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .principal) { titleView }
            ToolbarItem(placement: .topBarTrailing) {
                ChatOptionsMenu(store: store, extra: chrome?.menu)
            }
        }
        .task { await store.observe() }
    }

    private var titleView: some View {
        VStack(spacing: 1) {
            Text(chrome?.title ?? store.selectedThread?.title ?? "Chat")
                .font(Typeface.bodyStrong.weight(.semibold))
                .foregroundStyle(palette.textStrong)
            Text(subtitle)
                .font(Typeface.micro)
                .foregroundStyle(palette.textMuted)
        }
        .lineLimit(1)
        .accessibilityElement(children: .combine)
    }

    private var subtitle: String {
        if let chrome { return chrome.subtitle }
        guard let thread = store.selectedThread else { return store.workspace }
        let agent = thread.model.map(AgentModels.label) ?? thread.provider.capitalized
        return "\(store.workspace) · \(agent)"
    }

    private static let tailID = "transcript-tail"

    private var transcript: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    let items = store.items
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                        TimelineRow(item: item)
                            .padding(.top, index == 0 ? 0 : gap(before: item, after: items[index - 1]))
                            .id(item.id)
                    }
                    Color.clear
                        .frame(height: 24)
                        .id(Self.tailID)
                        .onAppear { isAtTail = true }
                        .onDisappear { isAtTail = false }
                }
                .padding(.horizontal, Metrics.pageInset)
                .padding(.top, 12)
            }
            .scrollDismissesKeyboard(.interactively)
            .refreshable { await store.refreshAll() }
            .overlay {
                if store.items.isEmpty {
                    EmptyStateView(
                        title: "No messages yet", systemImage: "bubble.left",
                        detail: "Send a message to start the chat.", fill: \.content)
                }
            }
            // Following the tail is the whole point of watching from a phone.
            .onChange(of: store.items.last?.id) { _, last in
                guard last != nil else { return }
                withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(Self.tailID, anchor: .bottom) }
            }
            .onChange(of: store.items.last?.body) { _, _ in
                proxy.scrollTo(Self.tailID, anchor: .bottom)
            }
            // A chat opened from the Chats tab arrives already loaded, so
            // neither change above fires for it.
            .onAppear { proxy.scrollTo(Self.tailID, anchor: .bottom) }
            .onChange(of: composerFocused) { _, focused in keepTail = focused && isAtTail }
            .onReceive(NotificationCenter.default.publisher(
                for: UIResponder.keyboardDidShowNotification)
            ) { _ in
                guard keepTail else { return }
                withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(Self.tailID, anchor: .bottom) }
            }
        }
    }

    /// Consecutive tool rows read as one block of work; a new question opens
    /// the widest gap, so turns are visible at a glance.
    private func gap(before item: ProjectionItem, after previous: ProjectionItem) -> CGFloat {
        switch (previous.presentation, item.presentation) {
        case (.card, .card): 0
        case (_, .userMessage): 30
        case (.userMessage, _): 22
        default: 14
        }
    }

    /// Everything pinned to the bottom edge, over a fade so text dissolves
    /// under it instead of being cut by a rule.
    private var dock: some View {
        VStack(spacing: 8) {
            if store.isStale {
                StaleBanner(isDisconnected: store.isDisconnected, cause: store.composerError)
            }
            if store.isBlocked { blockedBanner }
            if !store.queued.isEmpty { queueStrip }
            composer
        }
        .padding(.horizontal, 12)
        .padding(.top, 4)
        .padding(.bottom, 8)
        .background {
            // Under the keyboard too: its corners are rounded, and whatever is
            // behind them shows.
            palette.content.ignoresSafeArea(edges: .bottom)
        }
        .overlay(alignment: .top) {
            LinearGradient(
                colors: [palette.content.opacity(0), palette.content],
                startPoint: .top, endPoint: .bottom)
                .frame(height: 24)
                .offset(y: -24)
                .allowsHitTesting(false)
        }
    }

    private var blockedBanner: some View {
        ForEach(store.pendingInteractions) { interaction in
            NavigationLink {
                InteractionView(store: store, interaction: interaction)
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "hand.raised.fill")
                        .foregroundStyle(palette.warning)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(interaction.title)
                            .font(Typeface.bodyStrong)
                            .foregroundStyle(palette.textStrong)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                        Text(interaction.kindLabel)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.textMuted)
                    }
                    Spacer(minLength: 6)
                    Image(systemName: "chevron.right")
                        .font(Typeface.micro.weight(.semibold))
                        .foregroundStyle(palette.textQuiet)
                }
                .padding(Metrics.rowInset)
                .background(palette.tint(.warning).fill)
                .contentShape(Rectangle())
                .clipShape(RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
                .panel(fill: \.popover, radius: Metrics.radiusLarge)
            }
            .buttonStyle(.plain)
        }
    }

    private var queueStrip: some View {
        DisclosureGroup(isExpanded: $showQueue) {
            ForEach(store.queued) { input in
                HStack(spacing: 14) {
                    Text(input.displayText)
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.text)
                        .lineLimit(2)
                    Spacer()
                    Button {
                        Task { await store.moveQueued(input, up: true) }
                    } label: {
                        Image(systemName: "arrow.up").foregroundStyle(palette.textMuted)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Move up")
                    Button(role: .destructive) {
                        Task { await store.removeQueued(input) }
                    } label: {
                        Image(systemName: "trash").foregroundStyle(palette.danger)
                    }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Remove")
                }
                .padding(.top, 10)
            }
        } label: {
            Label(
                "\(store.queued.count) queued turn\(store.queued.count == 1 ? "" : "s")",
                systemImage: "tray.full")
                .font(Typeface.secondary)
                .foregroundStyle(palette.textMuted)
        }
        .tint(palette.textMuted)
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, 10)
        .panel(fill: \.raised, radius: Metrics.radiusLarge)
    }

    private var canSend: Bool {
        !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !store.isSending
    }

    private var composer: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let error = store.composerError {
                Text(error)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.danger)
                    .padding(.horizontal, 6)
            }
            HStack(alignment: .bottom, spacing: 4) {
                TextField(
                    "Message", text: $draft,
                    prompt: Text("Message").foregroundStyle(palette.textMuted), axis: .vertical)
                    .lineLimit(1...6)
                    .textFieldStyle(.plain)
                    .font(Typeface.body)
                    .foregroundStyle(palette.textStrong)
                    .tint(palette.accent)
                    .focused($composerFocused)
                    .padding(.leading, 18)
                    .padding(.vertical, 13)
                    .accessibilityIdentifier("chat-composer")
                composerButton
            }
            .frame(minHeight: Metrics.composerHeight)
            .panel(fill: \.popover, radius: Metrics.composerRadius, border: \.borderHeavy)
            .shadow(color: .black.opacity(0.10), radius: 12, y: 4)
        }
    }

    @ViewBuilder
    private var composerButton: some View {
        if store.isTurnRunning {
            // A running turn gets a stop, not a second send: queueing
            // behind your own unread reply is rarely what you meant.
            Button {
                Task { await store.interrupt() }
            } label: {
                roundGlyph("stop.fill", size: 13, ink: palette.content, fill: palette.textStrong)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Interrupt this turn")
            .accessibilityIdentifier("chat-interrupt")
        } else {
            Button {
                let text = draft
                draft = ""
                Task { await store.send(text) }
            } label: {
                roundGlyph(
                    "arrow.up", size: 16,
                    ink: canSend ? palette.accentOn : palette.textMuted,
                    fill: canSend ? palette.accent : palette.selected)
                    .animation(.easeOut(duration: 0.15), value: canSend)
            }
            .buttonStyle(.plain)
            .disabled(!canSend)
            .accessibilityLabel("Send")
            .accessibilityIdentifier("chat-send")
        }
    }

    /// A round button whose touch target is the full height of the composer.
    private func roundGlyph(_ name: String, size: CGFloat, ink: Color, fill: Color) -> some View {
        Image(systemName: name)
            .font(.system(size: size, weight: .bold))
            .foregroundStyle(ink)
            .frame(width: Metrics.composerButton, height: Metrics.composerButton)
            .background(fill, in: Circle())
            .frame(width: Metrics.composerHeight, height: Metrics.composerHeight)
            .contentShape(Rectangle())
    }
}

struct TimelineRow: View {
    @Environment(\.palette) private var palette
    let item: ProjectionItem

    var body: some View {
        switch item.presentation {
        case .userMessage:
            // An Archductor's chat receives daemon-posted watch digests as
            // user messages; they read as a card, not as something typed.
            if let digest = ArchductorWatchDigest.parse(item.displayBody) {
                WatchDigestCard(digest: digest)
            } else {
                userBubble
            }
        case .assistantMessage:
            MarkdownText(source: item.displayBody)
        case .card:
            ActivityRow(item: item)
        }
    }

    private var userBubble: some View {
        HStack(spacing: 0) {
            Spacer(minLength: 52)
            Text(item.displayBody)
                .font(Typeface.body)
                .lineSpacing(3)
                .foregroundStyle(palette.textStrong)
                .textSelection(.enabled)
                .padding(.horizontal, 14)
                .padding(.vertical, 10)
                .background(
                    palette.selected,
                    in: RoundedRectangle(cornerRadius: Metrics.radiusLarge, style: .continuous))
        }
    }
}

/// Plan mode, model and effort for the chat on show.
///
/// Its own view so it can sit in a navigation bar or in the workspace pane's
/// tab strip, which has no bar.
struct ChatOptionsMenu: View {
    @Environment(\.palette) private var palette
    let store: ChatStore
    /// Items a caller puts at the top.
    var extra: AnyView?

    var body: some View {
        Menu {
            if let menu = extra {
                Section { menu }
            }
            Toggle("Plan mode", isOn: Binding(
                get: { store.planMode },
                set: { enabled in Task { await store.setPlanMode(enabled) } }))

            if let thread = store.selectedThread {
                // Model and effort switch on the live session, so they
                // need one to exist; before that the menu says so
                // rather than offering a control that cannot work.
                let models = AgentModels.models(for: thread.provider)
                if !models.isEmpty {
                    Menu("Model") {
                        ForEach(models, id: \.self) { model in
                            Button {
                                Task { await store.setModel(model) }
                            } label: {
                                if model == thread.model {
                                    Label(AgentModels.label(model), systemImage: "checkmark")
                                } else {
                                    Text(AgentModels.label(model))
                                }
                            }
                        }
                    }
                    .disabled(!store.hasLiveSession)

                    Menu("Effort") {
                        ForEach(AgentModels.efforts, id: \.self) { effort in
                            Button {
                                Task { await store.setEffort(effort) }
                            } label: {
                                if effort == thread.effortMode {
                                    Label(effort.capitalized, systemImage: "checkmark")
                                } else {
                                    Text(effort.capitalized)
                                }
                            }
                        }
                    }
                    .disabled(!store.hasLiveSession)
                }

                Section {
                    Text(thread.model.map(AgentModels.label) ?? thread.provider)
                    if !store.hasLiveSession {
                        Text("Send a turn to start the session")
                    }
                }
            }
        } label: {
            Image(systemName: "ellipsis")
        }
        .tint(palette.textStrong)
        .accessibilityLabel("Chat options")
    }
}

/// Chrome a caller puts around `ChatView`: a title pair, a header above the
/// transcript, and items at the top of the options menu.
struct ChatChrome {
    var title: String
    var subtitle: String
    var header: AnyView?
    var menu: AnyView?
}

/// Something the agent did, as one quiet line that opens to show its output.
struct ActivityRow: View {
    @Environment(\.palette) private var palette
    let item: ProjectionItem
    @State private var expanded = false

    private var isReasoning: Bool { item.renderClass == "reasoning_card" }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                withAnimation(.easeOut(duration: 0.18)) { expanded.toggle() }
            } label: {
                label
            }
            .buttonStyle(.plain)
            .accessibilityHint(expanded ? "Hides the output" : "Shows the output")

            if expanded {
                if isReasoning {
                    MarkdownText(source: item.displayBody)
                        .padding(.leading, 26)
                        .padding(.bottom, 8)
                } else {
                    Text(item.displayBody)
                        .font(Typeface.code)
                        .foregroundStyle(palette.codeText)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(12)
                        .panel(fill: \.codeSurface, radius: Metrics.radiusMedium)
                        .padding(.bottom, 8)
                }
            }
        }
    }

    private var label: some View {
        // Verb plus what it acted on, the same split the desktop makes,
        // so "Ran cargo test" does not read as "Ran Ran cargo test".
        let split = ChatFormat.verbChip(renderClass: item.renderClass, title: item.title)
        let failed = item.renderClass == "error_card"
        return HStack(spacing: 8) {
            Image(systemName: item.symbolName)
                .font(Typeface.micro)
                .foregroundStyle(failed ? palette.danger : palette.textQuiet)
                .frame(width: 18)
            Text(isReasoning ? "Thought" : split.verb)
                .font(Typeface.secondary.weight(.medium))
                .foregroundStyle(failed ? palette.danger : palette.textMuted)
            if !split.chip.isEmpty, !isReasoning || split.chip != "Reasoning" {
                Text(split.chip)
                    .font(isReasoning ? Typeface.secondary : Typeface.monoSmall)
                    .foregroundStyle(palette.textMuted)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            if item.isStreaming {
                ProgressView().controlSize(.mini).tint(palette.textMuted)
            }
            Image(systemName: "chevron.right")
                .font(.system(size: 9, weight: .semibold))
                .foregroundStyle(palette.textQuiet)
                .rotationEffect(.degrees(expanded ? 90 : 0))
            Spacer(minLength: 0)
        }
        .padding(.vertical, 7)
        .contentShape(Rectangle())
    }
}

extension ProviderInteraction {
    var kindLabel: String {
        switch kind {
        case .permission: "Wants permission"
        case .userQuestion: "Asked you a question"
        case .planApproval: "Wants plan approval"
        case .unknown: "Needs you"
        }
    }
}
