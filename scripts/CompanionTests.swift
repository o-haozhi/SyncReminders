// CLI fixtures for scripts/test_companion.py. No devices, credentials or network.
import Foundation

protocol ObservableObject {}
@propertyWrapper struct Published<Value> { var wrappedValue: Value }
enum KeychainError: Error { case invalidRecord }

@MainActor
final class KeychainService {
    static let shared = KeychainService()
    var data = Data()
    var failSaves = false
    func loadPairings() throws -> (pairings: [PairingConfig], migrationPending: Bool) {
        let record = try PairingCollection.read(data)
        return (record.pairings, false)
    }
    func savePairings(_ configs: [PairingConfig]) throws {
        if failSaves { throw KeychainError.invalidRecord }
        let record = PairingCollection(configs)
        _ = try record.validated()
        data = try JSONEncoder().encode(record)
    }
}

// Minimal EventKit surface for the production ReminderWriteback. The tests
// exercise title changes and draft creations without contacting the phone.
struct EKAlarm {
    enum Proximity { case none }
    let absoluteDate: Date?
    let structuredLocation: String? = nil
    let proximity = Proximity.none
    let relativeOffset = 0
}
struct TestCalendar {
    var calendarIdentifier = "a"
    let allowsContentModifications = true
}
final class EKReminder {
    init(eventStore: EKEventStore? = nil) {}
    var creationDate: Date? = Date(timeIntervalSinceReferenceDate: 1)
    var lastModifiedDate: Date? = Date(timeIntervalSinceReferenceDate: 2)
    let calendarItemIdentifier = UUID().uuidString
    var calendar: TestCalendar! = TestCalendar()
    var priority = 0
    var notes: String?
    var title: String? = "Original"
    var startDateComponents: DateComponents?
    var dueDateComponents: DateComponents?
    var alarms: [EKAlarm]?
    var isCompleted = false
    var hasRecurrenceRules = false
    func addAlarm(_ alarm: EKAlarm) { fatalError("Unexpected alarm") }
    func removeAlarm(_ alarm: EKAlarm) { fatalError("Unexpected alarm") }
}
final class EKEventStore {
    enum Entity { case reminder }
    enum Access { case fullAccess, authorized }
    static func authorizationStatus(for entity: Entity) -> Access { .fullAccess }
    static let item = EKReminder()
    static var saves = 0
    static var padSavedTitle = false
    static var created: [String: EKReminder] = [:]
    static var loseReadback = false
    func calendars(for entity: Entity) -> [TestCalendar] { [TestCalendar(), TestCalendar(calendarIdentifier: "b")] }
    static var actionFixture = false
    static var removals = 0
    func remove(_ item: EKReminder, commit: Bool) throws {
        precondition(commit && Self.actionFixture)
        Self.removals += 1
        Self.created[item.calendarItemIdentifier] = nil
    }
    func calendarItem(withIdentifier id: String) -> AnyObject? {
        id == "same-id" ? Self.item : (Self.loseReadback ? nil : Self.created[id])
    }
    func save(_ item: EKReminder, commit: Bool) throws {
        precondition(commit)
        Self.saves += 1
        if item !== Self.item { Self.created[item.calendarItemIdentifier] = item }
        if Self.padSavedTitle, let title = item.title {
            item.title = "\t\(title)\n"
        }
    }
}

