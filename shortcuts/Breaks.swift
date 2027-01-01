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
