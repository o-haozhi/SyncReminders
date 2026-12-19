//
//  EventKitService.swift
//  SyncReminders
//
//  Reads Apple Reminders lists and items via EventKit.
//

import Foundation
import EventKit
import CryptoKit

public enum EventKitAuthStatus: String, Sendable {
    case notDetermined
    case restricted
    case denied
    case fullAccess
}

public actor EventKitService {
    public static let shared = EventKitService()
    
    private let eventStore = EKEventStore()
    
    public init() {}
    
    public func requestAccess() async throws -> Bool {
        if #available(iOS 17.0, *) {
            return try await eventStore.requestFullAccessToReminders()
        } else {
            return try await withCheckedThrowingContinuation { continuation in
                eventStore.requestAccess(to: .reminder) { granted, error in
                    if let error = error {
                        continuation.resume(throwing: error)
                    } else {
                        continuation.resume(returning: granted)
                    }
                }
            }
        }
    }
    
    public func currentStatus() -> EventKitAuthStatus {
        let status = EKEventStore.authorizationStatus(for: .reminder)
        if #available(iOS 17.0, *) {
            if status == .fullAccess { return .fullAccess }
            if status == .writeOnly { return .denied }
        } else if status == .authorized {
            return .fullAccess
        }
        switch status {
        case .notDetermined: return .notDetermined
        case .restricted: return .restricted
        case .denied: return .denied
        default: return .denied
        }
    }
    
    public func fetchAvailableLists() -> [ReminderListInfo] {
        let calendars = eventStore.calendars(for: .reminder)
        return calendars.map { calendar in
            let hex = calendar.cgColor.map { cgColor in
                guard let components = cgColor.components, components.count >= 3 else { return "" }
                let r = Float(components[0])
                let g = Float(components[1])
                let b = Float(components[2])
                return String(format: "#%02lX%02lX%02lX", lroundf(r * 255), lroundf(g * 255), lroundf(b * 255))
            }
            return ReminderListInfo(
                id: calendar.calendarIdentifier,
                title: calendar.title,
                colorHex: hex,
                isWritable: calendar.allowsContentModifications,
                sourceTitle: calendar.source?.title
            )
        }.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
    }
    
    public func fetchReminders(in listName: String, calendarId: String? = nil, requireWritable: Bool = false, fresh: Bool = false) async -> (items: [ExtractedReminderItem], calendarFound: Bool, isWritable: Bool) {
        let eventStore = fresh ? EKEventStore() : self.eventStore
        let calendars = eventStore.calendars(for: .reminder)
        let calendar: EKCalendar?
        if let calendarId = calendarId, !calendarId.isEmpty {
            // When bound to a calendarId, look up strictly by that ID to prevent collision across lists with identical titles
            calendar = calendars.first(where: { $0.calendarIdentifier == calendarId })
        } else {
            let matching = calendars.filter { $0.title == listName }
            calendar = matching.count == 1 ? matching.first : nil
        }
        guard let calendar = calendar else {
            return ([], false, false)
        }
        let isWritable = calendar.allowsContentModifications
        if requireWritable && !isWritable {
            return ([], true, false)
        }
        
        let predicate = eventStore.predicateForReminders(in: [calendar])
        
        let fetched: [EKReminder]? = await withCheckedContinuation { continuation in
            eventStore.fetchReminders(matching: predicate) { found in
                continuation.resume(returning: found)
            }
        }
        
        guard let reminders = fetched,
              reminders.allSatisfy({ $0.calendar?.calendarIdentifier == calendar.calendarIdentifier })
        else { return ([], false, isWritable) }
        let extracted = reminders.map { extract($0, listName: calendar.title) }
        return (extracted, true, isWritable)
    }

    // Probe-only evidence stays outside the Codable sync model.
    struct ProbeSnapshot: Sendable {
        struct Row: Sendable {
            let item: ExtractedReminderItem
            let notesWereNil: Bool
            let hasURL: Bool
            let ruleCount: Int
        }
        let calendarID: String
        let title: String
        let writable: Bool
        let rows: [Row]
    }

    func probe(calendarID: String) async -> ProbeSnapshot? {
        guard !calendarID.isEmpty, currentStatus() == .fullAccess else { return nil }
        let store = EKEventStore()
        guard let calendar = store.calendars(for: .reminder).first(where: {
            $0.calendarIdentifier == calendarID
        }) else { return nil }
        let predicate = store.predicateForReminders(in: [calendar])
        let fetched: [EKReminder]? = await withCheckedContinuation { continuation in
            store.fetchReminders(matching: predicate) { continuation.resume(returning: $0) }
        }
        guard let reminders = fetched, currentStatus() == .fullAccess,
              reminders.allSatisfy({ $0.calendar?.calendarIdentifier == calendarID })
        else { return nil }
        return ProbeSnapshot(
            calendarID: calendarID, title: calendar.title,
            writable: calendar.allowsContentModifications,
            rows: reminders.map { reminder in
                ProbeSnapshot.Row(
                    item: extract(reminder, listName: calendar.title),
                    notesWereNil: reminder.notes == nil,
                    hasURL: reminder.url != nil,
                    ruleCount: reminder.recurrenceRules?.count ?? 0
                )
            }
        )
    }

    private func extract(_ rem: EKReminder, listName: String) -> ExtractedReminderItem {
        let subtasks: [String] = []
        let isFlagged = rem.notes?.contains("#flag") == true
        let recDesc = rem.recurrenceRules?.first?.description

        return ExtractedReminderItem(
            id: rem.calendarItemIdentifier,
            title: rem.title ?? "",
            listName: listName,
            creationDate: rem.creationDate,
            startDateComponents: rem.startDateComponents,
            dueDateComponents: rem.dueDateComponents,
            isCompleted: rem.isCompleted,
            completionDate: rem.completionDate,
            priority: rem.priority,
            isFlagged: isFlagged,
            notes: rem.notes ?? "",
            tags: extractTags(from: rem.notes ?? ""),
            subtaskTitles: subtasks,
            hasRecurrenceRules: (rem.recurrenceRules?.count ?? 0) > 0,
            recurrenceRuleDescription: recDesc
        )
    }

    private func extractTags(from text: String) -> [String] {
        let regex = try? NSRegularExpression(pattern: #"#(\w+)"#)
        let nsString = text as NSString
        let results = regex?.matches(in: text, range: NSRange(location: 0, length: nsString.length)) ?? []
        return results.map { nsString.substring(with: $0.range(at: 1)) }
    }
}

