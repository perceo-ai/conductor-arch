import ArchcarKit
import SwiftUI

/// Changed files, with a scope picker matching the desktop's.
struct ChangesPanel: View {
    @Environment(\.palette) private var palette
    @Environment(\.settling) private var settling
    let store: ReviewStore
    let scroll: ScrollMemory
    @State private var committing = false

    var body: some View {
        VStack(spacing: 0) {
            SegmentedControl(
                options: [(WorkspaceChangeScope.all, "All"), (.uncommitted, "Uncommitted")],
                selection: store.scope,
                select: { scope in Task { await store.setScope(scope) } })
                .padding(.horizontal, Metrics.pageInset)
                .padding(.vertical, 10)
                .background(palette.bg)

            ScrollView {
                VStack(spacing: 14) {
                    if store.changesStale, !settling { StaleBanner(isDisconnected: store.isDisconnected, cause: store.changesError) }
                    if !store.files.isEmpty {
                        LazyVStack(spacing: 0) {
                            ForEach(store.files) { file in
                                NavigationLink(value: PanelRoute.diff(path: file.path)) {
                                    ChangedFileRow(file: file)
                                }
                                .buttonStyle(RowButtonStyle())
                                if file.id != store.files.last?.id {
                                    RowDivider(leading: ChangedFileRow.textInset)
                                }
                            }
                        }
                        .rowGroup()
                        .rowsMove(store.files.map(\.id))
                        Button("Commit these changes") { committing = true }
                            .buttonStyle(AccentButtonStyle(fillsWidth: true))
                    }
                }
                .padding(.horizontal, Metrics.pageInset)
                .padding(.bottom, 14)
                .keepsScroll("changes-\(store.scope)", in: scroll)
            }
            .archductorScreen()
            .refreshable { await store.refreshChanges() }
            .overlay {
                if !store.files.isEmpty {
                    // The banner says it could not be refreshed; the list as
                    // last read is still worth more than an error page.
                    EmptyView()
                } else if let failure = store.changesError {
                    // Never claim a clean tree on a failed fetch — that is a
                    // statement about someone's work, and it would be wrong.
                    EmptyStateView(
                        title: "Could not list changes",
                        systemImage: "exclamationmark.triangle",
                        detail: failure,
                        action: (label: "Try again", run: {
                            Task { await store.refreshChanges() }
                        }))
                } else if !store.changesLoaded {
                    PatientSpinner()
                } else {
                    EmptyStateView(
                        title: "No changes", systemImage: "checkmark.circle",
                        detail: store.scope == .uncommitted
                            ? "Nothing is uncommitted in this worktree."
                            : "This branch matches its base.")
                }
            }
        }
        .background(palette.bg)
        .sheet(isPresented: $committing) { CommitSheet(store: store) }
    }
}

struct ChangedFileRow: View {
    @Environment(\.palette) private var palette
    let file: DiffFileSummary

    private static let badgeWidth: CGFloat = 20
    private static let badgeSpacing: CGFloat = 10
    static let textInset = Metrics.rowInset + badgeWidth + badgeSpacing

