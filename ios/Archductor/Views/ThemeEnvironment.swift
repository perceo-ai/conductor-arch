import ArchcarKit
import SwiftUI

/// Bridges the generated desktop tokens into SwiftUI.
extension Color {
    init(components: ColorComponents) {
        self.init(
            .sRGB, red: components.red, green: components.green,
            blue: components.blue, opacity: components.alpha)
    }
}

/// Makes the palette available to views without threading it through every
/// initialiser.
struct PaletteKey: EnvironmentKey {
    static let defaultValue = Theme.dark
}

extension EnvironmentValues {
    var palette: Palette {
        get { self[PaletteKey.self] }
        set { self[PaletteKey.self] = newValue }
    }
}
