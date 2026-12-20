//
//  EventKitModels.swift
//  SyncReminders
//
//  Data contracts for EventKit reading, probe findings, and Schoolwork export.
//

import Foundation
import EventKit

/// Represents an available Reminders list (calendar) in EventKit
public struct ReminderListInfo: Identifiable, Hashable, Codable, Sendable {
    public let id: String // EKCalendar.calendarIdentifier
    public let title: String
    public let colorHex: String?
    public let isWritable: Bool
    public let sourceTitle: String?
    
    public init(id: String, title: String, colorHex: String? = nil, isWritable: Bool = true, sourceTitle: String? = nil) {
        self.id = id
        self.title = title
        self.colorHex = colorHex
        self.isWritable = isWritable
        self.sourceTitle = sourceTitle
    }
}

/// Normalized item representing an extracted reminder from EventKit
public struct ExtractedReminderItem: Identifiable, Hashable, Codable, Sendable {
    public let id: String // EKReminder.calendarItemIdentifier
    public let title: String
    public let listName: String
    public let actionVersion: String?
    public let creationDate: Date?
    public let startDateComponents: DateComponents?
    public let dueDateComponents: DateComponents?
    public let isCompleted: Bool
    public let completionDate: Date?
    public let priority: Int // 0: None, 1-4: High, 5: Med, 6-9: Low
    public let isFlagged: Bool // Flag status via alarms/notes probe or simulated tag
    public let notes: String
    public let tags: [String]
    public let subtaskTitles: [String]
    public let hasRecurrenceRules: Bool
    public let recurrenceRuleDescription: String?
    
    public init(
        id: String,
        title: String,
        listName: String,
        creationDate: Date?,
        startDateComponents: DateComponents? = nil,
        dueDateComponents: DateComponents?,
        isCompleted: Bool,
        completionDate: Date?,
        priority: Int,
        isFlagged: Bool,
        notes: String,
        tags: [String],
        subtaskTitles: [String],
        hasRecurrenceRules: Bool,
        recurrenceRuleDescription: String?,
        actionVersion: String? = nil
    ) {
        self.id = id
        self.title = title
        self.listName = listName
        self.actionVersion = actionVersion
        self.creationDate = creationDate
        self.startDateComponents = startDateComponents
        self.dueDateComponents = dueDateComponents
        self.isCompleted = isCompleted
        self.completionDate = completionDate
        self.priority = priority
        self.isFlagged = isFlagged
        self.notes = notes
        self.tags = tags
        self.subtaskTitles = subtaskTitles
        self.hasRecurrenceRules = hasRecurrenceRules
        self.recurrenceRuleDescription = recurrenceRuleDescription
    }
    
    /// Normalizes priority for Schoolwork: "none", "low", "medium", "high"
    public var schoolworkPriority: String {
        switch priority {
        case 1...4: return "high"
        case 5: return "medium"
        case 6...9: return "low"
        default: return "none"
        }
    }
}

// Due dates cross the wire as [date, time]. A date without a time is all-day.
struct SyncDeadline: Decodable, Equatable, Sendable {
    let date: String?
    let time: String?

    init(date: String?, time: String?) {
        self.date = date
        self.time = time
    }

    init(from decoder: Decoder) throws {
        var values = try decoder.unkeyedContainer()
        date = try values.decode(String?.self)
        time = try values.decode(String?.self)
        guard values.isAtEnd else { throw SchoolworkClientError.invalidResponse("Invalid deadline") }
    }

    init(_ value: DateComponents?) {
        if let value, let y = value.year, let m = value.month, let d = value.day {
            date = String(format: "%04d-%02d-%02d", y, m, d)
            time = value.hour.map { String(format: "%02d:%02d:%02d", $0, value.minute ?? 0, value.second ?? 0) }
        } else {
            date = nil
            time = nil
        }
    }

