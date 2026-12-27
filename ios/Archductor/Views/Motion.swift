import ArchcarKit
import SwiftUI
import UIKit

/// How the app moves.
///
/// State changes at once and only its drawing catches up, so a tap during a
/// transition lands on what is coming, and turns the transition round. With
/// Reduce Motion on, nothing travels: what would slide fades instead.
@MainActor
enum Motion {
    static var reduced: Bool { UIAccessibility.isReduceMotionEnabled }

    /// One page giving way to another.
    static let page = Animation.snappy(duration: Theme.Motion.base)
    /// A smaller change in place: a section, a tab, a row.
    static let change = Animation.easeOut(duration: Theme.Motion.fast)
    /// Anything that moves or resizes, for which a fade is no substitute.
    static var travel: Animation? { reduced ? nil : page }
}

extension View {
    /// Fades in what `page` now names. What was there goes at once: two pages
    /// drawn through each other read as neither.
    func fadesIn(on page: some Equatable) -> some View {
        keyframeAnimator(initialValue: 1.0, trigger: page) { view, opacity in
            view.opacity(opacity)
        } keyframes: { _ in
            MoveKeyframe(0)
            LinearKeyframe(1, duration: Theme.Motion.fast, timingCurve: .easeOut)
        }
    }

    /// Comes and goes over an edge of the screen.
    func slides(from edge: Edge) -> some View { modifier(EdgeSlide(edge: edge)) }

    /// `shown`, arriving with a short move from the side it belongs on.
    func shown(_ shown: Bool, from edge: HorizontalEdge) -> some View {
        modifier(ShortSlide(shown: shown, edge: edge))
    }

    /// Animates rows as they come, go and change places. A list that was empty
    /// just appears: filling it is loading, not a change to follow.
    func rowsMove<IDs: Equatable & Collection>(_ ids: IDs) -> some View { modifier(MovingRows(ids: ids)) }
}

private struct EdgeSlide: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduced
    let edge: Edge

    func body(content: Content) -> some View {
        content.transition(reduced ? .opacity : .move(edge: edge))
    }
}

private struct ShortSlide: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduced
    let shown: Bool
    let edge: HorizontalEdge

    func body(content: Content) -> some View {
        content
            .offset(x: shown || reduced ? 0 : (edge == .leading ? -1 : 1) * ShellMetrics.sectionHeader)
            .shown(shown)
    }
}

private struct MovingRows<IDs: Equatable & Collection>: ViewModifier {
    @Environment(\.accessibilityReduceMotion) private var reduced
    let ids: IDs
    @State private var filled: Bool

    init(ids: IDs) {
        self.ids = ids
        _filled = State(initialValue: !ids.isEmpty)
    }

    func body(content: Content) -> some View {
        content
            .animation(reduced || !filled ? nil : Motion.page, value: ids)
            .onChange(of: ids) { _, ids in filled = !ids.isEmpty }
    }
}

/// What marks the selected one of a row of tabs. It travels from the last one
/// to the next.
struct SelectionMark<Mark: View>: View {
    @Environment(\.accessibilityReduceMotion) private var reduced
    let namespace: Namespace.ID
    @ViewBuilder let mark: Mark

    var body: some View {
        if reduced {
            mark
        } else {
            mark.matchedGeometryEffect(id: "selection", in: namespace)
        }
    }
}
