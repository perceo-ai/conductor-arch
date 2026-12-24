import ArchcarKit
import SwiftUI

/// One of the desktop dock's two script tabs: Setup or Run.
///
/// A script that exists gets its one button: Run for setup, Run or Stop run
/// for the run script, whose output shows underneath. One that does not exist
/// shows the prompt that has an agent write it, and a button that adds it to
/// the chat.
struct ScriptPanel: View {
    @Environment(\.palette) private var palette
    let store: ScriptsStore
    let kind: WorkspaceScriptKind
    /// Whether the run script is live, as the workspace reports it.
    let running: Bool
    let chat: ChatStore?
    /// Called once the prompt is in the chat, so the chat can be shown.
    let asked: () -> Void

    private var heading: String { kind == .setup ? "Setup script" : "Run script" }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: ShellMetrics.gap) {
                Text(heading)
                    .font(Typeface.secondaryStrong)
                    .foregroundStyle(palette.textStrong)
                    .accessibilityAddTraits(.isHeader)
                if kind == .run, running { TintChip(text: "Running", kind: .positive) }
                Spacer(minLength: ShellMetrics.gap)
                button
            }
            .padding(.horizontal, Metrics.pageInset)
            .frame(height: ShellMetrics.paneBar)
            Rectangle().fill(palette.border).frame(height: ShellMetrics.border)
            ScrollView {
                VStack(alignment: .leading, spacing: ShellMetrics.gap) {
                    if let notice = store.notice { PanelNote(notice) }
                    content
                }
                .padding(Metrics.pageInset)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .background(palette.bg)
        .task { await store.load() }
        // The run script's output is only worth polling while it is live.
        .task(id: running) {
            guard kind == .run else { return }
            await store.refreshLog()
            while running, !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(1500))
                await store.refreshLog()
            }
        }
    }

    @ViewBuilder
    private var button: some View {
        if let busy = store.busy, busy.kind == kind {
            Button(busy.label) {}
                .buttonStyle(QuietButtonStyle())
                .disabled(true)
        } else if store.isConfigured(kind) == false {
            Button("Add prompt to chat") { Task { await addPrompt() } }
                .buttonStyle(QuietButtonStyle())
                .disabled(store.prompts[kind] == nil)
        } else if kind == .run, running {
            Button("Stop run") { Task { await store.stopRun() } }
                .buttonStyle(QuietButtonStyle())
        } else if store.isConfigured(kind) == true {
            Button("Run") {
                Task { kind == .setup ? await store.startSetup() : await store.startRun() }
            }
            .buttonStyle(AccentButtonStyle())
            .accessibilityLabel(kind == .setup ? "Run setup" : "Start run")
        }
    }

    @ViewBuilder
    private var content: some View {
        // Whether or not an earlier read worked: what is shown below may be
        // that earlier answer, and the person should know it is not current.
        if let error = store.readError(for: kind) {
            PanelNote(error)
            Button("Try again") { Task { await store.load() } }
                .buttonStyle(QuietButtonStyle())
        }
        if store.isConfigured(kind) == nil {
            if store.readError(for: kind) == nil { PanelNote("Loading…") }
        } else if store.isConfigured(kind) == false {
            // Scripts that exist but cannot run here say why, rather than
            // offering a Run the daemon would refuse.
            if kind == .run {
                ForEach(store.unavailableRunScripts, id: \.self) { PanelNote($0) }
            }
            PanelNote(
                kind == .setup
                    ? "No setup script yet. An agent can write one from this prompt:"
                    : "No run script output yet. An agent can write a run script from this prompt:")
            if let prompt = store.prompts[kind] {
                output(prompt)
            } else {
                PanelNote(store.promptErrors[kind] ?? "Loading…")
            }
        } else if kind == .run, !store.log.isEmpty {
            output(store.log)
        } else {
            PanelNote("Nothing to show yet")
        }
    }

    private func output(_ text: String) -> some View {
        Text(text)
            .font(Typeface.monoSmall)
            .foregroundStyle(palette.codeText)
            .textSelection(.enabled)
            .padding(ShellMetrics.gap)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                palette.codeSurface,
                in: RoundedRectangle(cornerRadius: Metrics.radiusMedium, style: .continuous))
    }

    private func addPrompt() async {
        guard let prompt = store.prompts[kind] else { return }
        guard let chat, chat.selectedThread != nil, chat.selectedThread?.sessionKind != .shell else {
            store.notice = "Open a chat to add this prompt to"
            return
        }
        if await chat.send(prompt) {
            store.notice = kind == .setup
                ? "Setup script prompt added to the chat" : "Run script prompt added to the chat"
            asked()
        }
    }
}
