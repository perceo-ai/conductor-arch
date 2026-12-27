import ArchcarKit
import SwiftUI

/// The desktop's sidebar: the machine in use, the pages, a filter, the
/// Archductors, then every repository with its workspaces. Same names, at
/// the desktop's Compact density, with the pages folded into one row of
/// glyphs so a phone on its side shows workspaces without a scroll.
struct SidebarView: View {
    @State private var pairing = false
    @State private var searching = false
    @State private var addingRepository = false
    @State private var creatingIn: RepositorySummary?
    @State private var creatingArchductor = false
    @State private var archductorAction: ArchductorAction?

    // The body is kept shallow on purpose. Each part of the list is its own
    // view below: written as one nested closure, the list's type grew with
    // every row kind, and a Debug build on a phone ran out of main-thread
    // stack building it.
    var body: some View {
        VStack(alignment: .leading, spacing: ShellMetrics.hair) {
            SidebarTopRow(pairing: $pairing)
            SidebarList(
                searching: $searching, addingRepository: $addingRepository, creatingIn: $creatingIn,
                creatingArchductor: $creatingArchductor, archductorAction: $archductorAction)
        }
        .padding(.horizontal, ShellMetrics.gap)
        .padding(.vertical, ShellMetrics.gap)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Sidebar")
        .modifier(
            SidebarSheets(
                pairing: $pairing, searching: $searching, addingRepository: $addingRepository,
                creatingIn: $creatingIn, creatingArchductor: $creatingArchductor,
                archductorAction: $archductorAction))
    }
}

// MARK: - Parts of the sidebar

/// One row for the machine and the toggle: a phone on its side has few rows
/// to give, and the workspaces need them.
private struct SidebarTopRow: View {
    @Binding var pairing: Bool

    var body: some View {
        HStack(spacing: ShellMetrics.hair) {
            MachineSwitcher(pairing: $pairing)
            SidebarToggle()
        }
    }
}

/// Everything the sidebar opens over itself.
private struct SidebarSheets: ViewModifier {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Binding var pairing: Bool
    @Binding var searching: Bool
    @Binding var addingRepository: Bool
    @Binding var creatingIn: RepositorySummary?
    @Binding var creatingArchductor: Bool
    @Binding var archductorAction: ArchductorAction?

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $pairing) { PairDaemonView() }
            .sheet(isPresented: $searching) { SearchSheet() }
            .sheet(isPresented: $addingRepository) { AddRepositorySheet() }
            .sheet(item: $creatingIn) { NewWorkspaceSheet(repository: $0) }
            .sheet(isPresented: $creatingArchductor) {
                if let store = model.archductors {
                    NewArchductorSheet(store: store) { created in
                        shell.show(.archductor(id: created.id))
                    }
                }
            }
            .archductorActions($archductorAction, store: model.archductors)
    }
}

/// The part that scrolls: the pages, the filter, the Archductors, then every
/// repository with its workspaces.
private struct SidebarList: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Binding var searching: Bool
    @Binding var addingRepository: Bool
    @Binding var creatingIn: RepositorySummary?
    @Binding var creatingArchductor: Bool
    @Binding var archductorAction: ArchductorAction?

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: ShellMetrics.hair) {
                SidebarPages(searching: $searching)
                if let store = model.workspaces {
                    SidebarStaleNote(store: store)
                    SidebarArchductors(creating: $creatingArchductor, action: $archductorAction)
                    SidebarWorkspaces(store: store, addingRepository: $addingRepository, creatingIn: $creatingIn)
                }
            }
            .rowsMove(model.workspaces?.workspaces.map(\.id) ?? [])
            .keepsScroll("sidebar", in: shell.scroll)
        }
        .refreshable {
            async let inventory: Void? = model.workspaces?.refresh()
            async let managers: Void? = model.archductors?.refresh()
            _ = await (inventory, managers)
        }
    }
}

/// The desktop's pages as one row of glyphs, in its order, with Settings at
/// the end, then the filter. As a row each, they pushed every workspace off
/// a phone's screen.
private struct SidebarPages: View {
    @Environment(ShellState.self) private var shell
    @Binding var searching: Bool

