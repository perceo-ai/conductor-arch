// Generated from crates/rune-desktop/src/theme by `make ios-theme`.
// Do not edit by hand: the desktop's tests fail when this file and its
// tokens differ.
import Foundation

/// Every colour the app draws with, by role, for one mode.
public struct Palette: Sendable, Equatable {
    public let surfaceWindow: ColorComponents
    public let surfacePanel: ColorComponents
    public let surfaceContent: ColorComponents
    public let surfaceRaised: ColorComponents
    public let surfaceOverlay: ColorComponents
    public let surfaceCode: ColorComponents
    public let surfaceMuted: ColorComponents
    public let textHeading: ColorComponents
    public let textBody: ColorComponents
    public let textLabel: ColorComponents
    public let textFaint: ColorComponents
    public let borderHairline: ColorComponents
    public let borderStrong: ColorComponents
    public let borderLit: ColorComponents
    public let overlayHover: ColorComponents
    public let overlayHoverSoft: ColorComponents
    public let overlaySelected: ColorComponents
    public let overlayScrim: ColorComponents
    public let accentFill: ColorComponents
    public let accentOnFill: ColorComponents
    public let accentWash: ColorComponents
    public let accentOnWash: ColorComponents
    public let accentWashSoft: ColorComponents
    public let accentRing: ColorComponents
    public let accentEdge: ColorComponents
    public let statusSuccess: ColorComponents
    public let statusWarning: ColorComponents
    public let statusError: ColorComponents
    public let tintPositiveBackground: ColorComponents
    public let tintPositiveForeground: ColorComponents
    public let tintNegativeBackground: ColorComponents
    public let tintNegativeForeground: ColorComponents
    public let tintWarningBackground: ColorComponents
    public let tintWarningForeground: ColorComponents
    public let tintInfoBackground: ColorComponents
    public let tintInfoForeground: ColorComponents
    public let diffAddedAccent: ColorComponents
    public let diffAddedBackground: ColorComponents
    public let diffAddedForeground: ColorComponents
    public let diffAddedWord: ColorComponents
    public let diffRemovedAccent: ColorComponents
    public let diffRemovedBackground: ColorComponents
    public let diffRemovedForeground: ColorComponents
    public let diffRemovedWord: ColorComponents
    public let diffHeaderBackground: ColorComponents
    public let diffHunkBackground: ColorComponents
    public let diffHunkForeground: ColorComponents
    public let syntaxKeyword: ColorComponents
    public let syntaxString: ColorComponents
    public let syntaxNumber: ColorComponents
    public let syntaxFunction: ColorComponents
    public let syntaxTypeName: ColorComponents
    public let syntaxComment: ColorComponents
    public let syntaxPunctuation: ColorComponents
    public let codeForeground: ColorComponents
    public let codeGutter: ColorComponents
    public let codeBorder: ColorComponents
    public let codeActiveLine: ColorComponents
    public let gitIdle: ColorComponents
    public let gitNoPullRequest: ColorComponents
    public let gitLocal: ColorComponents
    public let gitRunning: ColorComponents
    public let gitBehind: ColorComponents
    public let gitFailing: ColorComponents
    public let gitReady: ColorComponents
    public let gitMerged: ColorComponents
    public let workspaceBlocked: ColorComponents
    public let workspaceRunning: ColorComponents
    public let workspaceWorking: ColorComponents
    public let workspaceReview: ColorComponents
    public let workspaceChanges: ColorComponents
    public let workspaceIdle: ColorComponents
    public let workspaceArchived: ColorComponents
    public let terminalBackground: ColorComponents
    public let terminalForeground: ColorComponents
    public let terminalCursor: ColorComponents
    public let terminalSelection: ColorComponents
}

