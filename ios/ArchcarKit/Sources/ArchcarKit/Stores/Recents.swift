/// A dictionary that keeps only the entries used last.
struct Recents<Key: Hashable, Value> {
    private let limit: Int
    private var values: [Key: Value] = [:]
    /// Least recently used first.
    private var order: [Key] = []

    init(limit: Int) { self.limit = limit }

    var keys: [Key] { order }

    /// Reads without counting as a use, so it is safe while drawing.
    subscript(key: Key) -> Value? { values[key] }

    mutating func use(_ key: Key) {
        guard values[key] != nil, order.last != key else { return }
        order.removeAll { $0 == key }
        order.append(key)
    }

    mutating func set(_ value: Value, for key: Key) {
        values[key] = value
        order.removeAll { $0 == key }
        order.append(key)
        while order.count > limit { values[order.removeFirst()] = nil }
    }

    mutating func remove(_ key: Key) {
        values[key] = nil
        order.removeAll { $0 == key }
    }
}
