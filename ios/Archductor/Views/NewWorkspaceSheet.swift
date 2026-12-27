import ArchcarKit
import SwiftUI

/// Creating a workspace: the desktop's dialog. Four cards for what it starts
/// from, that source's fields, and a summary of what will be made.
struct NewWorkspaceSheet: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @Environment(\.verticalSizeClass) private var verticalSize
    let repository: RepositorySummary

    @State private var form = NewWorkspaceForm()
    @State private var agents = AgentPick()
    @State private var branches: [String] = []
    @State private var working = false
    @State private var error: String?
    /// The workspace that was made without its first message reaching an agent.
    @State private var unsent: WorkspacesStore.StartedWorkspace?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Metrics.rowInset) {
                    Text("A new workspace in \(repository.name).")
                        .font(Typeface.body)
                        .foregroundStyle(palette.textMuted)
                    sources
                    fields
                    summary
                    if let error {
                        Text(error)
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.danger)
                            .accessibilityIdentifier("new-workspace-failure")
                    }
                }
                .frame(maxWidth: 640, alignment: .leading)
                .frame(maxWidth: .infinity)
                .padding(Metrics.pageInset)
            }
            .scrollDismissesKeyboard(.interactively)
            .background(palette.bg.ignoresSafeArea())
            .disabled(working)
            .navigationTitle("New workspace")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.disabled(working)
                }
                // In the bar rather than under the form: on its side a phone
                // has no height left for a footer above the keyboard.
                ToolbarItem(placement: .confirmationAction) {
                    if working {
                        ProgressView().accessibilityLabel("Creating…")
                    } else {
                        Button(form.source.submitLabel) { Task { await create() } }
                            .disabled(form.request == nil || agents.loading(for: form.source))
                            .accessibilityIdentifier("workspace-create")
                    }
                }
                ToolbarItemGroup(placement: .keyboard) {
                    Spacer()
                    Button("Done") { hideKeyboard() }
                        .accessibilityIdentifier("dismiss-keyboard")
                }
            }
        }
        .tint(palette.accent)
        .interactiveDismissDisabled(working)
        .task { await agents.load(from: model.session) }
        .task { branches = await model.workspaces?.branches(of: repository.name) ?? [] }
        .onChange(of: form.source) { error = nil }
        .alert(
            "First message not sent",
            isPresented: Binding(get: { unsent != nil }, set: { if !$0 { unsent = nil } }),
            presenting: unsent
        ) { started in
            Button("Open workspace") { open(started) }
        } message: { _ in
            Text("The workspace was created, but the first message was not sent. Send it from the chat.")
        }
    }

    // MARK: Parts

    private var sources: some View {
        // Two by two, as on the desktop. A phone on its side has the width
        // for all four in a row and not the height for two rows.
        let columns = Array(
            repeating: GridItem(.flexible(), spacing: ShellMetrics.gap, alignment: .top),
            count: verticalSize == .compact ? 4 : 2)
        return VStack(alignment: .leading, spacing: ShellMetrics.gap) {
            Text("Start from").font(Typeface.secondaryStrong).foregroundStyle(palette.textMuted)
            LazyVGrid(columns: columns, spacing: ShellMetrics.gap) {
                ForEach(NewWorkspaceForm.Source.allCases) { source in
                    SourceCard(source: source, chosen: form.source == source) { form.source = source }
                }
            }
        }
    }

    @ViewBuilder
    private var fields: some View {
        switch form.source {
        case .prompt:
            LabeledField(
                label: "Task",
                help: "Optional. Sent to the agent as the first message. The workspace and branch are named for you."
            ) {
                TextField("Describe the task…", text: $form.task, axis: .vertical)
                    .lineLimit(3...8)
                    .accessibilityIdentifier("workspace-prompt")
            }
            AgentModelField(agents: agents)
        case .branch:
            LabeledField(label: "Workspace name") {
                TextField("auth-refactor", text: $form.name)
                    .identifierInput()
                    .accessibilityIdentifier("workspace-name")
            }
            LabeledField(label: "Branch name") {
                TextField("you/auth-refactor", text: $form.branch)
                    .identifierInput()
                    .accessibilityIdentifier("workspace-branch")
            }
            LabeledField(
                label: "Base branch",
                help: "Leave any of these blank and Archductor chooses. The base is fetched from the remote first."
            ) {
                HStack(spacing: ShellMetrics.gap) {
                    TextField("The repository's default branch", text: $form.base)
                        .identifierInput()
                        .accessibilityIdentifier("workspace-base")
                    if !branches.isEmpty {
                        Menu {
                            ForEach(branches, id: \.self) { branch in
                                Button(branch) { form.base = branch }
                            }
                        } label: {
                            AppIcon.expanded.image.foregroundStyle(palette.textMuted)
                        }
                        .accessibilityLabel("Choose a branch")
                    }
                }
            }
        case .github:
            SegmentedControl(
                options: NewWorkspaceForm.Work.allCases.map { (value: $0, label: $0.rawValue) },
                selection: form.work
            ) { form.work = $0 }
            LabeledField(
                label: "\(form.work.rawValue) number",
                help: "Needs GitHub's gh tool signed in on the machine Archductor runs on."
            ) {
                TextField("123", text: $form.number)
                    .keyboardType(.numberPad)
                    .accessibilityIdentifier("workspace-number")
            }
        case .linear:
            LabeledField(
                label: "Linear issue", help: "Needs a Linear key where Archductor's background service runs."
            ) {
                TextField("ENG-123", text: $form.issue)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("workspace-linear")
            }
        }
    }

    private var summary: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.tight) {
            Text("What will be created").font(Typeface.micro).foregroundStyle(palette.textQuiet)
            ForEach(form.summary(agent: agents.label), id: \.label) { row in
                HStack(alignment: .firstTextBaseline, spacing: Metrics.rowInset) {
                    Text(row.label)
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.textMuted)
                        .frame(minWidth: 96, alignment: .leading)
                    Text(row.value).font(Typeface.secondaryStrong).foregroundStyle(palette.text)
                }
                .accessibilityElement(children: .combine)
            }
        }
        .padding(Metrics.rowInset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .panel(fill: \.clear, radius: Metrics.radiusMedium)
    }

    // MARK: Creating

    private func hideKeyboard() {
        UIApplication.shared.sendAction(
            #selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    private func create() async {
        guard !working, let store = model.workspaces, let request = form.request else { return }
        hideKeyboard()
        working = true
        defer { working = false }
        error = nil
        let message = form.firstMessage(to: agents.choice)
        guard let started = await store.startWorkspace(
            in: repository.name, request, firstMessage: message)
        else {
            error = store.lastError ?? "The daemon could not create that workspace."
            return
        }
        if let message { agents.remember(message.agent) }
        if started.firstMessageLost {
            // Kept as the chat's draft, so it does not have to be typed again.
            if let message, let id = started.workspace?.id {
                model.paneStates.state(daemon: model.activeDaemon?.id ?? "", workspace: id)
                    .drafts.set(message.text, for: started.threadID)
            }
            unsent = started
        } else {
            open(started)
        }
    }

    private func open(_ started: WorkspacesStore.StartedWorkspace) {
        if let workspace = started.workspace {
            shell.open(workspace: workspace, threadID: started.threadID)
        }
        dismiss()
    }
}

