import Testing

@testable import ArchcarKit

@Test func phonePortraitUsesStackedShell() {
    #expect(MobileShellLayout.forWidth(393) == .stacked)
}

@Test func phoneLandscapeAndTabletWidthsUseSplitShell() {
    #expect(MobileShellLayout.forWidth(667) == .split)
    #expect(MobileShellLayout.forWidth(768) == .split)
}

@Test func stackedLayoutReopensSidebarOnDaemonSwitch() {
    #expect(MobileShellLayout.forWidth(393).reopensSidebarOnDaemonSwitch)
}

@Test func splitLayoutsDoNotReopenSidebarOnDaemonSwitch() {
    #expect(!MobileShellLayout.forWidth(667).reopensSidebarOnDaemonSwitch)
    #expect(!MobileShellLayout.forWidth(768).reopensSidebarOnDaemonSwitch)
}
