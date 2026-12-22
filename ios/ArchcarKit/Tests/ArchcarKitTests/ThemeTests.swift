import Testing

@testable import ArchcarKit

@Test func parsesHexColors() throws {
    #expect(ColorComponents(css: "#000") == ColorComponents(red: 0, green: 0, blue: 0, alpha: 1))
    #expect(ColorComponents(css: "#ffffff")?.red == 1)
    #expect(ColorComponents(css: "#00000080")?.alpha == 128.0 / 255.0)
}

@Test func parsesRgbFunctions() {
    #expect(ColorComponents(css: "rgb(255, 0, 0)") == ColorComponents(red: 1, green: 0, blue: 0, alpha: 1))
    #expect(ColorComponents(css: "rgba(0, 0, 255, 0.5)")?.alpha == 0.5)
    #expect(ColorComponents(css: "rgb(14, 14, 14)")?.green == 14.0 / 255.0)
}

@Test func parsesColorSrgbFunction() throws {
    // What the generator emits for tokens the browser resolves out of
    // color-mix(): components are already 0-1, not 0-255.
    let color = try #require(ColorComponents(css: "color(srgb 0.831373 0.662745 0.309804 / 0.14)"))
    #expect(abs(color.red - 0.831373) < 0.0001)
    #expect(abs(color.alpha - 0.14) < 0.0001)
    let opaque = try #require(ColorComponents(css: "color(srgb 0 0.5 1)"))
    #expect(opaque.alpha == 1)
}

@Test func rejectsUnparseableValues() {
    #expect(ColorComponents(css: "12px") == nil)
    #expect(ColorComponents(css: "inset 0 1px 0 rgba(255, 255, 255, .9)") == nil)
}

@Test func themeCarriesBothTonesWithMatchingKeys() {
    #expect(Theme.dark.tokens.count > 100)
    #expect(Set(Theme.dark.tokens.keys) == Set(Theme.light.tokens.keys))
}

@Test func nonColourTokensKeepTheirDeclaredValues() throws {
    // Probing every token as a colour used to record the *inherited* colour for
    // durations, radii, and font stacks, because an invalid `color` declaration
    // inherits rather than keeping its previous value.
    #expect(Theme.dark.raw("--ui-radius")?.hasSuffix("px") == true)
    #expect(Theme.dark.raw("--mo-base")?.hasSuffix("s") == true)
    #expect(Theme.dark.raw("--ui-font-sans")?.contains("sans-serif") == true)
    // And they are not colours, so asking for one returns nothing.
    #expect(Theme.dark.color("--ui-radius") == nil)
    #expect(Theme.dark.color("--ui-font-sans") == nil)

    // Colours still resolve, including ones written as color-mix().
    #expect(Theme.dark.color("--el-0") != nil)
    #expect(Theme.dark.color("--accent-wash") != nil)
}

@Test func themeTokensDifferBetweenTones() throws {
    // If these matched, the generator read the same tone twice and the light
    // theme would silently ship as dark.
    #expect(Theme.dark.raw("--el-0") != Theme.light.raw("--el-0"))
    let darkBackground = try #require(Theme.dark.color("--el-0"))
    let lightBackground = try #require(Theme.light.color("--el-0"))
    #expect(darkBackground.red < 0.2)
    #expect(lightBackground.red > 0.8)
}

@Test func themeCarriesTheApprovedDesktopPalette() throws {
    // The phone reads generated tokens, so the way it drifts from the desktop
    // is someone changing the CSS and not running `make ios-theme`. These are
    // the values the owner approved for the desktop.
    func expect(_ palette: Palette, _ token: String, _ css: String) throws {
        let actual = try #require(palette.color(token), "\(token) is missing")
        let wanted = try #require(ColorComponents(css: css))
        #expect(abs(actual.red - wanted.red) < 0.002, "\(token)")
        #expect(abs(actual.green - wanted.green) < 0.002, "\(token)")
        #expect(abs(actual.blue - wanted.blue) < 0.002, "\(token)")
        #expect(abs(actual.alpha - wanted.alpha) < 0.002, "\(token)")
    }
    let dark = [
        "--el-0": "#0f0f11", "--el-1": "#161618", "--el-2": "#1c1c1f",
        "--el-3": "#232327", "--el-4": "#2a2a2f", "--el-code": "#141416",
        "--fg-heading": "#ededef", "--fg-body": "#c9c9ce",
        "--fg-label": "#9d9da6", "--fg-faint": "#70707a",
        "--edge-hairline": "rgba(255, 255, 255, 0.08)",
        "--edge-hairline-strong": "rgba(255, 255, 255, 0.14)",
        "--status-success": "#5fb98a", "--status-warning": "#d9a441",
        "--status-error": "#e5676b", "--lc-accent": "#cdb88f", "--lc-accent-fg": "#0b1020",
    ]
    for (token, css) in dark { try expect(Theme.dark, token, css) }
    let light = [
        "--el-0": "#f3f3f5", "--el-2": "#ffffff", "--fg-heading": "#17171c",
        "--fg-body": "#3d3d45", "--fg-label": "#67676f",
        "--lc-accent": "#7d6638", "--lc-accent-fg": "#ffffff",
    ]
    for (token, css) in light { try expect(Theme.light, token, css) }

    let radii = ["--r-xs": "4px", "--r-sm": "6px", "--r-md": "8px", "--r-lg": "12px", "--r-pill": "999px"]
    for (token, value) in radii { #expect(Theme.dark.raw(token) == value) }
}
