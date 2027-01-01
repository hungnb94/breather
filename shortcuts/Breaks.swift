import AppIntents

struct BreakEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Break")
    static let defaultQuery = BreakQuery()

    let id: Int
    let name: String

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: .verbatim(name))
    }
}

struct BreakQuery: EntityQuery {
    func entities(for ids: [Int]) async throws -> [BreakEntity] {
        let breaks = try await BreakEntity.all()
        return ids.map { id in breaks.first { $0.id == id } ?? .gone(id) }
    }

    func suggestedEntities() async throws -> [BreakEntity] {
        try await BreakEntity.all()
    }
}

struct BreakStatus: TransientAppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Break Status")

    @Property(title: "Name")
    var name: String
    @Property(title: "Switched On")
    var enabled: Bool
    @Property(title: "Paused")
    var paused: Bool
    @Property(title: "On Screen")
    var shown: Bool
    @Property(title: "Due")
    var due: Date?

    init() {
        name = String()
        enabled = false
        paused = false
        shown = false
    }

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: .verbatim(name))
    }
}
