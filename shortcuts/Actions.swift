import AppIntents

struct StartBreak: AppIntent {
    static let title: LocalizedStringResource = "Start Break"
    static let description: IntentDescription? = "Starts a break now."

    @Parameter(title: "Break", description: "Leave it empty for the next break.")
    var target: BreakEntity?

    func perform() async throws -> some IntentResult {
        try await Request.start(target).carryOut()
        return .result()
    }
}
