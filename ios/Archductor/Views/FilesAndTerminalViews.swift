import ArchcarKit
import SwiftUI

/// The workspace tree, one level at a time.
struct FilesPanel: View {
    @Environment(\.palette) private var palette
    let store: FilesStore
    let scroll: ScrollMemory
    var prefix: String = ""

    private var entries: (directories: [String], files: [String]) {
        store.entries(under: prefix)
    }

    var body: some View {
        ScrollView {
            let entries = entries
            LazyVStack(spacing: 0) {
                ForEach(entries.directories, id: \.self) { directory in
                    NavigationLink(value: PanelRoute.directory(prefix: joined(directory))) {
                        entryRow(directory, systemImage: "folder", isDirectory: true)
                    }
                    .buttonStyle(RowButtonStyle())
                    if !entries.files.isEmpty || directory != entries.directories.last {
                        RowDivider(leading: Self.textInset)
                    }
                }
                ForEach(entries.files, id: \.self) { file in
                    NavigationLink(value: PanelRoute.file(path: joined(file))) {
                        entryRow(file, systemImage: "doc.text", isDirectory: false)
                    }
                    .buttonStyle(RowButtonStyle())
                    if file != entries.files.last { RowDivider(leading: Self.textInset) }
                }
            }
            .rowGroup()
            .padding(.horizontal, Metrics.pageInset)
            .padding(.vertical, 10)
            .keepsScroll("files-\(prefix)", in: scroll)
        }
        .archductorScreen()
        .refreshable { await store.refresh() }
        .overlay {
            if !store.isLoaded, store.lastError == nil {
                PatientSpinner()
            } else if entries.directories.isEmpty && entries.files.isEmpty {
                EmptyStateView(
                    title: store.isLoaded ? "No files" : "Could not list the files", systemImage: "folder",
                    detail: store.isLoaded
                        ? "This directory is empty." : store.lastError ?? "The daemon did not answer.")
            }
        }
        .task {
            await store.prime()
            // Once per visit to the panel, not at every level of the tree.
            if prefix.isEmpty || !store.isLoaded { await store.refresh() }
        }
    }

    private static let iconWidth: CGFloat = 20
    private static let iconSpacing: CGFloat = 10
    private static let textInset = Metrics.rowInset + iconWidth + iconSpacing

    private func entryRow(_ name: String, systemImage: String, isDirectory: Bool) -> some View {
        HStack(spacing: Self.iconSpacing) {
            Glyph(systemImage)
                .foregroundStyle(isDirectory ? palette.textMuted : palette.textQuiet)
                .frame(width: Self.iconWidth)
            Text(name)
                .font(Typeface.mono)
                .foregroundStyle(isDirectory ? palette.textStrong : palette.text)
                .lineLimit(1)
                .truncationMode(.middle)
            Spacer(minLength: 6)
            if isDirectory {
                Image(systemName: "chevron.right")
                    .font(Typeface.micro.weight(.semibold))
                    .foregroundStyle(palette.textQuiet)
            }
        }
        .padding(.horizontal, Metrics.rowInset)
        .padding(.vertical, Metrics.rowPadding)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    private func joined(_ component: String) -> String {
        prefix.isEmpty ? component : "\(prefix)/\(component)"
    }
}

/// Reading, and editing, one file.
struct FileEditorView: View {
    @Environment(\.palette) private var palette
    let store: FilesStore
    let pane: WorkspacePaneState
    let path: String

    @State private var failed = false
    @State private var saving = false
    @State private var saveError: String?

    /// An edit not saved yet, which outlives this screen.
    private var edit: String? { pane.edit(of: path) }

    private var text: Binding<String> {
        Binding(
            get: { edit ?? store.content(of: path) ?? "" },
            set: { pane.setEdit($0 == store.content(of: path) ? nil : $0, of: path) })
    }