public enum Theme {
    public static let dark = Palette(
        surfaceWindow: rgb(15, 15, 17),
        surfacePanel: rgb(22, 22, 24),
        surfaceContent: rgb(28, 28, 31),
        surfaceRaised: rgb(35, 35, 39),
        surfaceOverlay: rgb(42, 42, 47),
        surfaceCode: rgb(20, 20, 22),
        surfaceMuted: rgb(22, 22, 24),
        textHeading: rgb(237, 237, 239),
        textBody: rgb(201, 201, 206),
        textLabel: rgb(166, 166, 175),
        textFaint: rgb(112, 112, 122),
        borderHairline: rgb(255, 255, 255, 0.08),
        borderStrong: rgb(255, 255, 255, 0.14),
        borderLit: rgb(255, 255, 255, 0.045),
        overlayHover: rgb(255, 255, 255, 0.05),
        overlayHoverSoft: rgb(255, 255, 255, 0.035),
        overlaySelected: rgb(255, 255, 255, 0.08),
        overlayScrim: rgb(0, 0, 0, 0.5),
        accentFill: rgb(205, 184, 143),
        accentOnFill: rgb(11, 16, 32),
        accentWash: rgb(205, 184, 143, 0.14),
        accentOnWash: rgb(205, 184, 143),
        accentWashSoft: rgb(205, 184, 143, 0.08),
        accentRing: rgb(205, 184, 143, 0.32),
        accentEdge: rgb(205, 184, 143, 0.42),
        statusSuccess: rgb(95, 185, 138),
        statusWarning: rgb(217, 164, 65),
        statusError: rgb(234, 118, 122),
        tintPositiveBackground: rgb(95, 185, 138, 0.14),
        tintPositiveForeground: rgb(95, 185, 138),
        tintNegativeBackground: rgb(234, 118, 122, 0.14),
        tintNegativeForeground: rgb(244, 160, 162),
        tintWarningBackground: rgb(217, 164, 65, 0.14),
        tintWarningForeground: rgb(217, 164, 65),
        tintInfoBackground: rgb(255, 255, 255, 0.08),
        tintInfoForeground: rgb(201, 201, 206),
        diffAddedAccent: rgb(95, 185, 138),
        diffAddedBackground: rgb(95, 185, 138, 0.1),
        diffAddedForeground: rgb(201, 201, 206),
        diffAddedWord: rgb(95, 185, 138, 0.22),
        diffRemovedAccent: rgb(234, 118, 122),
        diffRemovedBackground: rgb(234, 118, 122, 0.1),
        diffRemovedForeground: rgb(201, 201, 206),
        diffRemovedWord: rgb(234, 118, 122, 0.22),
        diffHeaderBackground: rgb(35, 35, 39),
        diffHunkBackground: rgb(35, 35, 39),
        diffHunkForeground: rgb(166, 166, 175),
        syntaxKeyword: rgb(185, 164, 232),
        syntaxString: rgb(156, 207, 154),
        syntaxNumber: rgb(224, 185, 124),
        syntaxFunction: rgb(143, 180, 240),
        syntaxTypeName: rgb(127, 200, 200),
        syntaxComment: rgb(112, 112, 122),
        syntaxPunctuation: rgb(166, 166, 175),
        codeForeground: rgb(201, 201, 206),
        codeGutter: rgb(112, 112, 122),
        codeBorder: rgb(255, 255, 255, 0.08),
        codeActiveLine: rgb(255, 255, 255, 0.05),
        gitIdle: rgb(166, 166, 175),
        gitNoPullRequest: rgb(185, 154, 85),
        gitLocal: rgb(205, 184, 143),
        gitRunning: rgb(123, 167, 212),
        gitBehind: rgb(143, 155, 179),
        gitFailing: rgb(224, 133, 133),
        gitReady: rgb(114, 194, 147),
        gitMerged: rgb(169, 140, 216),
        workspaceBlocked: rgb(217, 164, 65),
        workspaceRunning: rgb(95, 185, 138),
        workspaceWorking: rgb(217, 164, 65),
        workspaceReview: rgb(123, 167, 212),
        workspaceChanges: rgb(185, 154, 85),
        workspaceIdle: rgb(166, 166, 175),
        workspaceArchived: rgb(112, 112, 122),
        terminalBackground: rgb(15, 15, 17),
        terminalForeground: rgb(201, 201, 206),
        terminalCursor: rgb(205, 184, 143),
        terminalSelection: rgb(205, 184, 143, 0.32)
    )