@MainActor
final class EventKitService {
    static let shared = EventKitService()
    var status = EventKitAuthStatus.fullAccess
    var lists = [ReminderListInfo(id: "a", title: "School"),
                 ReminderListInfo(id: "b", title: "Home", isWritable: false),
                 ReminderListInfo(id: "other", title: "Home"),
                 ReminderListInfo(id: "private", title: "Private")]
    func currentStatus() async -> EventKitAuthStatus { status }
    func requestAccess() async throws -> Bool { status == .fullAccess }
    func fetchAvailableLists() async -> [ReminderListInfo] { lists }
    func fetchReminders(in name: String, calendarId: String, requireWritable: Bool, fresh: Bool)
        async -> (calendarFound: Bool, isWritable: Bool, items: [ExtractedReminderItem]) {
        precondition(fresh && (calendarId == "a" || calendarId == "b" || calendarId == "original"))
        if EKEventStore.actionFixture {
            let rows = EKEventStore.created.values.filter { $0.calendar.calendarIdentifier == calendarId }
            return (true, true, rows.map { record in
                ExtractedReminderItem(id: record.calendarItemIdentifier, title: "", listName: name,
                    creationDate: record.creationDate, dueDateComponents: nil, isCompleted: false,
                    completionDate: nil, priority: 0, isFlagged: false, notes: "", tags: [], subtaskTitles: [],
                    hasRecurrenceRules: record.hasRecurrenceRules, recurrenceRuleDescription: nil,
                    actionVersion: ReminderAction.version(created: record.creationDate, modified: record.lastModifiedDate))
            })
        }
        let reminder = EKEventStore.item
        let item = ExtractedReminderItem(id: "same-id", title: reminder.title!, listName: name,
            creationDate: nil, dueDateComponents: nil, isCompleted: false, completionDate: nil,
            priority: reminder.priority, isFlagged: false, notes: reminder.notes ?? "", tags: [], subtaskTitles: [],
            hasRecurrenceRules: reminder.hasRecurrenceRules, recurrenceRuleDescription: nil, actionVersion: "1:2")
        let created = EKEventStore.created.values.map { record in
            ExtractedReminderItem(id: record.calendarItemIdentifier, title: record.title!, listName: name,
                creationDate: nil, dueDateComponents: record.dueDateComponents,
                isCompleted: record.isCompleted, completionDate: nil, priority: 0, isFlagged: false,
                notes: "", tags: [], subtaskTitles: [], hasRecurrenceRules: false, recurrenceRuleDescription: nil)
        }
        return (true, calendarId == "a", calendarId == "a" ? [item] + created : [item])
    }
}

@MainActor
final class SchoolworkClient {
    static let shared = SchoolworkClient()
    var calls: [String] = []
    var failure: SchoolworkClientError?
    var pending: ReminderEdits?
    var nextAction: ReminderAction?
    var unmatched: [UUID]?
    var actionUploads: [[UUID: String]] = []
    var nextCreate: ReminderCreate?
    var receivedProofs: [[UUID: String]] = []
    var interrupt = false
    var answer: OperationOutcome?
    var duringReply: (@MainActor () async throws -> Void)?
    var redemptions = 0

    func redeemPairingCode(baseURL: URL, listName: String, code: String, certificate: Data) async throws -> String {
        redemptions += 1
        return String(repeating: "b", count: 64)
    }

    func sendSync(baseURL: URL, pairingToken: String, certificate: Data, listName: String,
                  calendarId: String, twoWay: Bool, items: [ExtractedReminderItem],
                  createResults: [UUID: String] = [:], outcomes: [UUID: OperationOutcome] = [:],
                  fieldReview: Bool = false, requiresFields: Bool = false,
                  actionReview: Bool = false, actionResults: [UUID: String] = [:], beforeUpload: () async throws -> Void)
        async throws -> (summary: SyncResultSummary, edits: [ReminderEdits], confirmed: [UUID], creates: [ReminderCreate], created: [UUID], reviews: Int, action: ReminderAction?, actionConfirmed: [UUID], actionUnmatched: [UUID]) {
        try await beforeUpload()
        let tokenLetter = calendarId == "original" ? "a" : calendarId
        precondition(pairingToken == String(repeating: tokenLetter, count: 64))
        precondition(listName == (tokenLetter == "a" ? "School" : "Home"))
        precondition(calendarId == "a" || !twoWay)
        calls.append(listName)
        if let failure { throw failure }
        if let action = duringReply {
            duringReply = nil
            try await action()
        }
        let summary = SyncResultSummary(ok: true, deliveryId: UUID().uuidString, calendarId: calendarId,
                                        added: 0, updated: 0, unchanged: items.count, deleted: 0)
        precondition(!actionReview || (fieldReview && twoWay))
        if let command = nextAction {
            nextAction = nil
            return (summary, [], [], [], [], 0, command, [], [])
        }
        if !actionResults.isEmpty {
            precondition(actionReview)
            actionUploads.append(actionResults)
            if interrupt { throw SchoolworkClientError.connectionFailed }
            if let unmatched { return (summary, [], [], [], [], 0, nil, [], unmatched) }
            return (summary, [], [], [], [], 0, nil, Array(actionResults.keys), [])
        }
        if let command = nextCreate {
            nextCreate = nil
            return (summary, [], [], [command], [], 0, nil, [], [])
        }
        if !createResults.isEmpty {
            precondition(createResults.values.allSatisfy { id in items.contains { $0.id == id } })
            receivedProofs.append(createResults)
            if interrupt { throw SchoolworkClientError.connectionFailed }
            return (summary, [], [], [], Array(createResults.keys), 0, nil, [], [])
        }
        guard let pending else { return (summary, [], [], [], [], 0, nil, [], []) }
        if outcomes.isEmpty { return (summary, [pending], [], [], [], 0, nil, [], []) }
        let id = pending.pending.title!.opId
        precondition(outcomes.count == 1 && outcomes[id] != nil)
        answer = outcomes[id]
        if interrupt {
            precondition(items.first?.title == "PC")
            throw SchoolworkClientError.connectionFailed
        }
        return (summary, [], answer == .conflict ? [] : [id], [], [], 0, nil, [], [])
    }
}