    var body: some View {
        Group {
            if edit == nil, store.content(of: path) == nil {
                if failed {
                    EmptyStateView(
                        title: "Could not open the file", systemImage: "doc",
                        detail: store.lastError ?? "The daemon did not answer.", fill: \.codeSurface)
                } else {
                    PatientSpinner()
                }
            } else {
                TextEditor(text: text)
                    .font(Typeface.code)
                    .foregroundStyle(palette.codeText)
                    .scrollContentBackground(.hidden)
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    .accessibilityIdentifier("file-editor")
                    .keepsScroll("file-\(path)", in: pane.scroll)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(palette.codeSurface)
        .tint(palette.accent)
        .navigationTitle(path.split(separator: "/").last.map(String.init) ?? path)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                Button("Save") {
                    guard let saved = edit else { return }
                    saving = true
                    Task {
                        if await store.write(path, content: saved) {
                            // Unless more was typed meanwhile.
                            if edit == saved { pane.setEdit(nil, of: path) }
                        } else {
                            saveError = store.lastError ?? "The daemon rejected the write."
                        }
                        saving = false
                    }
                }
                // Saving an unchanged file would still rewrite it on disk and
                // show up as a change in the review panel.
                .disabled(edit == nil || saving)
            }
            ToolbarItemGroup(placement: .keyboard) {
                Spacer()
                Button("Done") {
                    Keyboard.dismiss()
                }
            }
        }
        .alert("Could not save", isPresented: Binding(
            get: { saveError != nil }, set: { if !$0 { saveError = nil } })) {
            Button("OK", role: .cancel) { saveError = nil }
        } message: {
            Text(saveError ?? "")
        }
        .task {
            failed = await store.read(path) == nil && !Task.isCancelled
        }
    }
}

/// A shell in the workspace.
///
/// The daemon renders the VT100 screen to text, so this shows that text and
/// sends keystrokes back — enough to read output and run the occasional
/// command, which is what a phone is for.
struct TerminalPanel: View {
    @Environment(\.palette) private var palette
    @Environment(\.settling) private var settling
    let store: TerminalStore
    @Bindable var pane: WorkspacePaneState

    private var lines: [String] {
        let screen = store.displayScreen
        return screen.isEmpty
            ? ["starting a shell…"]
            : screen.components(separatedBy: "\n")
    }

    var body: some View {
        VStack(spacing: 0) {
            if store.isStale, !settling {
                StaleBanner(isDisconnected: store.isDisconnected, cause: store.lastError)
                    .padding(.horizontal, 8)
                    .padding(.top, 6)
            }
            // Explicit scroll-to-bottom rather than a scroll anchor: with the
            // keyboard up, an anchored two-axis ScrollView keeps its full
            // height and parks the output underneath the keyboard.
            ScrollViewReader { proxy in
                CodeScroll(
                    columns: CodeColumns.widest(in: lines),
                    characterWidth: Typeface.characterWidth(Theme.TypeScale.codeSmall)
                ) { width in
                    ForEach(Array(lines.enumerated()), id: \.offset) { index, line in
                        Text(line.isEmpty ? " " : line)
                            .font(Typeface.monoSmall)
                            .foregroundStyle(palette.codeText)
                            .textSelection(.enabled)
                            .padding(.horizontal, CodeScroll<EmptyView>.inset)
                            .frame(width: width, alignment: .leading)
                            .id(index)
                    }
                }
                .background(palette.codeSurface)
                .onChange(of: store.screen) { _, _ in
                    guard !lines.isEmpty else { return }
                    // bottomLeading, not bottom: anchoring on the centre drags
                    // the horizontal offset along with it and cuts off the left
                    // of every line.
                    proxy.scrollTo(lines.count - 1, anchor: .bottomLeading)
                }
            }

            Rectangle().fill(palette.border).frame(height: Metrics.hairline)

            HStack(spacing: 8) {
                // No control key on a phone keyboard, and stopping a runaway
                // command is the main reason to open a terminal from one.
                Button("^C") { Task { await store.sendControl("C") } }
                    .buttonStyle(QuietButtonStyle())
                    .accessibilityIdentifier("terminal-ctrl-c")

                TextField("Command", text: $pane.commandDraft)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .font(Typeface.mono)
                    .foregroundStyle(palette.text)
                    .padding(.horizontal, 9)
                    .padding(.vertical, 7)
                    .panel(fill: \.raised, radius: Metrics.radiusMedium)
                    .accessibilityIdentifier("terminal-input")
                    .onSubmit(run)

                Button("Run", action: run)
                    .buttonStyle(AccentButtonStyle())
                    // The side panel has a tab of the same name.
                    .accessibilityIdentifier("terminal-run")
                    .disabled(pane.commandDraft.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            .padding(.horizontal, Metrics.pageInset)
            .padding(.vertical, 8)
            .background(palette.bg)
        }
        .background(palette.bg)
        .task {
            await store.start()
            await store.refreshScreen()
        }
        .task { await store.observe() }
    }

    private func run() {
        let text = pane.commandDraft
        pane.commandDraft = ""
        Task { await store.send(text) }
    }
}