@MainActor
enum ReminderWriteback {
    private static func attemptFolder() throws -> URL {
        let support = try FileManager.default.url(for: .applicationSupportDirectory, in: .userDomainMask,
                                                  appropriateFor: nil, create: true)
        let folder = support.appendingPathComponent("WritebackAttempts", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    private static func marker(_ id: UUID) throws -> URL {
        try attemptFolder().appendingPathComponent(id.uuidString)
    }

    // The pairing token stays in Keychain. A new credential, certificate or
    // calendar selects a separate journal, even when list names are reused.
    private struct Creation: Codable {
        // The file is already scoped to the trusted list. Retain only identity
        // evidence, never the reminder title, due date or other user content.
        let originID: UUID
        var externalID: String?
    }

    private struct Journal {
        let url: URL
        var entries: [String: Creation]

        @MainActor init(_ config: PairingConfig) throws {
            let scope = try JSONEncoder().encode([config.pairingToken, config.listName,
                config.boundID ?? "", config.receiverCertificate?.base64EncodedString() ?? ""])
            let key = SHA256.hash(data: scope).map { String(format: "%02x", $0) }.joined()
            url = try ReminderWriteback.attemptFolder()
                .appendingPathComponent("creates-" + key)
            do {
                entries = try JSONDecoder().decode([String: Creation].self, from: Data(contentsOf: url))
            } catch CocoaError.fileReadNoSuchFile {
                entries = [:]
            }
        }

        func persist() throws {
            try JSONEncoder().encode(entries).write(to: url, options: .atomic)
        }
    }

    static func proofs(_ config: PairingConfig, items: [ExtractedReminderItem]) throws -> [UUID: String] {
        guard config.isTwoWay else { return [:] }
        let journal = try Journal(config)
        let ids = Set(items.map(\.id))
        var result: [UUID: String] = [:]
        for (key, entry) in journal.entries {
            guard let id = entry.externalID, ids.contains(id), let operation = UUID(uuidString: key) else { continue }
            result[operation] = id
        }
        return result
    }

    static func acknowledge(_ ids: [UUID], for config: PairingConfig) throws {
        guard !ids.isEmpty else { return }
        var journal = try Journal(config)
        // Keep the attempt marker to suppress repeats. The link itself now lives on Windows.
        for id in ids { journal.entries[id.uuidString]?.externalID = nil }
        try journal.persist()
    }

    static func create(_ command: ReminderCreate, for config: PairingConfig,
                       checkConsent: @MainActor () throws -> Void) throws {
        guard config.isTwoWay, config.calendarRecovery == nil, command.calendarId == config.boundID else {
            throw SchoolworkClientError.invalidResponse("Creation destination changed")
        }
        var journal = try Journal(config)
        let key = command.opId.uuidString
        if let previous = journal.entries[key] {
            guard previous.originID == command.originId else {
                throw SchoolworkClientError.invalidResponse("Creation operation changed")
            }
            return
        }
        try checkConsent()
        let store = EKEventStore()
        guard let calendar = store.calendars(for: .reminder).first(where: {
            $0.calendarIdentifier == command.calendarId && $0.allowsContentModifications
        }) else { return }
        let item = EKReminder(eventStore: store)
        item.calendar = calendar
        item.title = command.title
        try setDeadline(command.deadline, on: item)
        item.isCompleted = command.completed
        // Keep the attempt even on a save error or unverifiable read-back.
        journal.entries[key] = Creation(originID: command.originId)
        try journal.persist()
        try checkConsent()
        let status = EKEventStore.authorizationStatus(for: .reminder)
        if #available(iOS 17, *) {
            guard status == .fullAccess else { return }
        } else {
            guard status == .authorized else { return }
        }
        guard calendar.allowsContentModifications, calendar.calendarIdentifier == command.calendarId else { return }
        do { try store.save(item, commit: true) } catch { return }
        guard let id = item.calendarItemIdentifier as String? else { return }
        let verification = EKEventStore()
        guard !id.isEmpty, let saved = verification.calendarItem(withIdentifier: id) as? EKReminder,
              saved.calendarItemIdentifier == id, saved.calendar?.calendarIdentifier == command.calendarId else { return }
        journal.entries[key]?.externalID = id
        try journal.persist()
    }

    // Record the operation before committing. After an interruption, a different phone
    // value might be a newer user edit, even if it now equals the original baseline.
    private static func apply<Value: Equatable & Decodable & Sendable>(
        _ field: PendingValue<Value>, expected: Value, edit: ReminderEdits,
        read: (EKReminder) -> Value, write: (EKReminder, Value) throws -> Void
    ) -> OperationOutcome {
        let status = EKEventStore.authorizationStatus(for: .reminder)
        if #available(iOS 17, *) {
            guard status == .fullAccess else { return .unavailable }
        } else {
            guard status == .authorized else { return .unavailable }
        }
        let store = EKEventStore()
        guard let item = store.calendarItem(withIdentifier: edit.externalId) as? EKReminder,
              item.calendar?.calendarIdentifier == edit.calendarId,
              item.calendar.allowsContentModifications, !item.hasRecurrenceRules else { return .unavailable }
        let current = read(item)
        if current == field.value { return .alreadyApplied }
        guard current == expected else { return .conflict }

        do {
            let url = try marker(field.opId)
            guard !FileManager.default.fileExists(atPath: url.path) else { return .conflict }
            try write(item, field.value)
            try Data().write(to: url, options: .atomic)
            do {
                try store.save(item, commit: true)
            } catch {
                // EventKit returned a save error. Release this attempt so a later
                // sync can re-read the field and retry against the agreed value.
                try FileManager.default.removeItem(at: url)
                return .failed
            }
            let verificationStore = EKEventStore()
            guard let saved = verificationStore.calendarItem(withIdentifier: edit.externalId) as? EKReminder,
                  saved.calendar?.calendarIdentifier == edit.calendarId,
                  read(saved) == field.value else { return .failed }
            return .applied
        } catch {
            return .failed
        }
    }

