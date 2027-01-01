import AppIntents

struct FocusFilter: SetFocusFilterIntent {
    static let title: LocalizedStringResource = "Breather"
    static let description: IntentDescription? = "Meets the Focus condition in the rules of Breather."

    @Parameter(title: "Apply the rules for a Focus", default: true)
    var active: Bool

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "Rules for a Focus", subtitle: active ? "On" : "Off")
    }

    func perform() async throws -> some IntentResult {
        try await FocusFilter.report()
        return .result()
    }

    /// macOS also runs the filter when the Focus goes off, with the parameters
    /// at their defaults, so the current filter is read instead.
    static func report() async throws {
        let filter = try? await current
        try await Request.focus(active: filter?.active ?? false).carryOut()
    }
}