    var body: some View {
        @Bindable var shell = shell
        HStack(spacing: ShellMetrics.hair) {
            SidebarPageButton(title: "Dashboard", icon: .dashboard, selected: shell.route == .dashboard) {
                shell.show(.dashboard)
            }
            SidebarPageButton(title: "Attention", icon: .attention, selected: shell.route == .attention) {
                shell.show(.attention)
            }
            SidebarPageButton(title: "History", icon: .history, selected: shell.route == .history) {
                shell.show(.history)
            }
            SidebarPageButton(title: "Search", icon: .search, selected: false) {
                searching = true
            }
            SidebarPageButton(title: "Settings", icon: .settings, selected: shell.route == .settings) {
                shell.show(.settings)
            }
        }
        SidebarFilterField(text: $shell.filter)
    }
}

/// One page, as a glyph. Its name is what a screen reader says.
private struct SidebarPageButton: View {
    @Environment(\.palette) private var palette
    let title: String
    let icon: AppIcon
    let selected: Bool
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            icon.image
                .foregroundStyle(selected ? palette.textStrong : palette.textMuted)
                .frame(maxWidth: .infinity)
                .frame(height: SidebarMetrics.row)
                .background(
                    selected ? palette.selected : palette.clear,
                    in: RoundedRectangle(cornerRadius: ShellMetrics.rowRadius, style: .continuous))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}

private struct SidebarStaleNote: View {
    @Environment(\.settling) private var settling
    let store: WorkspacesStore

    var body: some View {
        if store.isStale, !settling {
            StaleBanner(isDisconnected: store.isDisconnected, cause: store.lastError)
                .padding(.top, ShellMetrics.gap)
        }
    }
}

// MARK: Archductors

private struct SidebarArchductors: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    @Binding var creating: Bool
    @Binding var action: ArchductorAction?

    var body: some View {
        if let store = model.archductors, store.isSupported {
            SidebarHeading(
                title: "Archductors", count: store.archductors.count,
                folded: shell.archductorsFolded,
                toggleFold: { withAnimation(Motion.travel) { shell.archductorsFolded.toggle() } }
            ) {
                SidebarIconButton(icon: .add, label: "New Archductor") { creating = true }
                    .accessibilityIdentifier("new-archductor")
            }
            .padding(.top, CGFloat(Theme.Sidebar.sectionAbove))
            if !shell.archductorsFolded {
                SidebarArchductorRows(store: store, action: $action)
            }
        }
    }
}

private struct SidebarArchductorRows: View {
    @Environment(ShellState.self) private var shell
    let store: ArchductorsStore
    @Binding var action: ArchductorAction?

    var body: some View {
        let found = store.archductors.filter {
            SidebarFilter.matches(shell.filter, in: [$0.name])
        }
        if store.archductors.isEmpty {
            SidebarNote(text: "No Archductors yet")
        }
        ForEach(found) { archductor in
            SidebarArchductorEntry(archductor: archductor, store: store, action: $action)
        }
        if let error = store.lastError {
            SidebarNote(text: error, isError: true)
        }
    }
}

private struct SidebarArchductorEntry: View {
    @Environment(AppModel.self) private var model
    @Environment(ShellState.self) private var shell
    let archductor: Archductor
    let store: ArchductorsStore
    @Binding var action: ArchductorAction?

    var body: some View {
        ArchductorSidebarRow(
            archductor: archductor,
            needsYou: ArchductorTargetState.needsInput(archductor) { name in
                model.workspaces?.workspaces.first { $0.name == name }
            },
            selected: shell.route == .archductor(id: archductor.id)
        ) {
            shell.show(.archductor(id: archductor.id))
        }
        .contextMenu {
            ArchductorMenuItems(archductor: archductor, store: store, action: $action)
        }
    }
}

// MARK: Workspaces

private struct SidebarWorkspaces: View {
    @Environment(ShellState.self) private var shell
    let store: WorkspacesStore
    @Binding var addingRepository: Bool
    @Binding var creatingIn: RepositorySummary?

    var body: some View {
        SidebarHeading(title: "Workspaces") {
            SidebarIconButton(icon: .add, label: "Add repository") { addingRepository = true }
        }
        .padding(.top, CGFloat(Theme.Sidebar.sectionAbove))

        if store.groups.isEmpty && store.orphanedWorkspaces.isEmpty {
            SidebarNote(text: "No repositories yet")
        }
        ForEach(SidebarFilter.apply(shell.filter, to: store.groups)) { group in
            SidebarRepositorySection(
                repository: group.repository, workspaces: group.workspaces, store: store,
                creatingIn: $creatingIn)
        }
        SidebarOrphans(store: store)
    }
}