    func components(timeZone: TimeZone?) throws -> DateComponents? {
        guard let date else {
            if time != nil { throw SchoolworkClientError.invalidResponse("Time without date") }
            return nil
        }
        let parts = date.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { throw SchoolworkClientError.invalidResponse("Invalid date") }
        // Date-only reminders float. Give a new timed deadline a concrete zone
        // when the previous date was floating, including an explicit 00:00.
        let zone: TimeZone? = time == nil ? nil : (timeZone ?? .current)
        var calendar = Calendar(identifier: .gregorian)
        if let zone { calendar.timeZone = zone }
        var value = DateComponents(calendar: calendar, timeZone: zone,
                                   year: parts[0], month: parts[1], day: parts[2])
        if let time {
            let clock = time.split(separator: ":").compactMap { Int($0) }
            guard clock.count == 3, (0...23).contains(clock[0]), (0...59).contains(clock[1]), clock[2] == 0 else {
                throw SchoolworkClientError.invalidResponse("Invalid time")
            }
            value.hour = clock[0]
            value.minute = clock[1]
            value.second = 0
        }
        guard value.isValidDate, SyncDeadline(value) == self else {
            throw SchoolworkClientError.invalidResponse("Invalid deadline")
        }
        return value
    }
}

struct PendingValue<Value: Decodable & Sendable>: Decodable, Sendable {
    let opId: UUID
    let value: Value
}

struct ReminderEdits: Decodable, Sendable {
    struct Baseline: Decodable, Sendable {
        let title: String
        let dueDate: String?
        let dueTime: String?
        let completed: Bool
        var notes: String? = nil
        var priority: String? = nil
    }
    struct Pending: Decodable, Sendable {
        let title: PendingValue<String>?
        let deadline: PendingValue<SyncDeadline>?
        let completed: PendingValue<Bool>?
        var notes: PendingValue<String>? = nil
        var priority: PendingValue<String>? = nil

        var hasFields: Bool { notes != nil || priority != nil }
    }
    let calendarId: String
    let externalId: String
    let agreed: Baseline
    let pending: Pending

    // Validate the whole response before any write. The retry journal uses
    // a distinct ID per operation, even when two fields share a reminder.
    static func validateFields(_ edits: [Self], enabled: Bool) throws {
        guard edits.contains(where: { $0.pending.hasFields }) else { return }
        guard enabled else { throw SchoolworkClientError.invalidResponse("Unexpected field edits") }
        var targets = Set<String>()
        var operations = Set<UUID>()
        for edit in edits {
            let p = edit.pending
            let ids = [p.title?.opId, p.completed?.opId, p.deadline?.opId, p.notes?.opId, p.priority?.opId]
            guard targets.insert(edit.externalId).inserted,
                  ids.compactMap({ $0 }).allSatisfy({ operations.insert($0).inserted }),
                  p.notes == nil || edit.agreed.notes != nil,
                  p.priority == nil || edit.agreed.priority != nil else {
                throw SchoolworkClientError.invalidResponse("Ambiguous field edits")
            }
        }
    }
}

struct SyncTicket: Decodable {
    let action_capable: Bool?
    let create_capable: Bool?
    let field_capable: Bool?

    func permitsFields(review: Bool, twoWay: Bool, calendar: String?) -> Bool {
        review && twoWay && calendar?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false
            && field_capable == true
    }
}

enum OperationOutcome: String, Sendable {
    case applied, alreadyApplied, conflict, unavailable, failed
}

/// Structured export matching the Schoolwork export wire contract
public struct SchoolworkExportPayload: Sendable {
    public let listName: String
    public let count: Int
    public let exportText: String
    
    public init(listName: String, count: Int, exportText: String) {
        self.listName = listName
        self.count = count
        self.exportText = exportText
    }
}

struct ReminderAction: Decodable, Sendable {
    let opId: UUID
    let kind: String
    let calendarId: String
    let externalId: String
    let version: String
    let destinationCalendarId: String?

    static func version(created: Date?, modified: Date?) -> String? {
        guard let created, let modified else { return nil }
        return String(created.timeIntervalSinceReferenceDate.bitPattern) + ":"
            + String(modified.timeIntervalSinceReferenceDate.bitPattern)
    }
}
