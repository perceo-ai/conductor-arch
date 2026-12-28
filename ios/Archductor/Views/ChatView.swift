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
    /// Drafts, places and opened steps, which outlive this view.
    let pane: WorkspacePaneState
    @Environment(ShellState.self) private var shell
    @Environment(\.settling) private var settling
    @FocusState private var composerFocused: Bool

    init(store: ChatStore, chrome: ChatChrome? = nil, pane: WorkspacePaneState) {
        self.store = store
        self.chrome = chrome
        self.pane = pane
    }

    private var place: ChatPlace { pane.place(in: store.selectedThreadID) }

    /// The draft of the chat on show: switching tabs swaps it for that
    /// chat's own.
    private var draft: String {
        get { pane.drafts.text(for: store.selectedThreadID) }
        nonmutating set { pane.drafts.set(newValue, for: store.selectedThreadID) }
    }

    private var draftBinding: Binding<String> {
        Binding(get: { draft }, set: { draft = $0 })
    }

    var body: some View {
        VStack(spacing: 0) {
            chrome?.header
            // One per chat, so each opens where it was left.
            Transcript(store: store, place: place, composerFocused: composerFocused)
                .id(store.selectedThreadID)
                .fadesIn(on: store.selectedThreadID)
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
            if let menu = chrome?.menu {
                ToolbarItem(placement: .topBarTrailing) {
                    Menu { menu } label: { AppIcon.more.image }
                        .tint(palette.textStrong)
                        .accessibilityLabel("More")
                }
            }
        }
        .task(id: ObjectIdentifier(store)) { await store.observe() }
        .onChange(of: composerFocused) { _, focused in shell.typing = focused }
        .onDisappear { shell.typing = false }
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

    /// Everything pinned to the bottom edge, over a fade so text dissolves
    /// under it instead of being cut by a rule.
    private var dock: some View {
        VStack(spacing: 8) {
            if store.isStale, !settling {
                StaleBanner(isDisconnected: store.isDisconnected, cause: store.composerError)
            }
            if store.isBlocked { blockedBanner }
            stopCard
            if !store.waiting.isEmpty { queueStrip }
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

    /// Read again every minute: "Resets" becomes "It reset" by itself.
    @ViewBuilder private var stopCard: some View {
        if store.stopCard() != nil {
            TimelineView(.everyMinute) { context in
                if let card = store.stopCard(now: context.date) {
                    ChatStopCardView(card: card, busy: store.isAnsweringStop) { action in
                        Task { await store.answer(card, with: action) }
                    }
                }
            }
        }
    }

    private var queueStrip: some View {
        DisclosureGroup(isExpanded: Bindable(place).queueShown) {
            ForEach(store.waiting) { input in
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
                "\(store.waiting.count) queued turn\(store.waiting.count == 1 ? "" : "s")",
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

    /// The desktop's composer: one bordered box, the message above, and under
    /// it the agent's controls on the left and the one button on the right.
    private var composer: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.tight) {
            if let error = store.composerError {
                Text(error)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.danger)
                    .padding(.horizontal, ShellMetrics.tight)
            }
            VStack(alignment: .leading, spacing: 0) {
                TextField(
                    placeholder, text: draftBinding,
                    prompt: Text(placeholder).foregroundStyle(palette.textMuted), axis: .vertical)
                    .lineLimit(1...6)
                    .textFieldStyle(.plain)
                    .font(Typeface.body)
                    .foregroundStyle(palette.textStrong)
                    .tint(palette.accent)
                    .focused($composerFocused)
                    .padding(.horizontal, ShellMetrics.gap)
                    .padding(.top, ShellMetrics.gap)
                    .padding(.bottom, ShellMetrics.tight)
                    .accessibilityIdentifier("chat-composer")
                HStack(spacing: ShellMetrics.hair) {
                    if let thread = store.selectedThread {
                        agentControls(thread)
                    }
                    Spacer(minLength: ShellMetrics.tight)
                    composerButton
                }
                .padding(.horizontal, ShellMetrics.tight)
                .padding(.bottom, ShellMetrics.tight)
            }
            .panel(fill: \.popover, radius: Metrics.radiusLarge, border: \.borderHeavy)
        }
    }

    private var placeholder: String {
        store.planMode ? "Describe what to plan" : "Ask for a change"
    }

    /// Agent and model, reasoning effort, and Plan: the desktop's composer
    /// toolbar, as far as the phone can drive it.
    @ViewBuilder
    private func agentControls(_ thread: ChatThread) -> some View {
        let models = AgentModels.models(for: thread.provider)
        let agent = thread.model.map(AgentModels.label) ?? thread.provider.capitalized
        if models.isEmpty {
            ComposerChip(text: agent, opens: false, selected: false)
                .accessibilityLabel("Agent: \(agent)")
        } else {
            Menu {
                ForEach(models, id: \.self) { model in
                    Button {
                        Task { await store.setModel(model) }
                    } label: {
                        if model == thread.model {
                            Label(AgentModels.label(model), systemImage: AppIcon.menuCheck)
                        } else {
                            Text(AgentModels.label(model))
                        }
                    }
                    .disabled(!store.hasLiveSession)
                }
                needsSessionNote
            } label: {
                ComposerChip(text: agent, opens: true, selected: false)
            }
            .accessibilityLabel("Agent and model: \(agent)")

            let effort = thread.effortMode?.capitalized
            Menu {
                ForEach(AgentModels.efforts, id: \.self) { effort in
                    Button {
                        Task { await store.setEffort(effort) }
                    } label: {
                        if effort == thread.effortMode {
                            Label(effort.capitalized, systemImage: AppIcon.menuCheck)
                        } else {
                            Text(effort.capitalized)
                        }
                    }
                    .disabled(!store.hasLiveSession)
                }
                needsSessionNote
            } label: {
                ComposerChip(text: effort ?? "Effort", opens: true, selected: false)
            }
            .accessibilityLabel("Reasoning effort: \(effort ?? "not set")")
        }

        Button {
            let enabled = !store.planMode
            Task { await store.setPlanMode(enabled) }
        } label: {
            ComposerChip(text: "Plan", opens: false, selected: store.planMode)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(store.planMode ? .isSelected : [])
    }

    /// Model and effort switch on the live session, so they need one to
    /// exist; before that the menu says so rather than only greying out.
    @ViewBuilder
    private var needsSessionNote: some View {
        if !store.hasLiveSession {
            Section { Text("Send a message to start the agent") }
        }
    }

    @ViewBuilder
    private var composerButton: some View {
        // As on the desktop: Stop while a turn runs and there is nothing to
        // send; with something typed, Send, which queues behind the turn.
        if store.isTurnRunning && !canSend {
            Button {
                Task { await store.interrupt() }
            } label: {
                roundGlyph(AppIcon.stop.rawValue, ink: palette.content, fill: palette.textStrong)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Stop")
            .accessibilityIdentifier("chat-interrupt")
        } else {
            Button {
                let text = pane.drafts.take(for: store.selectedThreadID)
                // Wherever they were reading, the answer comes at the end.
                place.anchor = nil
                Task { await store.send(text) }
            } label: {
                roundGlyph(
                    AppIcon.send.rawValue,
                    ink: canSend ? palette.accentOn : palette.textMuted,
                    fill: canSend ? palette.accent : palette.selected)
                    .animation(Motion.change, value: canSend)
            }
            .buttonStyle(.plain)
            .disabled(!canSend)
            .accessibilityLabel("Send")
            .accessibilityIdentifier("chat-send")
        }
    }

    /// A round button a control-row tall, so it lines up with the chips.
    private func roundGlyph(_ name: String, ink: Color, fill: Color) -> some View {
        Glyph(name)
            .foregroundStyle(ink)
            .frame(width: ShellMetrics.sectionHeader, height: ShellMetrics.sectionHeader)
            .background(fill, in: Circle())
            .contentShape(Rectangle())
    }
}

/// One control in the composer's toolbar: what is chosen, and a chevron when
/// tapping it opens a list.
private struct ComposerChip: View {
    @Environment(\.palette) private var palette
    let text: String
    let opens: Bool
    let selected: Bool

    var body: some View {
        HStack(spacing: ShellMetrics.tight) {
            Text(text).font(selected ? Typeface.secondaryStrong : Typeface.secondary).lineLimit(1)
            if opens {
                AppIcon.expanded.small
            }
        }
        .foregroundStyle(selected ? palette.textStrong : palette.textMuted)
        .padding(.horizontal, ShellMetrics.gap)
        .frame(height: ShellMetrics.sectionHeader)
        .background(
            selected ? palette.selected : .clear,
            in: RoundedRectangle(cornerRadius: ShellMetrics.rowRadius, style: .continuous))
        .contentShape(Rectangle())
    }
}

/// The conversation itself.
private struct Transcript: View {
    let store: ChatStore
    let place: ChatPlace
    let composerFocused: Bool
    @State private var keeper: TranscriptKeeper
    /// Whether the end was on screen when the composer took focus: opening the
    /// keyboard should keep the newest message in view, but not drag back
    /// someone who had scrolled up to read.
    @State private var keepTail = false

    init(store: ChatStore, place: ChatPlace, composerFocused: Bool) {
        self.store = store
        self.place = place
        self.composerFocused = composerFocused
        _keeper = State(initialValue: TranscriptKeeper(place: place))
    }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    let items = store.items
                    if store.hasEarlier { EarlierMessagesButton(store: store) }
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                        TimelineRow(item: item, place: place)
                            .background(TranscriptRowMarker(item: item.id, keeper: keeper))
                            .padding(.top, index == 0 ? 0 : gap(before: item, after: items[index - 1]))
                            // Part of the last row, not a row of its own to
                            // scroll to: with one, the stack asked for another
                            // layout on every frame at some pane heights, and
                            // the app hung as the keyboard rose.
                            .padding(.bottom, index == items.count - 1 ? 24 : 0)
                            .id(item.id)
                    }
                }
                .padding(.horizontal, Metrics.pageInset)
                .padding(.top, 12)
                .background(TranscriptProbe(keeper: keeper))
            }
            .scrollDismissesKeyboard(.interactively)
            .refreshable { await store.refreshAll() }
            .overlay {
                if store.items.isEmpty, !store.hasEarlier {
                    if store.timelineLoaded {
                        EmptyStateView(
                            title: "No messages yet", systemImage: "bubble.left",
                            detail: "Send a message to start the chat.", fill: \.content)
                    } else if !store.isStale {
                        PatientSpinner()
                    }
                }
            }
            // Following the end is the whole point of watching from a phone,
            // for as long as the end is what is being read.
            .onChange(of: store.items.last?.id) { old, _ in
                guard old != nil, place.atTail else { return }
                follow(proxy, animated: true)
            }
            .onChange(of: store.items.last?.body) { old, _ in
                guard old != nil, place.atTail else { return }
                follow(proxy, animated: false)
            }
            // Where it was left, or the end: once it is here, whether it was
            // here already or has just been read.
            .onAppear { putBack(proxy) }
            // Older messages went in above: what was being read stays put.
            .onChange(of: store.items.first?.id) { old, _ in if old != nil { putBack(proxy) } }
            .onChange(of: store.timelineLoaded) { _, loaded in if loaded { putBack(proxy) } }
            .onGeometryChange(for: CGFloat.self, of: \.size.width) { _ in putBack(proxy) }
            .onChange(of: composerFocused) { _, focused in keepTail = focused && place.atTail }
            .onReceive(NotificationCenter.default.publisher(
                for: UIResponder.keyboardDidShowNotification)
            ) { _ in
                guard keepTail else { return }
                follow(proxy, animated: true)
            }
        }
    }

    private func follow(_ proxy: ScrollViewProxy, animated: Bool) {
        keeper.follow {
            withAnimation(animated ? Motion.travel : nil) {
                proxy.scrollTo(store.items.last?.id, anchor: .bottom)
            }
        }
    }

    private func putBack(_ proxy: ScrollViewProxy) {
        guard !store.items.isEmpty else { return }
        keeper.putBack(items: store.items) { item in
            // At once: it opens where it was left, rather than going there.
            withTransaction(\.disablesAnimations, true) {
                proxy.scrollTo(item ?? store.items.last?.id, anchor: item == nil ? .bottom : .top)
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
}

/// The way to what came before the newest messages, in the desktop's words.
private struct EarlierMessagesButton: View {
    @Environment(\.palette) private var palette
    let store: ChatStore
    @State private var loading = false

    var body: some View {
        Button {
            loading = true
            Task {
                await store.showEarlier()
                loading = false
            }
        } label: {
            HStack(spacing: ShellMetrics.gap) {
                if loading { ProgressView().controlSize(.mini).tint(palette.textMuted) }
                Text("Show earlier messages")
            }
        }
        .buttonStyle(QuietButtonStyle())
        .disabled(loading)
        .frame(maxWidth: .infinity)
        .padding(.bottom, 14)
        .accessibilityIdentifier("chat-show-earlier")
    }
}

struct TimelineRow: View {
    @Environment(\.palette) private var palette
    let item: ProjectionItem
    let place: ChatPlace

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
            ActivityRow(item: item, place: place)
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
    let place: ChatPlace

    private var expanded: Bool { place.expanded.contains(item.id) }

    private var isReasoning: Bool { item.renderClass == "reasoning_card" }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                withAnimation(Motion.travel) {
                    if expanded { place.expanded.remove(item.id) } else { place.expanded.insert(item.id) }
                }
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
            Glyph(item.symbolName, size: ShellMetrics.iconSmall)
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
