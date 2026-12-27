import ArchcarKit
import SwiftUI

/// Lines of code that scroll both ways, starting at the top left.
///
/// A two-axis `ScrollView` centres content smaller than itself, so a short
/// diff or a fresh shell's one line floated in the middle of the screen. The
/// lines are given at least the viewport's size, which leaves nothing to
/// centre, and the width of the longest line, so none of them wraps.
struct CodeScroll<Lines: View>: View {
    /// The longest line, in characters; see `CodeColumns`.
    let columns: Int
    /// The width of one character of the lines' font.
    let characterWidth: CGFloat
    /// Builds the lines, given the width each is to fill.
    @ViewBuilder let lines: (_ width: CGFloat) -> Lines

    /// Room around the text.
    static var inset: CGFloat { 8 }

    var body: some View {
        GeometryReader { viewport in
            let width = max(
                viewport.size.width, (CGFloat(columns) * characterWidth).rounded(.up) + 2 * Self.inset + 1)
            ScrollView([.vertical, .horizontal]) {
                LazyVStack(alignment: .leading, spacing: 0) { lines(width) }
                    .padding(.vertical, Self.inset)
                    .frame(width: width, alignment: .topLeading)
                    .frame(minHeight: viewport.size.height, alignment: .topLeading)
            }
            .defaultScrollAnchor(.topLeading)
        }
    }
}