    // Windows imports titles with Rust str::trim. Compare the same Unicode
    // whitespace boundaries on both the initial read and the post-save read.
    private static func receiverTitle(_ item: EKReminder) -> String {
        let scalars = (item.title ?? "").unicodeScalars
        guard let first = scalars.firstIndex(where: { !$0.properties.isWhitespace }),
              let last = scalars.lastIndex(where: { !$0.properties.isWhitespace }) else { return "" }
        return String(scalars[first...last])
    }

    private static func timedDate(_ components: DateComponents?) -> Date? {
        guard let components, components.hour != nil else { return nil }
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = components.timeZone ?? .current
        return calendar.date(from: components)
    }

    private static func setDeadline(_ desired: SyncDeadline, on item: EKReminder) throws {
        let oldDue = item.dueDateComponents
        let oldStart = item.startDateComponents
        let components = try desired.components(timeZone: oldDue?.timeZone)
        let oldTime = timedDate(oldDue)
        let newTime = timedDate(components)
        // Capture the due-time alarms before changing the dates. Location
        // alarms and separately scheduled early alerts have their own meaning.
        let timeAlarms = (item.alarms ?? []).filter { $0.structuredLocation == nil && $0.proximity == .none }
        let oldDueAlarms = timeAlarms.filter { alarm in
            guard let oldTime else { return false }
            if let date = alarm.absoluteDate { return date == oldTime }
            return alarm.relativeOffset == 0
        }
        let tracksDue = oldStart == nil || (oldDue != nil
            && SyncDeadline(oldStart) == SyncDeadline(oldDue)
            && oldStart?.timeZone == oldDue?.timeZone)
        if let components {
            if tracksDue { item.startDateComponents = components }
            item.dueDateComponents = components
        } else {
            item.dueDateComponents = nil
            if tracksDue { item.startDateComponents = nil }
        }
        for alarm in oldDueAlarms {
            if let newTime, alarm.absoluteDate == newTime { continue }
            item.removeAlarm(alarm)
        }
        if let newTime, !timeAlarms.contains(where: { $0.absoluteDate == newTime }) {
            item.addAlarm(EKAlarm(absoluteDate: newTime))
        }
    }

