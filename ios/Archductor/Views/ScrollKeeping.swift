import ArchcarKit
import SwiftUI
import UIKit

// SwiftUI forgets where a scroll view was as soon as the view goes away, and
// on iOS 17 offers no exact way to put one back. These read and set the
// offset of the UIKit scroll view underneath.

/// An invisible view that reports the scroll view it is in or over.
private final class ScrollProbe: UIView {
    /// Nil when it is leaving the screen.
    var found: ((UIScrollView?) -> Void)?

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        isAccessibilityElement = false
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not used") }

    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        if newWindow == nil { found?(nil) }
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        guard window != nil else { return }
        // Its neighbours are put in place in the same pass, some after it.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.window != nil, let scroll = self.scrollView else { return }
            self.found?(scroll)
        }
    }

    /// The scroll view it sits in, or else the one behind which it was put.
    private var scrollView: UIScrollView? {
        var ancestor = superview
        while let view = ancestor {
            if let scroll = view as? UIScrollView { return scroll }
            if let scroll = Self.covering(convert(bounds, to: nil), in: view) { return scroll }
            ancestor = view.superview
        }
        return nil
    }

    private static func covering(_ area: CGRect, in view: UIView) -> UIScrollView? {
        for child in view.subviews {
            if let scroll = child as? UIScrollView {
                let shared = scroll.convert(scroll.bounds, to: nil).intersection(area)
                if shared.width * shared.height > 0.8 * area.width * area.height { return scroll }
            } else if let scroll = covering(area, in: child) {
                return scroll
            }
        }
        return nil
    }
}

// MARK: - Lists and pages

extension View {
    /// Puts a scroll view back where it was left, by name, and remembers
    /// where it is left next.
    func keepsScroll(_ name: String, in memory: ScrollMemory) -> some View {
        background(KeptScroll(name: name, memory: memory).id(name))
    }
}

private struct KeptScroll: UIViewRepresentable {
    let name: String
    let memory: ScrollMemory

    func makeCoordinator() -> OffsetKeeper { OffsetKeeper(name: name, memory: memory) }

    func makeUIView(context: Context) -> ScrollProbe {
        let probe = ScrollProbe()
        let keeper = context.coordinator
        probe.found = { keeper.watch($0) }
        return probe
    }

    func updateUIView(_ probe: ScrollProbe, context: Context) {}
}

@MainActor
private final class OffsetKeeper {
    private let name: String
    private let memory: ScrollMemory
    private var watching: [NSKeyValueObservation] = []
    /// Where to go back to, until the content is long enough to go there.
    private var wanted: CGPoint?

    init(name: String, memory: ScrollMemory) {
        self.name = name
        self.memory = memory
    }

    func watch(_ scroll: UIScrollView?) {
        watching = []
        guard let scroll else { return }
        wanted = memory[name]
        watching = [
            scroll.observe(\.contentOffset) { [weak self] scroll, _ in
                MainActor.assumeIsolated { self?.moved(scroll) }
            },
            scroll.observe(\.contentSize) { [weak self] scroll, _ in
                MainActor.assumeIsolated { self?.putBack(scroll) }
            },
        ]
        putBack(scroll)
    }

    private func moved(_ scroll: UIScrollView) {
        // A finger on it outranks where it used to be.
        if scroll.isTracking { wanted = nil }
        guard wanted == nil, scroll.window != nil else { return }
        let inset = scroll.adjustedContentInset
        memory[name] = CGPoint(
            x: max(0, scroll.contentOffset.x + inset.left), y: max(0, scroll.contentOffset.y + inset.top))
    }

    private func putBack(_ scroll: UIScrollView) {
        guard let wanted, !scroll.isTracking else { return }
        let inset = scroll.adjustedContentInset
        let reach = CGPoint(
            x: scroll.contentSize.width + inset.left + inset.right - scroll.bounds.width,
            y: scroll.contentSize.height + inset.top + inset.bottom - scroll.bounds.height)
        guard scroll.bounds.height > 0, reach.x >= wanted.x - 1, reach.y >= wanted.y - 1 else { return }
        self.wanted = nil
        scroll.setContentOffset(CGPoint(x: wanted.x - inset.left, y: wanted.y - inset.top), animated: false)
    }
}

// MARK: - Transcripts

/// Remembers which message was at the top of a transcript and puts it back
/// there. An offset would not do: the messages above are only estimated until
/// they are drawn, and more may have arrived.
@MainActor
final class TranscriptKeeper {
    private let place: ChatPlace
    private weak var scroll: UIScrollView?
    private var watching: NSKeyValueObservation?
    private let rows = NSMapTable<NSString, UIView>.strongToWeakObjects()
    private var settling: Task<Void, Never>?
    /// The app is scrolling by itself until then, which is not someone moving.
    private var ownScrollEnds = ContinuousClock.now