    public static let light = Palette(
        surfaceWindow: rgb(243, 243, 245),
        surfacePanel: rgb(250, 250, 250),
        surfaceContent: rgb(255, 255, 255),
        surfaceRaised: rgb(238, 238, 241),
        surfaceOverlay: rgb(255, 255, 255),
        surfaceCode: rgb(246, 246, 248),
        surfaceMuted: rgb(243, 243, 245),
        textHeading: rgb(23, 23, 28),
        textBody: rgb(61, 61, 69),
        textLabel: rgb(92, 92, 100),
        textFaint: rgb(154, 154, 164),
        borderHairline: rgb(15, 15, 20, 0.1),
        borderStrong: rgb(15, 15, 20, 0.16),
        borderLit: rgb(255, 255, 255, 0.9),
        overlayHover: rgb(15, 15, 20, 0.05),
        overlayHoverSoft: rgb(15, 15, 20, 0.035),
        overlaySelected: rgb(15, 15, 20, 0.09),
        overlayScrim: rgb(15, 15, 20, 0.32),
        accentFill: rgb(125, 102, 56),
        accentOnFill: rgb(255, 255, 255),
        accentWash: rgb(125, 102, 56, 0.14),
        accentOnWash: rgb(91, 76, 49),
        accentWashSoft: rgb(125, 102, 56, 0.08),
        accentRing: rgb(125, 102, 56, 0.32),
        accentEdge: rgb(125, 102, 56, 0.42),
        statusSuccess: rgb(22, 117, 74),
        statusWarning: rgb(138, 93, 10),
        statusError: rgb(183, 54, 45),
        tintPositiveBackground: rgb(22, 143, 79, 0.12),
        tintPositiveForeground: rgb(18, 108, 68),
        tintNegativeBackground: rgb(190, 48, 48, 0.1),
        tintNegativeForeground: rgb(176, 52, 52),
        tintWarningBackground: rgb(180, 115, 10, 0.13),
        tintWarningForeground: rgb(124, 83, 8),
        tintInfoBackground: rgb(15, 15, 20, 0.06),
        tintInfoForeground: rgb(90, 90, 99),
        diffAddedAccent: rgb(46, 139, 87),
        diffAddedBackground: rgb(231, 246, 236),
        diffAddedForeground: rgb(31, 35, 40),
        diffAddedWord: rgb(22, 143, 79, 0.22),
        diffRemovedAccent: rgb(193, 69, 69),
        diffRemovedBackground: rgb(253, 236, 236),
        diffRemovedForeground: rgb(31, 35, 40),
        diffRemovedWord: rgb(190, 48, 48, 0.18),
        diffHeaderBackground: rgb(246, 246, 248),
        diffHunkBackground: rgb(241, 241, 244),
        diffHunkForeground: rgb(87, 96, 106),
        syntaxKeyword: rgb(107, 63, 160),
        syntaxString: rgb(47, 107, 58),
        syntaxNumber: rgb(138, 83, 32),
        syntaxFunction: rgb(31, 95, 168),
        syntaxTypeName: rgb(23, 107, 107),
        syntaxComment: rgb(154, 154, 164),
        syntaxPunctuation: rgb(92, 92, 100),
        codeForeground: rgb(38, 38, 44),
        codeGutter: rgb(154, 154, 164),
        codeBorder: rgb(217, 224, 232),
        codeActiveLine: rgb(15, 15, 20, 0.05),
        gitIdle: rgb(92, 92, 100),
        gitNoPullRequest: rgb(125, 98, 32),
        gitLocal: rgb(125, 102, 56),
        gitRunning: rgb(31, 95, 168),
        gitBehind: rgb(86, 98, 124),
        gitFailing: rgb(183, 54, 45),
        gitReady: rgb(22, 117, 74),
        gitMerged: rgb(107, 63, 160),
        workspaceBlocked: rgb(138, 93, 10),
        workspaceRunning: rgb(22, 117, 74),
        workspaceWorking: rgb(138, 93, 10),
        workspaceReview: rgb(31, 95, 168),
        workspaceChanges: rgb(125, 98, 32),
        workspaceIdle: rgb(92, 92, 100),
        workspaceArchived: rgb(154, 154, 164),
        terminalBackground: rgb(243, 243, 245),
        terminalForeground: rgb(61, 61, 69),
        terminalCursor: rgb(125, 102, 56),
        terminalSelection: rgb(125, 102, 56, 0.32)
    )

    /// Padding, gaps and margins, in points.
    public enum Space {
        public static let hair: Double = 2
        public static let xs: Double = 4
        public static let sm: Double = 6
        public static let md: Double = 8
        public static let rail: Double = 10
        public static let lg: Double = 12
        public static let xl: Double = 16
        public static let page: Double = 22
        public static let xxl: Double = 32
    }

    /// Corner radii, by element size.
    public enum Radius {
        public static let xs: Double = 4
        public static let sm: Double = 6
        public static let md: Double = 8
        public static let lg: Double = 12
        public static let pill: Double = 999
    }

    /// The room around the sidebar's headings.
    public enum Sidebar {
        public static let sectionAbove: Double = 12
        public static let sectionBelow: Double = 2
        public static let repositoryAbove: Double = 4
        public static let repositoryBelow: Double = 2
    }

