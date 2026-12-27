import ArchcarKit
import SwiftUI

/// A new chat in a workspace: which agent and model, and a title if wanted.
/// Its agent is started with it.
struct NewChatSheet: View {
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @Environment(AppModel.self) private var model
    let store: ChatStore

    @State private var agents = AgentPick()
    @State private var title = ""
    @State private var working = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: Metrics.rowInset) {
                    AgentModelField(agents: agents)
                    LabeledField(label: "Title", help: "Optional. The agent names the chat otherwise.") {
                        TextField("Title", text: $title)
                    }
                    if let error {
                        Text(error).font(Typeface.secondary).foregroundStyle(palette.danger)
                    }
                }
                .frame(maxWidth: 640, alignment: .leading)
                .frame(maxWidth: .infinity)
                .padding(Metrics.pageInset)
            }
            .background(palette.bg.ignoresSafeArea())
            .disabled(working)
            .navigationTitle("New chat")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.disabled(working)
                }
                ToolbarItem(placement: .confirmationAction) {
                    if working {
                        ProgressView().accessibilityLabel("Starting…")
                    } else {
                        Button("Create") { Task { await create() } }
                            .disabled(agents.choice == nil)
                    }
                }
            }
        }
        .tint(palette.accent)
        .interactiveDismissDisabled(working)
        .task { await agents.load(from: model.session) }
    }

    private func create() async {
        guard !working, let choice = agents.choice else { return }
        working = true
        defer { working = false }
        let name = title.trimmingCharacters(in: .whitespacesAndNewlines)
        // A refusal keeps the sheet up and says why; closing it would look
        // as if nothing had been asked.
        guard await store.startChat(with: choice, title: name.isEmpty ? ChatStore.newChatTitle : name) != nil
        else {
            error = store.composerError
            return
        }
        agents.remember(choice)
        dismiss()
    }
}
