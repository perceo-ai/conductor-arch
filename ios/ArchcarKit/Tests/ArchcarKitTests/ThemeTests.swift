import Testing

@testable import ArchcarKit

// `Theme.swift` is written from the desktop's theme tokens, and the desktop's
// own tests fail when it is stale. These check what the phone relies on: that
// the file carries both modes, and the values the owner approved.

private func rgb(_ red: Double, _ green: Double, _ blue: Double, _ alpha: Double = 1) -> ColorComponents {
    ColorComponents(red: red / 255, green: green / 255, blue: blue / 255, alpha: alpha)
}

@Test func themeModesDiffer() {
    // If these matched, the generator read one mode twice and the light theme
    // would ship as dark.
    #expect(Theme.dark != Theme.light)
    #expect(Theme.dark.surfaceWindow.red < 0.2)
    #expect(Theme.light.surfaceWindow.red > 0.8)
}

@Test func themeCarriesTheDesktopPalette() {
    let dark = Theme.dark
    #expect(dark.surfaceWindow == rgb(15, 15, 17))
    #expect(dark.surfacePanel == rgb(22, 22, 24))
    #expect(dark.surfaceContent == rgb(28, 28, 31))
    #expect(dark.textHeading == rgb(237, 237, 239))
    #expect(dark.textBody == rgb(201, 201, 206))
    #expect(dark.borderHairline == rgb(255, 255, 255, 0.08))
    #expect(dark.statusSuccess == rgb(95, 185, 138))
    // Champagne, the default accent, and what is drawn on it.
    #expect(dark.accentFill == rgb(205, 184, 143))
    #expect(dark.accentOnFill == rgb(11, 16, 32))

    let light = Theme.light
    #expect(light.surfaceWindow == rgb(243, 243, 245))
    #expect(light.surfaceContent == rgb(255, 255, 255))
    #expect(light.accentFill == rgb(125, 102, 56))
    #expect(light.accentOnFill == rgb(255, 255, 255))
}

@Test func derivedRolesFollowTheTokensTheyAreCutFrom() {
    for palette in [Theme.dark, Theme.light] {
        #expect(palette.gitLocal == palette.accentFill)
        #expect(palette.gitIdle == palette.textLabel)
        #expect(palette.workspaceRunning == palette.statusSuccess)
        #expect(palette.terminalBackground == palette.surfaceWindow)
    }
}

@Test func scalesCarryTheDesktopSteps() {
    #expect(Theme.Radius.xs == 4)
    #expect(Theme.Radius.sm == 6)
    #expect(Theme.Radius.md == 8)
    #expect(Theme.Radius.lg == 12)
    #expect(Theme.Space.rail == 10)
    #expect(Theme.Size.paneBar == 38)
    #expect(Theme.Density.compact.row < Theme.Density.cozy.row)
    #expect(Theme.Density.cozy.row < Theme.Density.comfortable.row)
}

@Test func typeScaleIsWrittenAtTheDesktopBase() {
    #expect(Theme.TypeScale.baseSize == 13)
    #expect(Theme.TypeScale.body.size == Theme.TypeScale.baseSize)
    #expect(Theme.TypeScale.body.family == .sans)
    #expect(Theme.TypeScale.bodyStrong.weight > Theme.TypeScale.body.weight)
    #expect(Theme.TypeScale.code.family == .mono)
    #expect(Theme.TypeScale.overline.uppercase)
}
