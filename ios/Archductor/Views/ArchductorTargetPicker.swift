import ArchcarKit
import SwiftUI

/// What an Archductor should watch: every open workspace, grouped by
/// repository, with its open chats beneath it. The selection rules (a picked
/// workspace implies its chats; some chats picked is partial) live in
/// `ArchductorTargetSelection`. Shared by the targets sheet and the create
/// sheet, which pushes it.
struct ArchductorTargetPicker: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss

    let title: String
    let saveLabel: String
    /// Returns whether the picker should close.
    let onSave: (ArchductorTargetSelection) async -> Bool
    var error: String?

    @State private var selection: ArchductorTargetSelection
    @State private var query = ""
    @State private var saving = false

    init(
        initial: ArchductorTargetSelection, title: String = "Watch targets", saveLabel: String,
        error: String? = nil,
        onSave: @escaping (ArchductorTargetSelection) async -> Bool
    ) {
        _selection = State(initialValue: initial)
        self.title = title
        self.saveLabel = saveLabel
        self.error = error
        self.onSave = onSave
    }

    private var allGroups: [ArchductorPicker.Group] {
        model.workspaces?.archductorPickerGroups ?? []
    }

    var body: some View {
        let groups = ArchductorPicker.filter(allGroups, query: query)
        ScrollView {
            VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
                ForEach(groups) { group in
                    VStack(alignment: .leading, spacing: 8) {
                        SectionHeading(text: group.repository)
                        VStack(spacing: 0) {
                            ForEach(group.workspaces) { workspace in
                                workspaceRows(workspace)
                                if workspace.id != group.workspaces.last?.id { RowDivider() }
                            }
                        }
                        .rowGroup()
                    }
                }
            }
            .padding(.horizontal, Metrics.pageInset)
            .padding(.vertical, 8)
        }
        .archductorScreen()
        .overlay {
            if groups.isEmpty {
                EmptyStateView(
                    title: allGroups.isEmpty ? "Nothing to watch" : "No matches",
                    systemImage: allGroups.isEmpty ? "square.stack.3d.up.slash" : "magnifyingglass",
                    detail: allGroups.isEmpty
                        ? "Open a workspace first; an Archductor watches workspaces and their chats."
                        : "No repository, workspace or chat matches “\(query)”.")
            }
        }
        .searchable(
            text: $query, placement: .navigationBarDrawer(displayMode: .always),
            prompt: "Search workspaces and chats")
        .safeAreaInset(edge: .bottom) { footer }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
    }

    @ViewBuilder
    private func workspaceRows(_ workspace: ArchductorPicker.Workspace) -> some View {
        let box = selection.workspaceBox(workspace.name)
        Button {
            selection = selection.togglingWorkspace(workspace.name)
        } label: {
            HStack(spacing: 10) {
                CheckBox(state: box == .on ? .on : box == .part ? .part : .off)
                Image(systemName: "arrow.triangle.branch")
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textFaint)
                Text(workspace.name)
                    .font(Typeface.bodyStrong)
                    .foregroundStyle(palette.textStrong)
                Spacer(minLength: 6)
                Text(selection.workspaceHint(workspace.name, chatCount: workspace.chats.count))
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textFaint)
            }
            .lineLimit(1)
            .padding(.horizontal, Metrics.rowInset)
            .padding(.vertical, Metrics.rowPadding)
            .contentShape(Rectangle())
        }
        .buttonStyle(RowButtonStyle())
        .accessibilityLabel("Workspace \(workspace.name)")
        .accessibilityValue(box == .on ? "Watching all chats" : box == .part ? "Some chats" : "Not watched")

        ForEach(workspace.chats) { chat in
            let state = selection.chatBox(workspace: workspace.name, threadID: chat.threadID)
            RowDivider(leading: 44)
            Button {
                selection = selection.togglingChat(.init(
                    threadID: chat.threadID, workspace: workspace.name, title: chat.title))
            } label: {
                HStack(spacing: 10) {
                    CheckBox(state: state == .on ? .on : state == .implied ? .implied : .off)
                    Image(systemName: "bubble.left")
                        .font(Typeface.micro)
                        .foregroundStyle(palette.textFaint)
                    Text(chat.title)
                        .font(Typeface.body)
                        .foregroundStyle(state == .implied ? palette.textMuted : palette.text)
                    Spacer(minLength: 0)
                }
                .lineLimit(1)
                .padding(.leading, 30)
                .padding(.trailing, Metrics.rowInset)
                .padding(.leading, Metrics.rowInset)
                .padding(.vertical, 10)
                .contentShape(Rectangle())
            }
            .buttonStyle(RowButtonStyle())
            // Covered by its workspace: unpick the workspace to choose one by one.
            .disabled(state == .implied)
            .accessibilityLabel("Chat \(chat.title)")
            .accessibilityValue(state == .on ? "Watched" : state == .implied ? "Watched with its workspace" : "Not watched")
        }
    }

    private var footer: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let error {
                Text(error)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.danger)
            }
            HStack(spacing: 12) {
                Text(selection.summary)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                Spacer(minLength: 6)
                Button {
                    saving = true
                    Task {
                        let close = await onSave(selection)
                        saving = false
                        if close { dismiss() }
                    }
                } label: {
                    if saving { ProgressView().tint(palette.accentOn) } else { Text(saveLabel) }
                }
                .buttonStyle(AccentButtonStyle())
                .disabled(saving)
                .accessibilityIdentifier("archductor-targets-save")
            }
        }
        .padding(.horizontal, Metrics.pageInset)
        .padding(.vertical, 12)
        .background(palette.bg.ignoresSafeArea(edges: .bottom))
        .overlay(alignment: .top) {
            Rectangle().fill(palette.border).frame(height: Metrics.hairline)
        }
    }
}

/// The picker's checkbox: on, partial, implied (checked but dimmed, because
/// its workspace covers it), or off.
struct CheckBox: View {
    @Environment(\.palette) private var palette
    enum Mark { case on, part, implied, off }
    let state: Mark

    var body: some View {
        Group {
            switch state {
            case .on: Image(systemName: "checkmark.square.fill").foregroundStyle(palette.accent)
            case .part: Image(systemName: "minus.square.fill").foregroundStyle(palette.accent)
            case .implied: Image(systemName: "checkmark.square.fill").foregroundStyle(palette.accent.opacity(0.4))
            case .off: Image(systemName: "square").foregroundStyle(palette.textFaint)
            }
        }
        .font(.system(size: 17))
        .accessibilityHidden(true)
    }
}

/// "What should <name> watch?" — the picker in its own sheet.
struct ArchductorTargetsSheet: View {
    @Environment(\.dismiss) private var dismiss
    let archductor: Archductor
    let store: ArchductorsStore

    var body: some View {
        NavigationStack {
            ArchductorTargetPicker(
                initial: ArchductorTargetSelection(targets: archductor.targets),
                title: "What should \(archductor.name) watch?",
                saveLabel: "Save targets",
                error: store.lastError
            ) { selection in
                await store.setTargets(archductor.id, selection.specs)
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
        .onAppear { store.clearError() }
    }
}
