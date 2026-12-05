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
    
    public init(id: String, title: String, colorHex: String? = nil, isWritable: Bool = true) {
        self.id = id
        self.title = title
        self.colorHex = colorHex
        self.isWritable = isWritable
    }
}

/// Normalized item representing an extracted reminder from EventKit
public struct ExtractedReminderItem: Identifiable, Hashable, Codable, Sendable {
    public let id: String // EKReminder.calendarItemIdentifier
    public let title: String
    public let listName: String
    public let creationDate: Date?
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
        dueDateComponents: DateComponents?,
        isCompleted: Bool,
        completionDate: Date?,
        priority: Int,
        isFlagged: Bool,
        notes: String,
        tags: [String],
        subtaskTitles: [String],
        hasRecurrenceRules: Bool,
        recurrenceRuleDescription: String?
    ) {
        self.id = id
        self.title = title
        self.listName = listName
        self.creationDate = creationDate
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