/// One repository: its heading, then its workspaces unless it is folded.
private struct SidebarRepositorySection: View {
    @Environment(ShellState.self) private var shell
    let repository: RepositorySummary
    let workspaces: [WorkspaceSummary]
    let store: WorkspacesStore
    @Binding var creatingIn: RepositorySummary?

    var body: some View {
        let folded = shell.foldedRepositories.contains(repository.id)
        SidebarHeading(
            title: repository.name, count: workspaces.count, isRepository: true,
            folded: folded,
            toggleFold: { shell.toggleFold(repositoryID: repository.id) }
        ) {
            SidebarIconButton(icon: .add, label: "New workspace") {
                creatingIn = repository
            }
            .disabled(store.isStale)
        }
        .padding(.top, CGFloat(Theme.Sidebar.repositoryAbove))
        if !folded {
            SidebarWorkspaceRows(workspaces: workspaces, store: store)
        }
    }
}

/// Workspaces whose repository is missing from the inventory; hiding them
/// would make a workspace disappear with no explanation.
private struct SidebarOrphans: View {
    @Environment(ShellState.self) private var shell
    let store: WorkspacesStore

    var body: some View {
        let orphans = store.orphanedWorkspaces.filter {
            SidebarFilter.matches(shell.filter, workspace: $0)
        }
        if !orphans.isEmpty {
            SidebarHeading(title: "Other workspaces", count: orphans.count, isRepository: true)
                .padding(.top, CGFloat(Theme.Sidebar.repositoryAbove))
            SidebarWorkspaceRows(workspaces: orphans, store: store)
        }
    }
}

private struct SidebarWorkspaceRows: View {
    let workspaces: [WorkspaceSummary]
    let store: WorkspacesStore

    var body: some View {
        ForEach(workspaces) { workspace in
            SidebarWorkspaceEntry(workspace: workspace, store: store)
        }
    }
}

private struct SidebarWorkspaceEntry: View {
    @Environment(ShellState.self) private var shell
    let workspace: WorkspaceSummary
    let store: WorkspacesStore

    var body: some View {
        WorkspaceSidebarRow(workspace: workspace, selected: shell.shows(workspaceID: workspace.id)) {
            shell.open(workspace: workspace)
        }
        .contextMenu {
            Button("Archive", role: .destructive) {
                Task { await store.archive(workspace, removeWorktree: false) }
            }
        }
    }
}

// MARK: - Rows

/// The sidebar's measurements: the desktop's Compact density and its type at
/// the desktop's own size.
///
/// On a phone on its side the sidebar has about 370 points of height; at
/// anything roomier the pages alone filled it. The rest of the app is drawn
/// at the same density and size.
enum SidebarMetrics {
    private static let density = Theme.Density.compact

    static var row: CGFloat { scaled(density.navRow) }
    static var sectionHeader: CGFloat { scaled(density.sectionHeader) }
    static var body: Font { Typeface.compact(Theme.TypeScale.body) }
    static var bodyStrong: Font { Typeface.compact(Theme.TypeScale.bodyStrong) }
    static var note: Font { Typeface.compact(Theme.TypeScale.small) }
    static var micro: Font { Typeface.compact(Theme.TypeScale.caption) }

    private static func scaled(_ value: Double) -> CGFloat {
        UIFontMetrics.default.scaledValue(for: CGFloat(value))
    }
}

/// Shows and hides the sidebar. It sits in the same place either way.
struct SidebarToggle: View {
    @Environment(ShellState.self) private var shell

    var body: some View {
        SidebarIconButton(
            icon: .sidebar, label: shell.sidebarShown ? "Hide sidebar" : "Show sidebar"
        ) {
            shell.toggleSidebar()
        }
        .frame(height: SidebarMetrics.row)
    }
}

/// The machine in use, and the way to another one.
private struct MachineSwitcher: View {
    @Environment(AppModel.self) private var model
    @Environment(\.palette) private var palette
    @Binding var pairing: Bool