/// One of the four sources: its name, whether it is known to work, and what
/// it does.
private struct SourceCard: View {
    @Environment(\.palette) private var palette
    let source: NewWorkspaceForm.Source
    let chosen: Bool
    let choose: () -> Void

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous)
        Button(action: choose) {
            VStack(alignment: .leading, spacing: ShellMetrics.tight) {
                HStack(spacing: ShellMetrics.gap) {
                    Text(source.name).font(Typeface.bodyStrong).foregroundStyle(palette.textStrong)
                    Spacer(minLength: 0)
                    pill
                }
                .lineLimit(1)
                Text(source.detail)
                    .font(Typeface.secondary)
                    .foregroundStyle(palette.textMuted)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
                Spacer(minLength: 0)
            }
            .padding(Metrics.rowInset)
            .frame(maxWidth: .infinity, minHeight: 76, maxHeight: .infinity, alignment: .topLeading)
            .background(chosen ? palette.accent.opacity(0.12) : palette.raised, in: shape)
            .overlay(shape.strokeBorder(chosen ? palette.accent : palette.border, lineWidth: Metrics.hairline))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(source.name)
        .accessibilityValue("\(readiness). \(source.detail)")
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
        .accessibilityIdentifier("workspace-source-\(source.rawValue)")
    }

    private var readiness: String { source.isReady ? "Ready" : "Not checked" }

    @ViewBuilder
    private var pill: some View {
        if source.isReady {
            TintChip(text: readiness, kind: .positive)
        } else {
            Text(readiness)
                .font(Typeface.micro.weight(.medium))
                .foregroundStyle(palette.textMuted)
                .padding(.horizontal, 7)
                .padding(.vertical, 2)
                .background(palette.selected, in: Capsule())
        }
    }
}

