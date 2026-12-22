import ArchcarKit
import SwiftUI

// An Archductor's own screens and the pieces shared by the Chats tab: the
// chat with its WATCHING strip, the actions menu, and the rename / targets /
// delete flows behind it.

// MARK: - Actions

/// One of the flows the actions menu starts.
enum ArchductorAction: Identifiable {
    case rename(Archductor)
    case targets(Archductor)
    case delete(Archductor)

    var archductor: Archductor {
        switch self {
        case .rename(let archductor), .targets(let archductor), .delete(let archductor): archductor
        }
    }

    var id: String {
        switch self {
        case .rename(let archductor): "rename-\(archductor.id)"
        case .targets(let archductor): "targets-\(archductor.id)"
        case .delete(let archductor): "delete-\(archductor.id)"
        }
    }
}

/// Targets, Pause/Resume updates, Rename, Delete — the same items in a row's
/// context menu and the Archductor screen's toolbar menu.
struct ArchductorMenuItems: View {
    let archductor: Archductor
    let store: ArchductorsStore
    @Binding var action: ArchductorAction?

    var body: some View {
        Button {
            action = .targets(archductor)
        } label: {
            Label("Targets…", systemImage: "scope")
        }
        Button {
            Task { await store.setPaused(archductor.id, !archductor.watchPaused) }
        } label: {
            Label(
                archductor.watchPaused ? "Resume updates" : "Pause updates",
                systemImage: archductor.watchPaused ? "play" : "pause")
        }
        Button {
            action = .rename(archductor)
        } label: {
            Label("Rename…", systemImage: "pencil")
        }
        Button(role: .destructive) {
            action = .delete(archductor)
        } label: {
            Label("Delete…", systemImage: "trash")
        }
    }
}

/// Hosts the rename alert, the targets sheet, and the delete confirmation for
/// whichever `ArchductorAction` is set.
struct ArchductorActionsModifier: ViewModifier {
    @Binding var action: ArchductorAction?
    let store: ArchductorsStore?
    var onDeleted: () -> Void = {}
    @State private var newName = ""
    /// Raised only after `newName` holds the current name, so the alert's
    /// field never opens on a stale one.
    @State private var showRename = false

    private func binding(_ matches: @escaping (ArchductorAction) -> Bool) -> Binding<Bool> {
        Binding(
            get: { action.map(matches) ?? false },
            set: { if !$0 { action = nil } })
    }

    private var targetsItem: Binding<Archductor?> {
        Binding(
            get: { if case .targets(let archductor)? = action { archductor } else { nil } },
            set: { if $0 == nil { action = nil } })
    }

