//
//  EventKitService.swift
//  SyncReminders
//
//  Reads Apple Reminders lists and items via EventKit.
//

import Foundation
import EventKit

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
        switch status {
        case .notDetermined: return .notDetermined
        case .restricted: return .restricted
        case .denied: return .denied
        case .authorized, .fullAccess: return .fullAccess
        case .writeOnly: return .denied
        @unknown default: return .denied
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
                isWritable: calendar.allowsContentModifications
            )
        }.sorted { $0.title.localizedCaseInsensitiveCompare($1.title) == .orderedAscending }
    }
    
    public func fetchReminders(in listName: String, calendarId: String? = nil, requireWritable: Bool = false) async -> (items: [ExtractedReminderItem], calendarFound: Bool, isWritable: Bool) {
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
        
        let reminders: [EKReminder] = await withCheckedContinuation { continuation in
            eventStore.fetchReminders(matching: predicate) { found in
                continuation.resume(returning: found ?? [])
            }
        }
        
        let extracted = reminders.map { rem in
            let subtasks: [String] = []
            let isFlagged = rem.notes?.contains("#flag") == true || rem.priority == 1
            let recDesc = rem.recurrenceRules?.first?.description
            
            return ExtractedReminderItem(
                id: rem.calendarItemIdentifier,
                title: rem.title ?? "",
                listName: calendar.title,
                creationDate: rem.creationDate,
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
        
        return (extracted, true, isWritable)
    }
    
    private func extractTags(from text: String) -> [String] {
        let regex = try? NSRegularExpression(pattern: #"#(\w+)"#)
        let nsString = text as NSString
        let results = regex?.matches(in: text, range: NSRange(location: 0, length: nsString.length)) ?? []
        return results.map { nsString.substring(with: $0.range(at: 1)) }
    }
}