private extension View {
    /// For names a machine reads: no capitals, no corrections.
    func identifierInput() -> some View {
        textInputAutocapitalization(.never).autocorrectionDisabled()
    }
}

struct AddRepositorySheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss

    @State private var mode: Mode = .existing
    @State private var path = ""
    @State private var url = ""
    @State private var dest = ""
    @State private var name = ""
    @State private var working = false
    @State private var error: String?

    enum Mode: String, CaseIterable, Identifiable {
        case existing = "On disk"
        case clone = "Clone"
        var id: String { rawValue }
    }

    var body: some View {
        NavigationStack {
            ThemedForm {
                Picker("Source", selection: $mode) {
                    ForEach(Mode.allCases) { Text($0.rawValue).tag($0) }
                }
                .pickerStyle(.segmented)

                switch mode {
                case .existing:
                    Section {
                        TextField("Path on the daemon's machine", text: $path)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        TextField("Name (optional)", text: $name)
                    } footer: {
                        // The path is resolved by the daemon, not the phone —
                        // easy to misread when you are typing it remotely.
                        Text("Paths are on the machine running the daemon, not on this phone.")
                    }
                case .clone:
                    Section {
                        TextField("Git URL", text: $url)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        TextField("Destination directory", text: $dest)
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                        TextField("Name (optional)", text: $name)
                    }
                }

                if let error {
                    Section { Text(error).font(Typeface.secondary).foregroundStyle(palette.danger) }
                }
            }
            .navigationTitle("Add repository")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add") { Task { await add() } }.disabled(working || !canAdd)
                }
            }
        }
    }

    private var canAdd: Bool {
        switch mode {
        case .existing: !path.trimmingCharacters(in: .whitespaces).isEmpty
        case .clone:
            !url.trimmingCharacters(in: .whitespaces).isEmpty
                && !dest.trimmingCharacters(in: .whitespaces).isEmpty
        }
    }

    private func add() async {
        guard let store = model.workspaces else { return }
        working = true
        defer { working = false }
        let label = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let ok: Bool
        switch mode {
        case .existing:
            ok = await store.addRepository(
                path: path.trimmingCharacters(in: .whitespaces), name: label.isEmpty ? nil : label)
        case .clone:
            ok = await store.cloneRepository(
                url: url.trimmingCharacters(in: .whitespaces),
                dest: dest.trimmingCharacters(in: .whitespaces),
                name: label.isEmpty ? nil : label)
        }
        if ok { dismiss() } else { error = store.lastError ?? "The daemon rejected that repository." }
    }
}