    func body(content: Content) -> some View {
        let pending = action?.archductor
        content
            .sheet(item: targetsItem) { archductor in
                if let store {
                    ArchductorTargetsSheet(archductor: store.archductor(id: archductor.id) ?? archductor, store: store)
                }
            }
            .alert(
                "Rename Archductor",
                isPresented: Binding(
                    get: { showRename },
                    set: { shown in
                        showRename = shown
                        if !shown { action = nil }
                    })
            ) {
                TextField("Name", text: $newName)
                Button("Cancel", role: .cancel) {}
                Button("Rename") {
                    guard let store, let pending else { return }
                    let name = newName
                    Task { await store.rename(pending.id, to: name) }
                }
            }
            .confirmationDialog(
                "Delete \(pending?.name ?? "this Archductor")?",
                isPresented: binding { if case .delete = $0 { true } else { false } },
                titleVisibility: .visible
            ) {
                Button("Delete", role: .destructive) {
                    guard let store, let pending else { return }
                    Task {
                        if await store.delete(pending.id) { onDeleted() }
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Its chat closes and its watch list is dropped. The workspaces and chats it watched are not touched.")
            }
            .onChange(of: action?.id) { _, _ in
                guard case .rename(let archductor)? = action else { return }
                newName = archductor.name
                showRename = true
            }
    }
}

extension View {
    func archductorActions(
        _ action: Binding<ArchductorAction?>, store: ArchductorsStore?, onDeleted: @escaping () -> Void = {}
    ) -> some View {
        modifier(ArchductorActionsModifier(action: action, store: store, onDeleted: onDeleted))
    }
}

// MARK: - Chips

/// One watched target. A workspace shows a state dot and what it is doing; a
/// chat shows its title and the workspace it lives in.
struct ArchductorTargetChip: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    let target: ArchductorTarget

    var body: some View {
        HStack(spacing: 5) {
            switch target {
            case .workspace(let name):
                let state = ArchductorTargetState.workspace(
                    model.workspaces?.workspaces.first { $0.name == name })
                Circle().fill(color(state.tone)).frame(width: 7, height: 7)
                Text(name).foregroundStyle(palette.textStrong)
                Text(state.label).foregroundStyle(palette.textMuted)
            case .chat(let workspace, _, _):
                Image(systemName: "bubble.left")
                    .font(.system(size: 10))
                    .foregroundStyle(palette.textMuted)
                Text(target.label).foregroundStyle(palette.textStrong)
                if let workspace {
                    Text("· \(workspace)").foregroundStyle(palette.textMuted)
                }
            case .unknown(let kind):
                Text(kind).foregroundStyle(palette.textMuted)
            }
        }
        .font(Typeface.micro.weight(.medium))
        .lineLimit(1)
        .padding(.horizontal, 9)
        .padding(.vertical, 5)
        .background(palette.raised, in: Capsule())
        .overlay(Capsule().strokeBorder(palette.border, lineWidth: Metrics.hairline))
        .accessibilityElement(children: .combine)
    }

    private func color(_ tone: ArchductorTargetState.Tone) -> Color {
        switch tone {
        case .warn: palette.warning
        case .ok: palette.success
        case .muted: palette.textFaint
        }
    }
}

/// The strip across the top of an Archductor's chat: what it watches, a way to
/// add to that, and whether updates are paused.
struct ArchductorWatchingStrip: View {
    @Environment(\.palette) private var palette
    let archductor: Archductor
    let error: String?
    let onAdd: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 8) {
                Text("WATCHING")
                    .font(Typeface.micro.weight(.semibold))
                    .tracking(0.6)
                    .foregroundStyle(palette.textFaint)
                if archductor.watchPaused {
                    TintChip(text: "Updates paused", systemImage: "pause.fill", kind: .warning)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, Metrics.pageInset)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(Array(archductor.targets.enumerated()), id: \.offset) { _, target in
                        if case .unknown = target {} else { ArchductorTargetChip(target: target) }
                    }
                    Button(action: onAdd) {
                        Label("Add", systemImage: "plus")
                            .font(Typeface.micro.weight(.medium))
                            .foregroundStyle(palette.textMuted)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 5)
                            .overlay(
                                Capsule().strokeBorder(
                                    palette.borderStrong,
                                    style: StrokeStyle(lineWidth: Metrics.hairline, dash: [3, 3])))
                            .contentShape(Capsule())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Add watch targets")
                    .accessibilityIdentifier("archductor-add-target")
                }
                .padding(.horizontal, Metrics.pageInset)
            }
            if let error {
                Text(error)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.danger)
                    .padding(.horizontal, Metrics.pageInset)
            }
        }
        .padding(.vertical, 8)
        .background(palette.content)
        .overlay(alignment: .bottom) {
            Rectangle().fill(palette.border).frame(height: Metrics.hairline)
        }
    }
}

// MARK: - Chat screen

/// What an Archductor's chat store is bound to. The daemon is part of it: a
/// thread id alone says nothing about which daemon it belongs to, and another
/// daemon can reuse the same number.
private struct ArchductorChatIdentity: Equatable {
    let daemonID: String?
    let archductorID: Int64
    let threadID: Int64?
}

