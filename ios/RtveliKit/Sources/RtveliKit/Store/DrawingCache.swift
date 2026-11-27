import Foundation

/// Drawings from the server (diagrams and maths), by what was asked, up to so many bytes: the
/// least recently used go first. A failure is kept too, so it isn't asked again.
struct DrawingCache {
    private var kept: [RenderRequest: (drawing: Drawing?, cost: Int, used: Int)] = [:]
    private var clock = 0
    private(set) var bytes = 0
    let limit: Int

    init(bytes limit: Int = 16 << 20) {
        self.limit = limit
    }

    subscript(request: RenderRequest) -> Drawing?? {
        mutating get {
            guard let entry = kept[request] else { return nil }
            clock += 1
            kept[request]?.used = clock
            return .some(entry.drawing)
        }
        set {
            if let old = kept.removeValue(forKey: request) { bytes -= old.cost }
            guard let drawing = newValue else { return }
            let cost = (drawing?.png.count ?? 0) + request.source.utf8.count + 64
            clock += 1
            kept[request] = (drawing, cost, clock)
            bytes += cost
            while bytes > limit, kept.count > 1, let oldest = kept.min(by: { $0.value.used < $1.value.used }) {
                kept[oldest.key] = nil
                bytes -= oldest.value.cost
            }
        }
    }

    var count: Int { kept.count }

    mutating func removeAll() {
        kept = [:]
        bytes = 0
    }
}