    /// Controls and chrome.
    public enum Size {
        public static let border: Double = 1
        public static let focusRing: Double = 2
        public static let control: Double = 30
        public static let iconButton: Double = 24
        public static let icon: Double = 14
        public static let iconSmall: Double = 12
        public static let rowIcon: Double = 16
        public static let iconLarge: Double = 28
        public static let dot: Double = 6
        public static let avatar: Double = 16
        public static let titlebar: Double = 38
        public static let sidebarDefault: Double = 280
        public static let sidebarMin: Double = 220
        public static let sidebarMax: Double = 420
        public static let contentMin: Double = 360
        public static let chatColumn: Double = 820
        public static let chatMeasure: Double = 620
        public static let chatMeasureQuiet: Double = 540
        public static let chatBubble: Double = 560
        public static let chatEventRow: Double = 26
        public static let quoteRule: Double = 2
        public static let chatCardIndent: Double = 18
        public static let chatCardBodyMax: Double = 320
        public static let chatCardDot: Double = 4
        public static let chatChipMax: Double = 200
        public static let loaderCell: Double = 6
        public static let loaderDot: Double = 3.5
        public static let diffFileHeader: Double = 34
        public static let chatTabBar: Double = 30
        public static let chatTabMax: Double = 238
        public static let chatTabRule: Double = 2
        public static let paneBar: Double = 38
        public static let panePanels: Double = 300
        public static let dockBar: Double = 34
        public static let dock: Double = 300
        public static let dockTab: Double = 26
        public static let dialog: Double = 420
        public static let dialogWide: Double = 640
        public static let treeIndent: Double = 14
        public static let readable: Double = 760
        public static let factName: Double = 132
        public static let meter: Double = 6
        public static let settingsRail: Double = 216
        public static let colorChip: Double = 18
    }

    /// Durations, in seconds.
    public enum Motion {
        public static let instant: Double = 0.08
        public static let fast: Double = 0.14
        public static let base: Double = 0.22
        public static let slow: Double = 0.38
        public static let cycle: Double = 1.8
    }

    /// Row heights and padding for each density setting.
    public enum Density {
        public static let compact = DensityToken(row: 26, navRow: 26, sectionHeader: 26, cardPadding: 8)
        public static let cozy = DensityToken(row: 30, navRow: 30, sectionHeader: 28, cardPadding: 10)
        public static let comfortable = DensityToken(row: 40, navRow: 40, sectionHeader: 32, cardPadding: 14)
    }

    /// The type scale, written at the default font size.
    public enum TypeScale {
        public static let baseSize: Double = 13
        public static let display = TextStyleToken(family: .sans, size: 22, weight: 600, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let title = TextStyleToken(family: .sans, size: 16, weight: 600, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let heading = TextStyleToken(family: .sans, size: 14, weight: 600, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let body = TextStyleToken(family: .sans, size: 13, weight: 400, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let bodyStrong = TextStyleToken(family: .sans, size: 13, weight: 500, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let small = TextStyleToken(family: .sans, size: 12, weight: 400, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let smallStrong = TextStyleToken(family: .sans, size: 12, weight: 500, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let caption = TextStyleToken(family: .sans, size: 11, weight: 400, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let captionStrong = TextStyleToken(family: .sans, size: 11, weight: 600, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let overline = TextStyleToken(family: .sans, size: 11, weight: 600, lineHeight: 1.35, tracking: 0.6, uppercase: true)
        public static let sidebarSection = TextStyleToken(family: .sans, size: 13, weight: 600, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let sidebarRepository = TextStyleToken(family: .sans, size: 11, weight: 600, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let micro = TextStyleToken(family: .sans, size: 10, weight: 500, lineHeight: 1.35, tracking: 0, uppercase: false)
        public static let code = TextStyleToken(family: .mono, size: 13, weight: 400, lineHeight: 1.5, tracking: 0, uppercase: false)
        public static let codeSmall = TextStyleToken(family: .mono, size: 11, weight: 400, lineHeight: 1.5, tracking: 0, uppercase: false)
        public static let terminal = TextStyleToken(family: .terminal, size: 13, weight: 400, lineHeight: 1.25, tracking: 0, uppercase: false)
    }
}

private func rgb(_ red: Double, _ green: Double, _ blue: Double, _ alpha: Double = 1) -> ColorComponents {
    ColorComponents(red: red / 255, green: green / 255, blue: blue / 255, alpha: alpha)
}
