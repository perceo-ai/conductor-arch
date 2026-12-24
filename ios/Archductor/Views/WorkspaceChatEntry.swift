import ArchcarKit
import SwiftUI

/// Opening one chat directly needs its own store, because a ChatStore is
/// scoped to one workspace. An Archductor's chat is opened the same way, by
/// its hidden workspace's name, which has no `WorkspaceSummary`.
struct WorkspaceChatEntry: View {
    @Environment(AppModel.self) private var model
    let workspaceName: String
    let threadID: Int64
    @State private var store: ChatStore?

    init(workspace: WorkspaceSummary, threadID: Int64) {
        self.init(workspaceName: workspace.name, threadID: threadID)
    }

    init(workspaceName: String, threadID: Int64) {
        self.workspaceName = workspaceName
        self.threadID = threadID
    }

    var body: some View {
        Group {
            if let store {
                ChatView(store: store)
            } else {
                ProgressView()
            }
        }
        .task {
            guard store == nil, let session = model.session else { return }
            let store = ChatStore(session: session, workspace: workspaceName)
            await store.refreshThreads()
            await store.select(threadID: threadID)
            self.store = store
        }
    }
}
