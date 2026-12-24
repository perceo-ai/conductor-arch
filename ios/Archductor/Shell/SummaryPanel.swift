import ArchcarKit
import SwiftUI

/// The desktop's Summary panel: the workspace's handoff note, what the chat on
/// show is keeping track of, the work tracked on the branch, and the agent
/// sessions working on the same files.
struct SummaryPanel: View {
    @Environment(\.palette) private var palette
    let store: SummaryStore
    /// The chat on show, which "Current chat" is about.
    let threadID: Int64?
    @State private var editing = false
    @State private var draft = ""

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Metrics.sectionSpacing) {
                summary
                PanelSection(title: "Current chat") {
                    if threadID == nil {
                        PanelNote("Open a chat to see what it is keeping track of.")
                    } else if let kept = store.currentChat {
                        MarkdownText(source: kept)
                    } else if let error = store.briefingError {
                        PanelNote(error)
                    } else {
                        PanelNote("Nothing is kept for this chat yet. It appears after the next turn.")
                    }
                }
                PanelSection(title: "Open work") {
                    if store.openTasks.isEmpty {
                        PanelNote("No work is being tracked on this branch.")
                    } else {
                        ForEach(store.openTasks) { task in taskRow(task) }
                    }
                }
                if !store.overlaps.isEmpty {
                    PanelSection(title: "Agent sessions working on the same files") {
                        ForEach(store.overlaps, id: \.self) { overlap in
                            VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                                Text("\(overlap.sessionTitle) and \(overlap.otherSessionTitle)")
                                    .font(Typeface.body)
                                    .foregroundStyle(palette.text)
                                Text(overlap.paths.joined(separator: "\n"))
                                    .font(Typeface.monoSmall)
                                    .foregroundStyle(palette.textMuted)
                            }
                        }
                    }
                }
            }
            .padding(Metrics.pageInset)
        }
        .background(palette.bg)
        .refreshable { await store.refresh(threadID: threadID) }
        .task(id: threadID) { await store.refresh(threadID: threadID) }
        .task { await store.observe() }
    }

    @ViewBuilder
    private var summary: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.gap) {
            HStack(spacing: ShellMetrics.gap) {
                if let saved = store.summary {
                    Text("\(saved.author) · \(RelativeTime.format(epochSecondsString: saved.updatedAt))")
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.textMuted)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                if let busy = store.busy {
                    Text(busy)
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.textMuted)
                }
                Button("Refresh summary") { Task { await store.refreshSummary() } }
                    .disabled(store.busy != nil || editing)
                Button(editing ? "Stop editing" : "Edit summary") {
                    if !editing { draft = store.summary?.bodyMarkdown ?? "" }
                    editing.toggle()
                }
                .disabled(store.busy != nil)
            }
            .buttonStyle(QuietButtonStyle())

            if editing {
                editor
            } else if let saved = store.summary, !saved.bodyMarkdown.isEmpty {
                MarkdownText(source: saved.bodyMarkdown)
            } else if store.isLoaded {
                VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                    Text("No summary yet")
                        .font(Typeface.bodyStrong)
                        .foregroundStyle(palette.textStrong)
                    PanelNote(store.loadError ?? "It appears once an agent has something to record.")
                }
            } else {
                PanelNote("Loading…")
            }
            if let notice = store.notice { PanelNote(notice) }
        }
    }

    private var editor: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.gap) {
            TextField(
                "What is going on here, for whoever works on this next: the goal, where it stands, decisions made, what is next, open questions.",
                text: $draft, axis: .vertical
            )
            .lineLimit(4...14)
            .font(Typeface.body)
            .foregroundStyle(palette.text)
            .padding(ShellMetrics.gap)
            .panel(fill: \.content, radius: Metrics.radiusMedium)
            .accessibilityLabel("Summary text")
            .accessibilityIdentifier("summary-editor")
            HStack(spacing: ShellMetrics.gap) {
                Button("Save") {
                    Task { if await store.save(draft) { editing = false } }
                }
                .buttonStyle(AccentButtonStyle())
                Button("Draft for me") {
                    Task { if let text = await store.draft() { draft = text } }
                }
                .buttonStyle(QuietButtonStyle())
                Button("Cancel") { editing = false }
                    .buttonStyle(QuietButtonStyle())
            }
            .disabled(store.busy != nil)
        }
    }

    private func taskRow(_ task: TrackedTask) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: ShellMetrics.gap) {
            VStack(alignment: .leading, spacing: ShellMetrics.hair) {
                Text(task.title)
                    .font(Typeface.body)
                    .foregroundStyle(palette.text)
                if let reason = task.blockedReason, !reason.isEmpty {
                    Text(reason)
                        .font(Typeface.secondary)
                        .foregroundStyle(palette.textMuted)
                }
            }
            Spacer(minLength: ShellMetrics.gap)
            Text(task.statusLabel)
                .font(Typeface.micro)
                .foregroundStyle(task.status == "blocked" ? palette.warning : palette.textMuted)
        }
    }
}
