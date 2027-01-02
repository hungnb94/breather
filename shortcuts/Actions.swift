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

struct PostponeBreak: AppIntent {
    static let title: LocalizedStringResource = "Postpone Break"
    static let description: IntentDescription? = "Postpones the break on screen, or else the next one."

    @Parameter(title: "Minutes", default: 5)
    var minutes: Int

    func perform() async throws -> some IntentResult {
        try await Request.postpone(minutes: minutes).carryOut()
        return .result()
    }
}

struct SkipBreak: AppIntent {
    static let title: LocalizedStringResource = "Skip Break"
    static let description: IntentDescription? = "Skips the break on screen."

    func perform() async throws -> some IntentResult {
        try await Request.skip.carryOut()
        return .result()
    }
}

struct PauseBreaks: AppIntent {
    static let title: LocalizedStringResource = "Pause Breaks"
    static let description: IntentDescription? = "Stops the countdown of one break or of all breaks."

    @Parameter(title: "Break", description: "Leave it empty for all breaks.")
    var target: BreakEntity?

    @Parameter(title: "Minutes", description: "Leave it empty to pause until you resume.")
    var minutes: Int?

    func perform() async throws -> some IntentResult {
        try await Request.pause(target, minutes: minutes).carryOut()
        return .result()
    }
}

struct ResumeBreaks: AppIntent {
    static let title: LocalizedStringResource = "Resume Breaks"
    static let description: IntentDescription? = "Ends the pause of one break or of all breaks."

    @Parameter(title: "Break", description: "Leave it empty for all breaks.")
    var target: BreakEntity?

    func perform() async throws -> some IntentResult {
        try await Request.resume(target).carryOut()
        return .result()
    }
}

struct ResetBreaks: AppIntent {
    static let title: LocalizedStringResource = "Reset Breaks"
    static let description: IntentDescription? = "Counts one break or all breaks again from now."

    @Parameter(title: "Break", description: "Leave it empty for all breaks.")
    var target: BreakEntity?

    func perform() async throws -> some IntentResult {
        try await Request.reset(target).carryOut()
        return .result()
    }
}

struct SetBreakDue: AppIntent {
    static let title: LocalizedStringResource = "Set When Break Is Due"
    static let description: IntentDescription? = "Makes a break due after some minutes from now."

    @Parameter(title: "Break")
    var target: BreakEntity

    @Parameter(title: "Minutes")
    var minutes: Int

    func perform() async throws -> some IntentResult {
        try await Request.due(target, minutes: minutes).carryOut()
        return .result()
    }
}

struct GetBreakStatus: AppIntent {
    static let title: LocalizedStringResource = "Get Break Status"
    static let description: IntentDescription? = "Tells whether a break is switched on, paused or on screen, and when it is due."

    @Parameter(title: "Break")
    var target: BreakEntity

    func perform() async throws -> some IntentResult & ReturnsValue<BreakStatus> {
        .result(value: try await target.status())
    }
}