/// An Archductor's chat: the ordinary chat view with its name in the title,
/// the WATCHING strip above the transcript, and its actions in the menu.
struct ArchductorChatScreen: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let archductorID: Int64
    @State private var chatStore: ChatStore?
    /// The identity `chatStore` was built for.
    @State private var chatIdentity: ArchductorChatIdentity?
    @State private var action: ArchductorAction?
    @State private var providers: [AgentProvider] = []

    var body: some View {
        let store = model.archductors
        Group {
            if let store, let archductor = store.archductor(id: archductorID) {
                if let chatStore {
                    ChatView(store: chatStore, chrome: chrome(archductor, store: store))
                } else {
                    ProgressView()
                }
            } else if store?.hasLoaded == true {
                EmptyStateView(
                    title: "Archductor gone", systemImage: "person.badge.minus",
                    detail: "It was deleted, here or on another device.", fill: \.content)
            } else {
                ProgressView()
            }
        }
        .archductorActions($action, store: store, onDeleted: { dismiss() })
        .task(id: identity(store)) {
            let key = identity(store)
            // Coming back to the screen keeps the store it already has.
            if chatStore != nil, chatIdentity == key { return }
            // A new identity always rebuilds: the old store is bound to the
            // old daemon's session, and showing it while the new one loads
            // would send into a disconnected session.
            chatStore = nil
            chatIdentity = nil
            guard let session = model.session,
                  let archductor = store?.archductor(id: archductorID) else { return }
            let chat = ChatStore(session: session, workspace: archductor.workspace)
            await chat.refreshThreads()
            await chat.select(threadID: archductor.threadID)
            // Superseded while loading: the task for the newer identity builds its own.
            guard !Task.isCancelled else { return }
            chatStore = chat
            chatIdentity = key
        }
        .task {
            guard providers.isEmpty, let session = model.session else { return }
            providers = await AgentProviderCatalog.launchable(session: session)
        }
    }

    private func identity(_ store: ArchductorsStore?) -> ArchductorChatIdentity {
        ArchductorChatIdentity(
            daemonID: model.activeDaemon?.id,
            archductorID: archductorID,
            threadID: store?.archductor(id: archductorID)?.threadID)
    }

    private func chrome(_ archductor: Archductor, store: ArchductorsStore) -> ChatChrome {
        ChatChrome(
            title: archductor.name.isEmpty ? "Untitled Archductor" : archductor.name,
            subtitle: "Archductor · \(ArchductorAgents.label(archductor.provider, providers: providers))",
            header: AnyView(
                ArchductorWatchingStrip(
                    archductor: archductor, error: store.lastError,
                    onAdd: { action = .targets(archductor) })),
            menu: AnyView(ArchductorMenuItems(archductor: archductor, store: store, action: $action)))
    }
}

// MARK: - Create

/// "New Archductor": a name, the agent it runs on, optional standing
/// instructions sent as its first message, and what it watches.
struct NewArchductorSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    let store: ArchductorsStore
    let onCreated: (Archductor) -> Void

    @State private var name = ""
    @State private var provider = "claude"
    @State private var providers: [AgentProvider] = ArchductorAgents.fallback
    @State private var instructions = ""
    @State private var selection = ArchductorTargetSelection.empty
    @State private var working = false

    private var canCreate: Bool {
        !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !working
    }

    var body: some View {
        NavigationStack {
            ThemedForm {
                Section {
                    TextField("Release Captain", text: $name)
                        .accessibilityIdentifier("archductor-name")
                } header: {
                    Text("Name")
                }

                Section {
                    Picker("Agent", selection: $provider) {
                        ForEach(providers) { agent in
                            Text(agent.displayName).tag(agent.providerKey)
                        }
                    }
                }

                Section {
                    TextField(
                        "Keep the release lanes moving. Ping me only when something needs a decision.",
                        text: $instructions, axis: .vertical)
                        .lineLimit(3...8)
                        .accessibilityIdentifier("archductor-instructions")
                } header: {
                    Text("Standing instructions")
                } footer: {
                    Text("Optional. Sent as the first message. An Archductor runs outside every workspace and works through the archductor CLI and MCP.")
                }

                Section {
                    NavigationLink {
                        ArchductorTargetPicker(initial: selection, saveLabel: "Use these targets") { next in
                            selection = next
                            return true
                        }
                    } label: {
                        HStack {
                            Text("Watch")
                            Spacer()
                            Text(selection.summary)
                                .foregroundStyle(palette.textMuted)
                        }
                    }
                    .accessibilityIdentifier("archductor-choose-targets")
                    if !selection.isEmpty {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 6) {
                                ForEach(Array(selection.displayTargets.enumerated()), id: \.offset) { _, target in
                                    ArchductorTargetChip(target: target)
                                }
                            }
                        }
                    }
                } footer: {
                    Text("Optional. You can change what it watches at any time.")
                }

                if let error = store.lastError {
                    Section { Text(error).font(Typeface.secondary).foregroundStyle(palette.danger) }
                }
            }
            .navigationTitle("New Archductor")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") { Task { await create() } }
                        .disabled(!canCreate)
                        .accessibilityIdentifier("archductor-create")
                }
            }
            .task {
                store.clearError()
                guard let session = model.session else { return }
                let loaded = ArchductorAgents.choices(
                    from: await AgentProviderCatalog.launchable(session: session))
                providers = loaded
                // Keep a choice made while the list loaded; otherwise default.
                if !loaded.contains(where: { $0.providerKey == provider }) {
                    provider = ArchductorAgents.defaultChoice(in: loaded)
                }
            }
        }
    }

    private func create() async {
        working = true
        defer { working = false }
        guard let created = await store.create(
            name: name, provider: provider, targets: selection.specs, message: instructions)
        else { return }
        onCreated(created)
        dismiss()
    }
}