    /// How close to the end still counts as reading the end.
    private static let tailSlack: CGFloat = 60

    init(place: ChatPlace) { self.place = place }

    func watch(_ scroll: UIScrollView?) {
        self.scroll = scroll
        watching = scroll?.observe(\.contentOffset) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.moved() }
        }
    }

    func drew(_ row: UIView, for item: String) { rows.setObject(row, forKey: item as NSString) }

    private func moved() {
        guard let scroll, scroll.window != nil else { return }
        if scroll.isTracking {
            settling?.cancel()
            settling = nil
        } else if settling != nil || ContinuousClock.now < ownScrollEnds {
            return
        }
        guard let below, below > Self.tailSlack else {
            place.anchor = nil
            return
        }
        var topmost: ChatPlace.Anchor?
        for case let item as NSString in rows.keyEnumerator() {
            guard let row = rows.object(forKey: item), row.window != nil else { continue }
            let frame = row.convert(row.bounds, to: scroll)
            let offset = frame.minY - top(of: scroll)
            guard frame.height + offset > 0, offset < topmost?.offset ?? .infinity else { continue }
            topmost = ChatPlace.Anchor(item: item as String, offset: offset)
        }
        if let topmost { place.anchor = topmost }
    }

    private func top(of scroll: UIScrollView) -> CGFloat {
        scroll.contentOffset.y + scroll.adjustedContentInset.top
    }

    /// How much of the transcript is below the screen.
    private var below: CGFloat? {
        guard let scroll, scroll.bounds.height > 0 else { return nil }
        return scroll.contentSize.height + scroll.adjustedContentInset.bottom
            - scroll.contentOffset.y - scroll.bounds.height
    }

    /// Goes to the end, as when a message arrives while reading it.
    func follow(_ scrollToTail: () -> Void) {
        place.anchor = nil
        ownScrollEnds = .now + .milliseconds(400)
        scrollToTail()
    }

    /// Goes back to where this chat was left. A long transcript takes a few
    /// passes: each one draws rows whose heights were guesses until then.
    func putBack(items: [ProjectionItem], scrollTo: @escaping @MainActor (String?) -> Void) {
        settling?.cancel()
        if let anchor = place.anchor, !items.contains(where: { $0.id == anchor.item }) { place.anchor = nil }
        let anchor = place.anchor
        scrollTo(anchor?.item)
        settling = Task { [weak self] in
            var calm = 0
            for _ in 0..<30 where calm < 3 {
                try? await Task.sleep(for: .milliseconds(16))
                guard !Task.isCancelled, let self else { return }
                if self.isThere(anchor, scrollTo: scrollTo) { calm += 1 } else { calm = 0 }
            }
            guard !Task.isCancelled else { return }
            self?.settling = nil
        }
    }

    private func isThere(_ anchor: ChatPlace.Anchor?, scrollTo: (String?) -> Void) -> Bool {
        guard let scroll, scroll.bounds.height > 0 else { return false }
        guard let anchor else {
            if let below, below > 1 {
                scrollTo(nil)
                return false
            }
            return true
        }
        guard let row = rows.object(forKey: anchor.item as NSString), row.window != nil else {
            scrollTo(anchor.item)
            return false
        }
        let off = row.convert(row.bounds, to: scroll).minY - top(of: scroll) - anchor.offset
        guard abs(off) > 0.5 else { return true }
        scroll.contentOffset.y += off
        return false
    }
}

/// Lets the keeper find a row's place on screen.
struct TranscriptRowMarker: UIViewRepresentable {
    let item: String
    let keeper: TranscriptKeeper

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: UIView, context: Context) { keeper.drew(view, for: item) }
}

/// Lets the keeper find the transcript's scroll view.
struct TranscriptProbe: UIViewRepresentable {
    let keeper: TranscriptKeeper

    func makeUIView(context: Context) -> UIView {
        let probe = ScrollProbe()
        probe.found = { [keeper] in keeper.watch($0) }
        return probe
    }

    func updateUIView(_ view: UIView, context: Context) {}
}

// MARK: - Waiting

/// A spinner that only appears once there has been something to wait for.
struct PatientSpinner: View {
    @Environment(\.palette) private var palette
    @State private var waited = false

    var body: some View {
        ProgressView()
            .tint(palette.textMuted)
            .opacity(waited ? 1 : 0)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task {
                try? await Task.sleep(for: .milliseconds(300))
                waited = true
            }
    }
}

private struct SettlingKey: EnvironmentKey { static let defaultValue = false }

extension EnvironmentValues {
    /// The app has just opened or come back and is still connecting, which is
    /// not worth a "not connected" banner unless it goes on.
    var settling: Bool {
        get { self[SettlingKey.self] }
        set { self[SettlingKey.self] = newValue }
    }
}
