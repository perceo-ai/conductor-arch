import Foundation

/// What needs you, across every workspace, as the daemon ranks it.
@MainActor
@Observable
public final class AttentionStore {
    /// Nil until a list has been read.
    public private(set) var queue: AttentionQueue?
    /// Set when the last fetch failed. A failed fetch is not an empty queue.
    public private(set) var loadError: String?

    private let session: DaemonSession

    public init(session: DaemonSession) { self.session = session }

    /// Shows the list kept from last time until a current one arrives.
    public func prime() async {
        guard case .attention(let kept)? = await session.cached(.attention), queue == nil else { return }
        queue = kept
    }

    public func refresh() async {
        do {
            let response = try await session.request(ListAttentionRequest(), keep: .attention)
            guard !Task.isCancelled else { return }
            guard case .attention(let fetched) = response else {
                loadError = UserFacingMessage.unexpectedResponse
                return
            }
            queue = fetched
            loadError = nil
        } catch {
            guard !Task.isCancelled else { return }
            loadError = UserFacingMessage.describing(error)
        }
    }

    /// Reloads once per connection, never per daemon event. `connectedEvents()`
    /// returns only once the session is connected, so each pass is exactly one
    /// connection; the events are drained and discarded. The first load goes
    /// through the same loop, so a connection dropped during it is retried.
    public func observeConnections() async {
        while !Task.isCancelled {
            guard let subscription = await session.connectedEvents() else { return }
            await refresh()
            for await _ in subscription.events {}
        }
    }
}