    var body: some View {
        Menu {
            ForEach(model.saved) { machine in
                Button {
                    Task { await model.activate(machine) }
                } label: {
                    if machine.id == model.activeDaemon?.id {
                        Label(machine.label, systemImage: AppIcon.menuCheck)
                    } else {
                        Text(machine.label)
                    }
                }
            }
            Divider()
            Button("Add machine…") { pairing = true }
        } label: {
            HStack(spacing: ShellMetrics.gap) {
                AppIcon.machine.image
                    .font(.system(size: ShellMetrics.icon))
                    .frame(width: ShellMetrics.rowIcon)
                Text(model.activeDaemon?.label ?? "No machine yet")
                    .font(SidebarMetrics.bodyStrong)
                    .lineLimit(1)
                AppIcon.expanded.small
                    .foregroundStyle(palette.textMuted)
                Spacer(minLength: 0)
            }
            .foregroundStyle(palette.textStrong)
            .padding(.horizontal, ShellMetrics.gap)
            .frame(height: SidebarMetrics.row)
            .contentShape(Rectangle())
        }
        .accessibilityLabel("Machine: \(model.activeDaemon?.label ?? "none")")
        .accessibilityIdentifier("machine-switcher")
    }
}

/// The frame every sidebar row shares: height, inset, and the selected fill.
private struct SidebarRowBody<Content: View>: View {
    @Environment(\.palette) private var palette
    let selected: Bool
    @ViewBuilder let content: Content

    var body: some View {
        HStack(spacing: ShellMetrics.gap) { content }
            .font(SidebarMetrics.body)
            .foregroundStyle(selected ? palette.textStrong : palette.text)
            .lineLimit(1)
            .padding(.horizontal, ShellMetrics.gap)
            .frame(height: SidebarMetrics.row)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(
                selected ? palette.selected : palette.clear,
                in: RoundedRectangle(cornerRadius: ShellMetrics.rowRadius, style: .continuous))
            .contentShape(Rectangle())
    }
}

private struct SidebarFilterField: View {
    @Environment(\.palette) private var palette
    @Binding var text: String

    var body: some View {
        HStack(spacing: ShellMetrics.gap) {
            AppIcon.filter.image
                .font(.system(size: ShellMetrics.icon))
                .foregroundStyle(palette.textMuted)
                .frame(width: ShellMetrics.rowIcon)
            TextField("Filter", text: $text)
                .font(SidebarMetrics.body)
                .foregroundStyle(palette.text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.done)
            if !text.isEmpty {
                Button {
                    text = ""
                } label: {
                    AppIcon.clear.image.foregroundStyle(palette.textQuiet)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Clear filter")
            }
        }
        .padding(.horizontal, ShellMetrics.gap)
        .frame(height: SidebarMetrics.row)
        .background(
            palette.chrome,
            in: RoundedRectangle(cornerRadius: ShellMetrics.rowRadius, style: .continuous))
    }
}

/// A section's heading ("Workspaces") or, one level down, a repository's.
private struct SidebarHeading<Actions: View>: View {
    @Environment(\.palette) private var palette
    let title: String
    var count: Int?
    var isRepository = false
    var folded = false
    var toggleFold: (() -> Void)?
    @ViewBuilder var actions: Actions

    var body: some View {
        HStack(spacing: ShellMetrics.tight) {
            Button {
                toggleFold?()
            } label: {
                HStack(spacing: ShellMetrics.tight) {
                    Text(title)
                        .font(
                            Typeface.compact(
                                isRepository
                                    ? Theme.TypeScale.sidebarRepository : Theme.TypeScale.sidebarSection))
                        .foregroundStyle(isRepository ? palette.textMuted : palette.text)
                        .lineLimit(1)
                    if let count {
                        Text("\(count)")
                            .font(SidebarMetrics.micro.monospacedDigit())
                            .foregroundStyle(palette.textMuted)
                    }
                    if toggleFold != nil {
                        (folded ? AppIcon.folded : AppIcon.expanded).small
                            .foregroundStyle(palette.textQuiet)
                    }
                    Spacer(minLength: 0)
                }
                .frame(maxHeight: .infinity)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(toggleFold == nil)
            .accessibilityAddTraits(.isHeader)
            .accessibilityValue(toggleFold == nil ? "" : (folded ? "Folded" : "Open"))
            actions
        }
        .padding(.leading, ShellMetrics.gap)
        .frame(height: SidebarMetrics.sectionHeader)
    }
}

extension SidebarHeading where Actions == EmptyView {
    init(
        title: String, count: Int? = nil, isRepository: Bool = false, folded: Bool = false,
        toggleFold: (() -> Void)? = nil
    ) {
        self.init(
            title: title, count: count, isRepository: isRepository, folded: folded,
            toggleFold: toggleFold
        ) { EmptyView() }
    }
}

/// A glyph-only button, with the room a finger needs around it.
struct SidebarIconButton: View {
    @Environment(\.palette) private var palette
    @Environment(\.isEnabled) private var isEnabled
    let icon: AppIcon
    let label: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            icon.image
                .font(.system(size: ShellMetrics.icon))
                .foregroundStyle(isEnabled ? palette.textMuted : palette.textQuiet)
                .frame(width: ShellMetrics.sectionHeader, height: ShellMetrics.sectionHeader)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

private struct SidebarNote: View {
    @Environment(\.palette) private var palette
    let text: String
    var isError = false

