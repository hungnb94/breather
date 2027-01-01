import AppIntents

struct FocusFilter: SetFocusFilterIntent {
    static let title: LocalizedStringResource = "Breather"
    static let description: IntentDescription? = "When switched on, meets the Focus condition in the rules of Breather."

    @Parameter(title: "Apply the rules for a Focus", default: false)
    var active: Bool

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "Rules for a Focus", subtitle: active ? "On" : "Off")
    }

    func perform() async throws -> some IntentResult {
        try await FocusFilter.report()
        return .result()
    }

    /// Without a filter that is on, macOS gives the defaults rather than an
    /// error, when a Focus goes off as well as when none was ever set up. So
    /// the default of `active` has to mean off.
    static func report() async throws {
        let filter = try? await current
        try await Request.focus(active: filter?.active ?? false).carryOut()
    }
}