    private static let priorities = ["none": 0, "low": 9, "medium": 5, "high": 1]

    static func apply(_ edit: ReminderEdits, fieldsEnabled: Bool = false, checkConsent: @MainActor () throws -> Void) async throws -> [UUID: OperationOutcome] {
        guard fieldsEnabled || !edit.pending.hasFields else {
            throw SchoolworkClientError.invalidResponse("Unexpected field edits")
        }
        var results: [UUID: OperationOutcome] = [:]
        if let title = edit.pending.title {
            await Task.yield()
            try checkConsent()
            results[title.opId] = apply(title, expected: edit.agreed.title, edit: edit,
                                        read: { receiverTitle($0) }, write: { $0.title = $1 })
        }
        if let deadline = edit.pending.deadline {
            await Task.yield()
            try checkConsent()
            let expected = SyncDeadline(date: edit.agreed.dueDate, time: edit.agreed.dueTime)
            results[deadline.opId] = apply(deadline, expected: expected, edit: edit,
                                           read: { SyncDeadline($0.dueDateComponents) },
                                           write: { try setDeadline($1, on: $0) })
        }
        if let completion = edit.pending.completed {
            await Task.yield()
            try checkConsent()
            results[completion.opId] = apply(completion, expected: edit.agreed.completed, edit: edit,
                                             read: { $0.isCompleted }, write: { $0.isCompleted = $1 })
        }
        if let notes = edit.pending.notes {
            await Task.yield()
            try checkConsent()
            if let baseline = edit.agreed.notes, notes.value.utf8.count <= 32768,
               !notes.value.utf8.contains(0) {
                // Swift String equality folds canonical equivalents. Preserve exact bytes.
                let bytes = PendingValue(opId: notes.opId, value: Array(notes.value.utf8))
                results[notes.opId] = apply(bytes, expected: Array(baseline.utf8), edit: edit,
                    read: { Array(($0.notes ?? "").utf8) },
                    write: { $0.notes = $1.isEmpty ? nil : String(decoding: $1, as: UTF8.self) })
            } else {
                results[notes.opId] = .unavailable
            }
        }
        if let priority = edit.pending.priority {
            await Task.yield()
            try checkConsent()
            if let baseline = edit.agreed.priority, let expected = priorities[baseline],
               let desired = priorities[priority.value] {
                let value = PendingValue(opId: priority.opId, value: desired)
                results[priority.opId] = apply(value, expected: expected, edit: edit,
                    read: { $0.priority }, write: { $0.priority = $1 })
            } else {
                results[priority.opId] = .unavailable
            }
        }
        return results
    }

    static func forgetConfirmed(_ ids: [UUID]) {
        for id in ids {
            if let url = try? marker(id) { try? FileManager.default.removeItem(at: url) }
        }
    }
}