    var body: some View {
        HStack(spacing: Self.badgeSpacing) {
            Text(file.stateLabel)
                .font(Typeface.monoSmall.weight(.semibold))
                .frame(width: Self.badgeWidth)
                .foregroundStyle(file.untracked ? palette.diffAdd : palette.warning)
            VStack(alignment: .leading, spacing: 2) {
                Text(file.fileName)
                    .font(Typeface.body)
                    .foregroundStyle(palette.textStrong)
                    .lineLimit(1)
                if !file.directory.isEmpty {
                    Text(file.directory)
                        .font(Typeface.monoSmall)
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(1)
                        .truncationMode(.head)
                }
            }
            Spacer(minLength: 6)
            if let additions = file.additions, let deletions = file.deletions {
                HStack(spacing: 5) {
                    Text("+\(additions)").foregroundStyle(palette.diffAdd)
                    Text("−\(deletions)").foregroundStyle(palette.diffDelete)
                }
                .font(Typeface.monoSmall)
            }
        }
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

/// A unified diff, coloured. Monospaced and horizontally scrollable, because
/// wrapping code on a phone makes it unreadable.
struct DiffView: View {
    @Environment(\.palette) private var palette
    let store: ReviewStore
    let path: String
    let scroll: ScrollMemory
    @State private var failed = false

    var body: some View {
        Group {
            if let diff = store.diff(of: path), !diff.lines.isEmpty {
                CodeScroll(
                    columns: diff.columns, characterWidth: Typeface.characterWidth(Theme.TypeScale.code)
                ) { width in
                    ForEach(diff.lines) { line in
                        Text(line.text.isEmpty ? " " : line.text)
                            .font(Typeface.code)
                            .foregroundStyle(colour(for: line.kind))
                            .padding(.horizontal, CodeScroll<EmptyView>.inset)
                            .padding(.vertical, 1)
                            .frame(width: width, alignment: .leading)
                            .background(background(for: line.kind))
                    }
                    if diff.truncated {
                        Text("… diff truncated at \(DiffParser.lineLimit) lines")
                            .font(Typeface.micro)
                            .foregroundStyle(palette.textMuted)
                            .padding(CodeScroll<EmptyView>.inset)
                    }
                }
                .keepsScroll("diff-\(store.scope)-\(path)", in: scroll)
                .background(palette.codeSurface)
            } else if store.diff(of: path) != nil || failed {
                EmptyStateView(
                    title: failed ? "Could not read the diff" : "No diff", systemImage: "doc",
                    detail: failed
                        ? store.lastError ?? "The daemon did not answer." : "Nothing to show for this file.")
            } else {
                PatientSpinner()
            }
        }
        .background(palette.bg)
        .navigationTitle(path.split(separator: "/").last.map(String.init) ?? path)
        .navigationBarTitleDisplayMode(.inline)
        .task {
            // Not when leaving before it arrived, which cancels the read.
            failed = await !store.loadDiff(of: path) && !Task.isCancelled
        }
    }

    private func colour(for kind: DiffLine.Kind) -> Color {
        switch kind {
        case .addition: palette.diffAdd
        case .deletion: palette.diffDelete
        case .hunkHeader: palette.textMuted
        case .fileHeader: palette.textMuted
        case .context: palette.codeText
        }
    }

    private func background(for kind: DiffLine.Kind) -> Color {
        switch kind {
        case .addition: palette.diffAddBackground
        case .deletion: palette.diffDeleteBackground
        default: .clear
        }
    }
}

/// Checks, CI runs, and the pull request.
struct ChecksPanel: View {
    @Environment(\.palette) private var palette
    @Environment(\.settling) private var settling
    let store: ReviewStore
    let scroll: ScrollMemory
    @State private var creatingPR = false

    var body: some View {
        ThemedList {
            if store.checksStale, !settling {
                Section { StaleBanner(isDisconnected: store.isDisconnected, cause: store.checksError) }
            }
            if let checks = store.checks {
                Section("Workspace") {
                    LabeledContent("Changed files", value: "\(checks.changedFiles)")
                    if let status = checks.checkStatus {
                        LabeledContent("Checks") {
                            Text(status)
                                .foregroundStyle(status == "passed" ? palette.diffAdd : palette.warning)
                        }
                    }
                    if let ahead = checks.branchAhead {
                        LabeledContent("Ahead", value: "\(ahead)")
                    }
                    if let behind = checks.branchBehind, behind > 0 {
                        LabeledContent("Behind", value: "\(behind)")
                    }
                    LabeledContent("Open todos", value: "\(checks.openTodos)")
                }
            }

            Section("CI") {
                if let runs = store.runs {
                    if let unavailable = runs.unavailable {
                        // The reason is always on the daemon's machine — no gh,
                        // no auth, no remote — so show it rather than an empty list.
                        Label(unavailable.trimmingCharacters(in: .whitespacesAndNewlines), systemImage: "exclamationmark.triangle")
                            .font(Typeface.secondary)
                            .foregroundStyle(palette.textMuted)
                    } else if runs.runs.isEmpty {
                        Text("No runs for this branch").font(Typeface.secondary).foregroundStyle(palette.textMuted)
                    } else {
                        ForEach(runs.runs) { run in
                            WorkflowRunRow(run: run)
                        }
                    }
                } else {
                    ProgressView()
                }
            }

            Section("Pull request") {
                if let number = store.checks?.pullRequestNumber {
                    LabeledContent("Number", value: "#\(number)")
                    Button {
                        Task { await store.mergePullRequest(method: "squash") }
                    } label: {
                        Label("Squash and merge", systemImage: "arrow.triangle.merge")
                    }
                    .disabled(store.isBusy)
                } else {
                    Button {
                        creatingPR = true
                    } label: {
                        Label("Create pull request", systemImage: "arrow.triangle.pull")
                    }
                    .disabled(store.isBusy)
                }
                Button {
                    Task { await store.push() }
                } label: {
                    Label("Push branch", systemImage: "arrow.up.circle")
                }
                .disabled(store.isBusy)
            }

            if let output = store.actionOutput {
                Section("Last action") {
                    Text(output).font(Typeface.monoSmall).textSelection(.enabled)
                }
            }
            if let error = store.lastError {
                Section { Text(error).font(Typeface.secondary).foregroundStyle(palette.danger) }
            }
        }
        .archductorScreen()
        .keepsScroll("checks", in: scroll)
        .tint(palette.accent)
        .refreshable { await store.refreshChecks() }
        .sheet(isPresented: $creatingPR) { CreatePullRequestSheet(store: store) }
    }
}

struct WorkflowRunRow: View {
    @Environment(\.palette) private var palette
    let run: WorkflowRun

    var body: some View {
        HStack(spacing: 8) {
            Glyph(icon)
                .foregroundStyle(tint)
            VStack(alignment: .leading, spacing: 2) {
                Text(run.name)
                    .font(Typeface.body)
                    .foregroundStyle(palette.textStrong)
                    .lineLimit(1)
                Text(run.isRunning ? run.status : run.conclusion)
                    .font(Typeface.micro)
                    .foregroundStyle(palette.textMuted)
            }
            Spacer()
            Link(destination: URL(string: run.url) ?? URL(string: "https://github.com")!) {
                Image(systemName: "arrow.up.forward.square")
            }
        }
    }

    private var icon: String {
        if run.isRunning { return "clock" }
        return run.isFailure ? "xmark.circle.fill" : "checkmark.circle.fill"
    }

    private var tint: Color {
        if run.isRunning { return palette.textMuted }
        return run.isFailure ? palette.diffDelete : palette.diffAdd
    }
}

struct TodosPanel: View {
    @Environment(\.palette) private var palette
    @Environment(\.settling) private var settling
    let store: ReviewStore
    @Bindable var pane: WorkspacePaneState

    var body: some View {
        ThemedList {
            if store.todosStale, !settling { StaleBanner(isDisconnected: store.isDisconnected, cause: store.todosError) }
            ForEach(store.todos) { todo in
                HStack(alignment: .top, spacing: 8) {
                    Image(systemName: todo.isOpen ? "circle" : "checkmark.circle.fill")
                        .foregroundStyle(todo.isOpen ? palette.textMuted : palette.diffAdd)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(todo.text)
                            .font(Typeface.body)
                            .foregroundStyle(palette.text)
                        Text(todo.source)
                            .font(Typeface.micro)
                            .foregroundStyle(palette.textMuted)
                    }
                }
            }
            Section {
                HStack {
                    TextField("Add a todo", text: $pane.todoDraft)
                    Button("Add") {
                        let text = pane.todoDraft
                        pane.todoDraft = ""
                        Task { await store.addTodo(text) }
                    }
                    .disabled(pane.todoDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .archductorScreen()
        .rowsMove(store.todos.map(\.id))
        .keepsScroll("todos", in: pane.scroll)
        .tint(palette.accent)
        .refreshable { await store.refreshTodos() }
        .overlay {
            if store.todosLoaded, store.todos.isEmpty {
                // Clear: the "Add a todo" field is behind it.
                EmptyStateView(
                    title: "No todos", systemImage: "checklist",
                    detail: "Nothing is tracked against this workspace yet.", fill: \.clear)
                    .allowsHitTesting(false)
            }
        }
    }
}

struct CommitSheet: View {
    let store: ReviewStore
    @Environment(\.dismiss) private var dismiss
    @State private var message = ""
    @State private var working = false

    var body: some View {
        NavigationStack {
            ThemedForm {
                Section {
                    TextField("Message", text: $message, axis: .vertical).lineLimit(2...6)
                } footer: {
                    Text("Stages everything in the worktree, the same as the desktop's commit.")
                }
            }
            .navigationTitle("Commit")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Commit") {
                        working = true
                        Task {
                            await store.commit(message: message)
                            working = false
                            dismiss()
                        }
                    }
                    .disabled(working || message.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }
}

struct CreatePullRequestSheet: View {
    let store: ReviewStore
    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var body_ = ""
    @State private var draft = false
    @State private var loading = true
    @State private var working = false

    var body: some View {
        NavigationStack {
            ThemedForm {
                if loading {
                    HStack { ProgressView(); Text("Drafting from the workspace…") }
                } else {
                    Section("Title") { TextField("Title", text: $title) }
                    Section("Body") {
                        TextField("Body", text: $body_, axis: .vertical).lineLimit(4...12)
                    }
                    Toggle("Draft pull request", isOn: $draft)
                }
            }
            .navigationTitle("New pull request")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        working = true
                        Task {
                            await store.createPullRequest(
                                title: title.isEmpty ? nil : title,
                                body: body_.isEmpty ? nil : body_,
                                draft: draft)
                            working = false
                            dismiss()
                        }
                    }
                    .disabled(working || loading)
                }
            }
            // The daemon drafts title and body from the workspace's summary,
            // tasks, and agent contributions. Typing that on a phone is the
            // thing nobody would do.
            .task {
                if let draftContent = await store.pullRequestDraft() {
                    title = draftContent.title
                    body_ = draftContent.body
                }
                loading = false
            }
        }
    }
}