    var body: some View {
        Text(text)
            .font(SidebarMetrics.note)
            .foregroundStyle(isError ? palette.danger : palette.textMuted)
            .padding(.horizontal, ShellMetrics.gap)
            .padding(.vertical, ShellMetrics.tight)
    }
}

/// One workspace: where its branch stands, its name, what changed, and
/// whether an agent is at work or waiting.
private struct WorkspaceSidebarRow: View {
    @Environment(\.palette) private var palette
    let workspace: WorkspaceSummary
    let selected: Bool
    let open: () -> Void

    private var state: GitStateKind { GitStateKind.kind(for: workspace) }

    var body: some View {
        Button(action: open) {
            SidebarRowBody(selected: selected) {
                Glyph(state.symbolName)
                    .font(.system(size: ShellMetrics.icon))
                    .foregroundStyle(Color(components: state.color(in: palette)))
                    .frame(width: ShellMetrics.rowIcon)
                Text(DisplayName.workspace(workspace.name))
                Spacer(minLength: ShellMetrics.tight)
                if workspace.changedFiles > 0 || workspace.diffAdditions + workspace.diffDeletions > 0 {
                    HStack(spacing: ShellMetrics.tight) {
                        Text("+\(workspace.diffAdditions)").foregroundStyle(palette.diffAdd)
                        Text("\u{2212}\(workspace.diffDeletions)").foregroundStyle(palette.diffDelete)
                    }
                    .font(Typeface.monoSmall)
                    .layoutPriority(1)
                }
                mark
            }
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityText)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityIdentifier("workspace-\(workspace.name)")
    }

    /// Waiting on a person outranks working: it is the one that needs a tap.
    @ViewBuilder
    private var mark: some View {
        if workspace.awaitingInput {
            Circle()
                .fill(palette.warning)
                .frame(width: ShellMetrics.dot, height: ShellMetrics.dot)
        } else if WorkspaceActivity.activity(for: workspace) != nil {
            ProgressView()
                .controlSize(.mini)
                .tint(Color(components: palette.workspaceWorking))
        }
    }

    private var accessibilityText: String {
        var parts = [
            DisplayName.workspace(workspace.name),
            state.title(pullRequest: workspace.pullRequestNumber),
        ]
        if workspace.awaitingInput {
            parts.append("An agent is waiting for your answer")
        } else if let activity = WorkspaceActivity.activity(for: workspace) {
            parts.append(activity.title)
        }
        return parts.joined(separator: " \u{b7} ")
    }
}

private struct ArchductorSidebarRow: View {
    @Environment(\.palette) private var palette
    let archductor: Archductor
    let needsYou: Bool
    let selected: Bool
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            SidebarRowBody(selected: selected) {
                AppIcon.archductor.image
                    .font(.system(size: ShellMetrics.icon))
                    .foregroundStyle(palette.textMuted)
                    .frame(width: ShellMetrics.rowIcon)
                Text(archductor.name.isEmpty ? "Untitled Archductor" : archductor.name)
                Spacer(minLength: ShellMetrics.tight)
                if archductor.watchPaused {
                    Text("Paused")
                        .font(SidebarMetrics.micro)
                        .foregroundStyle(palette.textMuted)
                } else if !archductor.targets.isEmpty {
                    HStack(spacing: ShellMetrics.tight) {
                        Text("\(archductor.targets.count)").font(SidebarMetrics.micro.monospacedDigit())
                        AppIcon.watching.small
                    }
                    .foregroundStyle(palette.textMuted)
                    .accessibilityLabel("Watching \(archductor.targets.count)")
                }
                if needsYou {
                    Circle()
                        .fill(palette.warning)
                        .frame(width: ShellMetrics.dot, height: ShellMetrics.dot)
                        .accessibilityLabel("A chat it watches is waiting for you")
                }
            }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