@main @MainActor
struct CompanionTests {
    static func reject(_ action: () async throws -> Void) async {
        do {
            try await action()
            fatalError("Expected rejection")
        } catch {}
    }

    static func checkFields() async throws {
        let old = try JSONDecoder().decode(SyncTicket.self, from: Data("{}".utf8))
        let ticket = try JSONDecoder().decode(SyncTicket.self, from: Data(#"{"field_capable":true}"#.utf8))
        precondition(!old.permitsFields(review: true, twoWay: true, calendar: "a"))
        precondition(!ticket.permitsFields(review: false, twoWay: true, calendar: "a"))
        precondition(!ticket.permitsFields(review: true, twoWay: false, calendar: "a"))
        precondition(!ticket.permitsFields(review: true, twoWay: true, calendar: nil))
        precondition(ticket.permitsFields(review: true, twoWay: true, calendar: "a"))
        let item = EKEventStore.item
        defer { item.notes = nil; item.priority = 0 }
        func edit(_ notes: String, _ priority: String, baseline: String = "") -> ReminderEdits {
            ReminderEdits(calendarId: "a", externalId: "same-id",
                agreed: .init(title: "Original", dueDate: nil, dueTime: nil, completed: false,
                              notes: baseline, priority: "none"),
                pending: .init(title: nil, deadline: nil, completed: nil,
                               notes: .init(opId: UUID(), value: notes),
                               priority: .init(opId: UUID(), value: priority)))
        }
        let text = "  A\nB\t "
        let command = edit(text, "high")
        try ReminderEdits.validateFields([command], enabled: true)
        await reject { try ReminderEdits.validateFields([command], enabled: false) }
        await reject { try ReminderEdits.validateFields([command, command], enabled: true) }
        let note = command.pending.notes!.opId
        let rank = command.pending.priority!.opId
        await reject { _ = try await ReminderWriteback.apply(command) {} }
        precondition(item.notes == nil && item.priority == 0)
        item.priority = 5
        let partial = try await ReminderWriteback.apply(command, fieldsEnabled: true) {}
        precondition(partial[note] == .applied && partial[rank] == .conflict)
        precondition(item.notes == text && item.priority == 5)
        item.priority = 0
        let retry = try await ReminderWriteback.apply(command, fieldsEnabled: true) {}
        precondition(retry[note] == .alreadyApplied && retry[rank] == .applied && item.priority == 1)
        item.notes = nil
        let reverted = try await ReminderWriteback.apply(command, fieldsEnabled: true) {}
        precondition(reverted[note] == .conflict && item.notes == nil)
        item.notes = text
        item.priority = 0
        let clear = edit("", "low", baseline: text)
        _ = try await ReminderWriteback.apply(clear, fieldsEnabled: true) {}
        precondition(item.notes == nil && item.priority == 9)
        for value in ["a\0b", String(repeating: "é", count: 16385)] {
            let invalid = try await ReminderWriteback.apply(edit(value, "HIGH"), fieldsEnabled: true) {}
            precondition(invalid.count == 2 && invalid.values.allSatisfy { $0 == .unavailable })
        }
        // A retry must not substitute a conventional low for an unverified raw priority.
        item.priority = 7
        let raw = edit("", "low")
        let refused = try await ReminderWriteback.apply(raw, fieldsEnabled: true) {}
        precondition(refused[raw.pending.priority!.opId] == .conflict && item.priority == 7)
        item.priority = 0
        var checks = 0
        await reject {
            _ = try await ReminderWriteback.apply(edit(text, "medium"), fieldsEnabled: true) {
                checks += 1
                if checks == 2 { throw CancellationError() }
            }
        }
        precondition(item.notes == text && item.priority == 0)
    }

    static func checkTitleWriteback() async throws {
        let item = EKEventStore.item
        let original = item.title
        let count = EKEventStore.saves
        let id = UUID()
        defer {
            item.title = original
            EKEventStore.padSavedTitle = false
            ReminderWriteback.forgetConfirmed([id])
        }
        let edit = ReminderEdits(calendarId: "a", externalId: "same-id",
            agreed: .init(title: "Study  math", dueDate: nil, dueTime: nil, completed: false),
            pending: .init(title: .init(opId: id, value: "Study  physics"), deadline: nil, completed: nil))

        // A real change inside the title must survive even before any attempt marker exists.
        item.title = " Study math "
        let conflict = try await ReminderWriteback.apply(edit, checkConsent: {})
        precondition(conflict[id] == .conflict && EKEventStore.saves == count && item.title == " Study math ")

        item.title = "\u{a0}Study  math \r\n"
        EKEventStore.padSavedTitle = true
        let saved = try await ReminderWriteback.apply(edit, checkConsent: {})
        EKEventStore.padSavedTitle = false
        precondition(saved[id] == .applied && EKEventStore.saves == count + 1)
        precondition(item.title == "\tStudy  physics\n")

        // Retry before confirmation. Leave the phone's formatting intact.
        let retry = try await ReminderWriteback.apply(edit, checkConsent: {})
        precondition(retry[id] == .alreadyApplied && EKEventStore.saves == count + 1)
        precondition(item.title == "\tStudy  physics\n")
    }

    static func checkActions(_ config: PairingConfig) async throws {
        let previous = EKEventStore.created
        EKEventStore.actionFixture = true
        defer {
            EKEventStore.actionFixture = false
            EKEventStore.created = previous
        }
        let item = EKReminder()
        let spare = EKReminder()
        let version = ReminderAction.version(created: item.creationDate, modified: item.lastModifiedDate)!
        precondition(ReminderAction.version(created: item.creationDate, modified: nil) == nil)
        EKEventStore.created = [item.calendarItemIdentifier: item]
        var target = config
        target.calendarId = "b"
        target.listName = "Home"
        target.pairingToken = String(repeating: "b", count: 64)
        func command(_ kind: String) -> ReminderAction {
            ReminderAction(opId: UUID(), kind: kind, calendarId: "a", externalId: item.calendarItemIdentifier,
                           version: version, destinationCalendarId: kind == "move" ? "b" : nil)
        }
        let last = try await ReminderWriteback.performAction(command("delete"), for: config, destination: nil) {}
        precondition(last == "review")
        EKEventStore.created[spare.calendarItemIdentifier] = spare
        let modified = item.lastModifiedDate
        item.lastModifiedDate = Date(timeIntervalSinceReferenceDate: 3)
        let stale = try await ReminderWriteback.performAction(command("delete"), for: config, destination: nil) {}
        item.lastModifiedDate = modified
        precondition(stale == "review")
        let interrupted = command("delete")
        var checks = 0
        await reject {
            _ = try await ReminderWriteback.performAction(interrupted, for: config, destination: nil) {
                checks += 1
                if checks == 2 { throw KeychainError.invalidRecord }
            }
        }
        let retry = try await ReminderWriteback.performAction(interrupted, for: config, destination: nil) {}
        precondition(retry == "review" && EKEventStore.removals == 0)
        let move = command("move")
        let saves = EKEventStore.saves
        var other = target
        other.port += 1
        let refused = try await ReminderWriteback.performAction(command("move"), for: config, destination: other) {}
        precondition(refused == "review" && EKEventStore.saves == saves)
        let moved = try await ReminderWriteback.performAction(move, for: config, destination: target) {}
        precondition(moved == "moved" && item.calendar.calendarIdentifier == "b")
        let confirmed = try ReminderWriteback.verifiedActionProofs(config, connections: [config, target])
        precondition(confirmed[move.opId] == "moved")
        item.calendar = TestCalendar()
        let changed = try ReminderWriteback.verifiedActionProofs(config, connections: [config, target])
        precondition(changed[move.opId] == "review")
        item.calendar = TestCalendar(calendarIdentifier: "b")
        let restored = try ReminderWriteback.verifiedActionProofs(config, connections: [config, target])
        precondition(restored[move.opId] == "review")
        item.calendar = TestCalendar()
        _ = try await ReminderWriteback.performAction(move, for: config, destination: target) {}
        precondition(EKEventStore.saves == saves + 1)
        let deletion = command("delete")
        let result = try await ReminderWriteback.performAction(deletion, for: config, destination: nil) {}
        let proofs = try ReminderWriteback.actionProofs(config)
        let unrelated = try ReminderWriteback.actionProofs(target)
        precondition(result == "deleted" && proofs[deletion.opId] == result && proofs[move.opId] == "review")
        precondition(unrelated.isEmpty && proofs[interrupted.opId] == "review")
        let removed = try ReminderWriteback.verifiedActionProofs(config, connections: [config, target])
        precondition(removed[deletion.opId] == "deleted")
        EKEventStore.created[item.calendarItemIdentifier] = item
        let reappeared = try ReminderWriteback.verifiedActionProofs(config, connections: [config, target])
        precondition(reappeared[deletion.opId] == "review")
        try ReminderWriteback.acknowledgeActions(Array(proofs.keys), for: config)
        _ = try await ReminderWriteback.performAction(deletion, for: config, destination: nil) {}
        let remaining = try ReminderWriteback.actionProofs(config)
        precondition(remaining.isEmpty && EKEventStore.removals == 1)
    }

    static func checkCreates(_ config: PairingConfig) async throws {
        func draft() -> ReminderCreate {
            ReminderCreate(opId: UUID(), originId: UUID(), calendarId: "a", title: "Lab",
                           dueDate: "2028-01-01", dueTime: nil, completed: true)
        }
        let command = draft()
        let count = EKEventStore.saves
        try ReminderCreate.validate([command], calendar: "a", fresh: true)
        await reject { try ReminderCreate.validate([command], calendar: "b", fresh: true) }
        await reject { try ReminderCreate.validate([command], calendar: "a", fresh: false) }
        await reject { try ReminderCreate.validate([command, command], calendar: "a", fresh: true) }
        let interrupted = draft()
        var checks = 0
        await reject {
            try ReminderWriteback.create(interrupted, for: config) {
                checks += 1
                if checks == 2 { throw CancellationError() }
            }
        }
        precondition(checks == 2)
        try ReminderWriteback.create(interrupted, for: config) {}
        precondition(EKEventStore.saves == count)
        EKEventStore.loseReadback = true
        let unknown = draft()
        try ReminderWriteback.create(unknown, for: config) {}
        EKEventStore.loseReadback = false
        try ReminderWriteback.create(unknown, for: config) {}
        precondition(EKEventStore.saves == count + 1)
        try ReminderWriteback.create(command, for: config) {}
        // Lost reply. Read durable proof against a later, edited snapshot.
        try ReminderWriteback.create(command, for: config) {}
        let items = EKEventStore.created.keys.map {
            ExtractedReminderItem(id: $0, title: "Phone edit", listName: "School",
                creationDate: nil, dueDateComponents: nil, isCompleted: false, completionDate: nil,
                priority: 0, isFlagged: false, notes: "", tags: [], subtaskTitles: [],
                hasRecurrenceRules: false, recurrenceRuleDescription: nil)
        }
        let proofs = try ReminderWriteback.proofs(config, items: items)
        precondition(proofs.count == 1 && proofs[command.opId] != nil && EKEventStore.saves == count + 2)
        var replacement = config
        replacement.pairingToken = String(repeating: "c", count: 64)
        let unrelated = try ReminderWriteback.proofs(replacement, items: items)
        precondition(unrelated.isEmpty)
        let missing = try ReminderWriteback.proofs(config, items: [])
        precondition(missing.isEmpty)
        try ReminderWriteback.acknowledge([command.opId], for: config)
        try ReminderWriteback.create(command, for: config) {}
        let after = try ReminderWriteback.proofs(config, items: items)
        precondition(after.isEmpty && EKEventStore.saves == count + 2)
    }

    static func main() async throws {
        let token = String(repeating: "a", count: 64)
        let json = #"{"host":"192.168.1.3","port":8443,"listName":"School","calendarId":"a","isTwoWay":true,"pairingToken":"\#(token)","receiverCertificate":"AQ==","lastSyncDate":42,"lastDeliveryId":"old"}"#
        let legacy = try PairingCollection.read(Data(json.utf8))
        let school = PairingConfig(host: "192.168.1.3", listName: "School", calendarId: "a",
                                   isTwoWay: true, pairingToken: token, receiverCertificate: Data([1]),
                                   lastSyncDate: Date(timeIntervalSinceReferenceDate: 42), lastDeliveryId: "old")
        precondition(legacy.legacy && legacy.pairings == [school])
        for field in [#""version":2"#, #""pairings":[]"#] {
            let damaged = "{" + field + "," + json.dropFirst()
            await reject { _ = try PairingCollection.read(Data(damaged.utf8)) }
        }
        let store = KeychainService.shared
        try store.savePairings(legacy.pairings)
        let restored = try PairingCollection.read(store.data)
        precondition(!restored.legacy && restored.pairings == [school])

        let manager = SyncManager.shared
        let client = SchoolworkClient.shared
        let qr = #"{"host":"192.168.1.3","port":8443,"list":"Home","code":"\#(token)","certificate":"AQ==","version":1}"#
        for (old, new) in [("AQ==", "Ag=="), ("1.3", "1.4"), ("8443", "9443"), ("Home", "school")] {
            await reject { _ = try await manager.preparePairing(content: qr.replacingOccurrences(of: old, with: new)) }
        }
        let duplicate = try await manager.preparePairing(content: qr.replacingOccurrences(of: "Home", with: "School"))
        await reject { try await manager.completePairing(duplicate, calendarId: "a", replaceExisting: false) }
        let proposal = try await manager.preparePairing(content: qr)
        precondition(proposal.choices.count == 2)
        await reject { try await manager.completePairing(proposal, calendarId: "a", replaceExisting: false) }
        precondition(client.redemptions == 0)
        try await manager.completePairing(proposal, calendarId: "b", replaceExisting: false)
        let paired = try PairingCollection.read(store.data).pairings
        precondition(paired.count == 2 && paired[0] == school && !paired[1].isTwoWay)
        await reject { try await manager.setTwoWayOptIn(true, listName: "Home") }
        var other = paired[1]
        other.calendarId = "a"
        await reject { _ = try PairingCollection([school, other]).validated() }

        client.failure = .receiverIdentityMismatch
        await manager.triggerSync()
        precondition(client.calls == ["School"] && manager.attempts["Home"]?.state == .skipped)
        EventKitService.shared.status = .denied
        client.failure = nil
        await manager.triggerSync()
        precondition(client.calls == ["School"] && manager.attempts["Home"]?.state == .skipped)
        EventKitService.shared.status = .fullAccess
        client.calls = []
        client.duringReply = {
            await manager.triggerSync() // Duplicate tap while the first request is outstanding.
            throw SchoolworkClientError.unauthorized
        }
        await manager.triggerSync()
        precondition(client.calls == ["School", "Home"] && manager.attempts["School"]?.state == .failed)
        precondition(manager.attempts["Home"]?.state == .success && manager.pairings[0] == school)
        let home = manager.pairings[1]

        for viaSync in [false, true] {
            store.failSaves = true
            await reject { try await manager.setTwoWayOptIn(false, listName: "School") }
            precondition(!manager.pairings[0].isTwoWay && manager.pendingOptOuts == ["School"])
            client.calls = []
            await manager.triggerSync(only: "Home")
            precondition(client.calls == ["Home"] && manager.attempts["Home"]?.state == .attention)
            let unchanged = try store.loadPairings().pairings
            precondition(unchanged == [school, home] && manager.pendingOptOuts == ["School"])

            client.calls = []
            client.failure = .connectionFailed
            store.failSaves = false
            if viaSync {
                await manager.triggerSync(only: "School")
                precondition(client.calls == ["School"] && manager.attempts["School"]?.state == .failed)
            } else {
                await manager.refreshAuthAndLists()
                precondition(client.calls.isEmpty)
            }
            var disabled = school
            disabled.isTwoWay = false
            let recovered = try store.loadPairings().pairings
            precondition(recovered == [disabled, home] && manager.pendingOptOuts.isEmpty)
            client.failure = nil
            try await manager.setTwoWayOptIn(true, listName: "School")
        }

        func edit(_ calendar: String) -> ReminderEdits {
            ReminderEdits(calendarId: calendar, externalId: "same-id",
                agreed: .init(title: "Original", dueDate: nil, dueTime: nil, completed: false),
                pending: .init(title: .init(opId: UUID(), value: "PC"), deadline: nil, completed: nil))
        }
        client.calls = []
        client.pending = edit("b")
        await manager.triggerSync(only: "School")
        await manager.triggerSync(only: "Home")
        precondition(manager.attempts["School"]?.state == .failed && manager.attempts["Home"]?.state == .failed)
        client.pending = edit("a")
        EKEventStore.item.hasRecurrenceRules = true
        await manager.triggerSync(only: "School")
        EKEventStore.item.hasRecurrenceRules = false
        client.duringReply = { try await manager.setTwoWayOptIn(false, listName: "School") }
        await manager.triggerSync(only: "School")
        precondition(!manager.pairings[0].isTwoWay && EKEventStore.saves == 0)
        precondition(client.calls == ["School", "Home", "School", "School"])
        try await manager.setTwoWayOptIn(true, listName: "School")

        for newer in [false, true] {
            EKEventStore.item.title = "Original"
            let count = EKEventStore.saves
            let previous = manager.pairings[0]
            client.pending = edit("a")
            client.calls = []
            client.interrupt = true
            await manager.triggerSync()
            precondition(client.calls == ["School", "School"] && manager.attempts["Home"]?.state == .skipped)
            precondition(client.answer == .applied && EKEventStore.saves == count + 1)
            precondition(manager.pairings[0] == previous && manager.pairings[1] == home)
            // A deliberate change back to baseline must survive despite the lost confirmation.
            if newer { EKEventStore.item.title = "Original" }
            client.interrupt = false
            await manager.triggerSync(only: "School")
            precondition(client.calls == Array(repeating: "School", count: 4))
            precondition(client.answer == (newer ? .conflict : .alreadyApplied))
            precondition(EKEventStore.saves == count + 1 && manager.pairings[1] == home)
            precondition(manager.attempts["School"]?.state == (newer ? .attention : .success))
        }
        let fieldEdit = ReminderEdits(calendarId: "a", externalId: "same-id",
            agreed: .init(title: "Original", dueDate: nil, dueTime: nil, completed: false, notes: ""),
            pending: .init(title: nil, deadline: nil, completed: nil, notes: .init(opId: UUID(), value: "PC")))
        client.pending = fieldEdit
        let beforeOptOut = EKEventStore.saves
        manager.fieldReviewEnabled = true
        client.duringReply = { manager.fieldReviewEnabled = false }
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .failed)
        precondition(EKEventStore.saves == beforeOptOut && EKEventStore.item.notes == nil)
        client.pending = nil

        precondition(!manager.actionReviewEnabled)
        let deletion = ReminderAction(opId: UUID(), kind: "delete", calendarId: "a",
                                      externalId: "same-id", version: "1:2", destinationCalendarId: nil)
        manager.fieldReviewEnabled = true
        client.nextAction = deletion
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .failed)
        manager.actionReviewEnabled = true
        client.nextAction = deletion
        client.duringReply = { manager.actionReviewEnabled = false }
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .failed && client.actionUploads.isEmpty)
        manager.actionReviewEnabled = true
        client.nextAction = ReminderAction(opId: UUID(), kind: "move", calendarId: "a",
            externalId: "same-id", version: "1:2", destinationCalendarId: "b")
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .failed && client.actionUploads.isEmpty)
        // A last-item delete must produce a durable manual review, even across a lost reply.
        client.nextAction = deletion
        client.interrupt = true
        await manager.triggerSync(only: "School")
        precondition(client.actionUploads == [[deletion.opId: "review"]])
        client.interrupt = false
        await manager.triggerSync(only: "School")
        precondition(client.actionUploads.count == 2 && client.actionUploads.first == client.actionUploads.last)
        precondition(manager.attempts["School"]?.state == .attention && EKEventStore.saves == beforeOptOut)
        await manager.triggerSync(only: "School")
        precondition(client.actionUploads.count == 2)
        let orphan = ReminderAction(opId: UUID(), kind: "delete", calendarId: "a",
                                    externalId: "same-id", version: "1:2", destinationCalendarId: nil)
        client.nextAction = orphan
        client.unmatched = [UUID()]
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .failed && manager.unmatchedActions.isEmpty)
        client.unmatched = [orphan.opId]
        await manager.triggerSync(only: "School")
        let stale = manager.unmatchedActions["School"]!
        precondition(stale.operations == [orphan.opId] && manager.attempts["School"]?.state == .attention)
        await manager.triggerSync(only: "School")
        do {
            try manager.archiveUnmatched(stale)
            preconditionFailure("A stale confirmation must not retire proofs")
        } catch {}
        let current = manager.unmatchedActions["School"]!
        let retained = try ReminderWriteback.actionProofs(current.pairing)
        precondition(retained[orphan.opId] == "review")
        try manager.archiveUnmatched(current)
        let archived = try ReminderWriteback.actionProofs(current.pairing)
        precondition(archived.isEmpty && manager.unmatchedActions.isEmpty && EKEventStore.saves == beforeOptOut)
        client.unmatched = nil
        manager.fieldReviewEnabled = false
        precondition(!manager.actionReviewEnabled)

        // The coordinator must recover a lost upload with the original operation
        // and mapping. No new command is delivered on the second sync.
        let creation = ReminderCreate(opId: UUID(), originId: UUID(), calendarId: "a",
                                      title: "Lab", dueDate: nil, dueTime: nil, completed: false)
        client.nextCreate = creation
        client.interrupt = true
        let beforeCreation = EKEventStore.saves
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .failed)
        precondition(client.receivedProofs.count == 1 && EKEventStore.saves == beforeCreation + 1)
        let savedID = client.receivedProofs[0][creation.opId]!
        EKEventStore.created[savedID]?.title = "Later phone edit"
        client.interrupt = false
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .success)
        await manager.triggerSync(only: "School")
        precondition(client.receivedProofs == Array(repeating: [creation.opId: savedID], count: 2))
        precondition(EKEventStore.saves == beforeCreation + 1 && EKEventStore.created[savedID]?.title == "Later phone edit")
        let events = EventKitService.shared
        let fixture = await events.fetchReminders(in: "School", calendarId: "a", requireWritable: false, fresh: true)
        let export = try client.formatExportText(listName: "School", items: fixture.items)
        precondition(export.contains("\n   created: unknown\n"))
        let originalList = ReminderListInfo(id: "original", title: "School", sourceTitle: "Work")
        events.lists.append(originalList)
        let before = manager.pairings[0]
        await reject { try await manager.setPairedList(originalList, for: before) }
        client.failure = .calendarMismatch
        await manager.triggerSync(only: "School")
        var blocked = before
        blocked.calendarRecovery = .mismatch
        blocked.isTwoWay = false
        let rejected = try store.loadPairings().pairings
        precondition(rejected == [blocked, home] && manager.verificationChoices(for: blocked) == [originalList])
        await reject { try await manager.setTwoWayOptIn(true, listName: "School") }
        let uploadCount = client.calls.count
        await manager.triggerSync(only: "School")
        precondition(client.calls.count == uploadCount && manager.pairings == [blocked, home])
        await reject { try await manager.setPairedList(events.lists[0], for: blocked) }
        await reject { try await manager.setPairedList(events.lists[3], for: blocked) }
        let homeList = events.lists[1]
        events.lists[1] = ReminderListInfo(id: "b", title: "School")
        await reject { try await manager.setPairedList(events.lists[1], for: blocked) }
        events.lists[1] = homeList
        events.lists.removeLast()
        await reject { try await manager.setPairedList(originalList, for: blocked) }
        events.lists.append(originalList)
        store.failSaves = true
        await reject { try await manager.setPairedList(originalList, for: blocked) }
        precondition(manager.pairings == [blocked, home])
        store.failSaves = false
        client.calls = []
        await manager.triggerSync(only: "School")
        precondition(client.calls.isEmpty)
        try await manager.setPairedList(originalList, for: blocked)
        var waiting = blocked
        waiting.calendarId = originalList.id
        waiting.calendarRecovery = .awaitingSync
        let selected = try store.loadPairings().pairings
        precondition(selected == [waiting, home] && client.redemptions == 1)
        await reject { try await manager.setPairedList(originalList, for: blocked) }
        await reject { try await manager.setTwoWayOptIn(true, listName: "School") }
        client.failure = .connectionFailed
        await manager.triggerSync(only: "School")
        precondition(manager.pairings == [waiting, home])
        client.failure = nil
        await manager.triggerSync(only: "School")
        precondition(manager.attempts["School"]?.state == .success && manager.pairings[0].calendarRecovery == nil)
        try await manager.setTwoWayOptIn(true, listName: "School")
        try await manager.setTwoWayOptIn(false, listName: "School")
        client.duringReply = { try manager.unpair(listName: "School") }
        await manager.triggerSync(only: "School")
        let saved = try PairingCollection.read(store.data)
        precondition(saved.pairings == [home] && manager.attempts["School"] == nil)
        precondition(!manager.fieldReviewEnabled)
        try await checkTitleWriteback()
        try await checkFields()
        try await checkCreates(school)
        try await checkActions(school)
        print("Companion migration, pairing, isolation, consent, retry, creation, recovery, title, notes and priority checks passed.")
    }
}
