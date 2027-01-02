import AppIntents

/// A request as `breather-core/src/ask.rs` reads it.
struct Request: Encodable {
    private let ask: String
    private var id: Int?
    private var minutes: Int?
    private var active: Bool?

    static let breaks = Request(ask: "breaks")
    static let skip = Request(ask: "skip")

    static func start(_ target: BreakEntity?) -> Request {
        Request(ask: "start", id: target?.id)
    }

    static func status(_ target: BreakEntity) -> Request {
        Request(ask: "status", id: target.id)
    }

    static func postpone(minutes: Int) -> Request {
        Request(ask: "postpone", minutes: minutes)
    }

    static func pause(_ target: BreakEntity?, minutes: Int?) -> Request {
        Request(ask: "pause", id: target?.id, minutes: minutes)
    }

    static func resume(_ target: BreakEntity?) -> Request {
        Request(ask: "resume", id: target?.id)
    }

    static func reset(_ target: BreakEntity?) -> Request {
        Request(ask: "reset", id: target?.id)
    }

    static func due(_ target: BreakEntity, minutes: Int) -> Request {
        Request(ask: "due_in", id: target.id, minutes: minutes)
    }

    static func focus(active: Bool) -> Request {
        Request(ask: "focus", active: active)
    }

    func carryOut() async throws {
        _ = try await send(self)
    }
}

private struct Reply: Decodable {
    struct Break: Decodable {
        let id: Int
        let name: String
    }

    let reason: String?
    let breaks: [Break]?

    let name: String?
    let enabled: Bool?
    let paused: Bool?
    let shown: Bool?
    /// Seconds since 1970.
    let due: Double?
}

/// Says why nothing was done, in the language of the app.
struct Refusal: Error, CustomLocalizedStringResourceConvertible {
    let reason: String

    var localizedStringResource: LocalizedStringResource { .verbatim(reason) }
}

extension LocalizedStringResource {
    /// Not looked up in the tables, where a name could be found as a key.
    static func verbatim(_ text: String) -> Self { "\(text)" }
}

extension BreakEntity {
    static func all() async throws -> [BreakEntity] {
        let reply = try await send(.breaks)
        return (reply.breaks ?? []).map { BreakEntity(id: $0.id, name: $0.name) }
    }

    func status() async throws -> BreakStatus {
        let reply = try await send(.status(self))
        let status = BreakStatus()
        status.name = reply.name ?? name
        status.enabled = reply.enabled ?? false
        status.paused = reply.paused ?? false
        status.shown = reply.shown ?? false
        status.due = reply.due.map(Date.init(timeIntervalSince1970:))
        return status
    }

    /// Keeps a shortcut for a deleted break running, so that Breather can say
    /// that the break is gone.
    static func gone(_ id: Int) -> BreakEntity {
        BreakEntity(id: id, name: "#\(id)")
    }
}

/// Tells the app whether its filter is on, which macOS does not do for a Focus
/// that was on before the app started.
@_cdecl("breather_report_focus")
func reportFocus() {
    Task { try? await FocusFilter.report() }
}

private func send(_ request: Request) async throws -> Reply {
    let answer = await answer(to: try JSONEncoder().encode(request))
    let reply = try JSONDecoder().decode(Reply.self, from: answer)
    if let reason = reply.reason {
        throw Refusal(reason: reason)
    }
    return reply
}

private final class Waiting {
    let continuation: CheckedContinuation<Data, Never>

    init(_ continuation: CheckedContinuation<Data, Never>) {
        self.continuation = continuation
    }
}

@MainActor
private func answer(to request: Data) async -> Data {
    await withCheckedContinuation { continuation in
        let context = Unmanaged.passRetained(Waiting(continuation)).toOpaque()
        request.withUnsafeBytes { bytes in
            breather_ask(bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count, context) { context, bytes, length in
                guard let context else { return }
                let waiting = Unmanaged<Waiting>.fromOpaque(context).takeRetainedValue()
                waiting.continuation.resume(returning: Data(bytes: bytes, count: length))
            }
        }
    }
}
