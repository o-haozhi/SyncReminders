//
//  EventKitProbeView.swift
//  SyncReminders
//
//  Phase 1 & 4: Diagnostic tool to probe EventKit on a physical device.
//  Inspects raw EventKit fields, identifiers, all-day vs midnight dates, and export text.
//

import SwiftUI
import EventKit

public struct EventKitProbeView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var syncManager: SyncManager
    
    @State private var selectedID = ""
    @State private var manualName = ""
    private var selectedCalendar: ReminderListInfo? {
        syncManager.availableLists.first { $0.id == selectedID }
    }
    private var selectedList: String {
        syncManager.availableLists.isEmpty ? manualName : selectedCalendar?.title ?? ""
    }
    @State private var isLoading: Bool = false
    @State private var probedItems: [ExtractedReminderItem] = []
    @State private var calendarFound: Bool = false
    @State private var reportCopied: Bool = false
    
    public init() {}
    
    public var body: some View {
        NavigationStack {
            List {
                Section(header: Text("Target List")) {
                    if !syncManager.availableLists.isEmpty {
                        Picker("List", selection: $selectedID) {
                            ForEach(syncManager.availableLists) { list in
                                Text("\(list.title) · \(list.detail)").tag(list.id)
                            }
                        }
                    } else {
                        TextField("List Name", text: $manualName)
                    }
                    
                    Button {
                        Task { await runProbe() }
                    } label: {
                        HStack {
                            Text("Run EventKit Probe")
                            if isLoading {
                                Spacer()
                                ProgressView()
                            }
                        }
                    }
                    .disabled(selectedList.isEmpty || isLoading)
                }
                
                Section(header: Text("Permission & Discovery")) {
                    LabeledContent("Permission Status", value: syncManager.authStatus.rawValue)
                    LabeledContent("Calendar Exists in EventKit", value: calendarFound ? "Yes" : "No")
                    LabeledContent("Items Retrieved", value: "\(probedItems.count)")
                }
                
                if !probedItems.isEmpty {
                    Section {
                        Button {
                            copyProbeReport()
                        } label: {
                            Label(reportCopied ? "Report Copied!" : "Copy Full Probe Report", systemImage: reportCopied ? "checkmark" : "doc.on.doc")
                        }
                    }
                    
                    Section(header: Text("Raw Reminders Items (\(probedItems.count))")) {
                        ForEach(probedItems) { item in
                            VStack(alignment: .leading, spacing: 6) {
                                HStack {
                                    Text(item.title)
                                        .font(.headline)
                                    Spacer()
                                    if item.isCompleted {
                                        Text("Completed")
                                            .font(.caption2)
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 2)
                                            .background(Color.green.opacity(0.2))
                                            .foregroundColor(.green)
                                            .cornerRadius(4)
                                    }
                                }
                                
                                Group {
                                    Text("Identifier: ")
                                        .bold() + Text(item.id)
                                    
                                    if let created = item.creationDate {
                                        Text("Created: ")
                                            .bold() + Text(created.formatted(date: .abbreviated, time: .standard))
                                    }
                                    
                                    if let dc = item.dueDateComponents {
                                        let isTimed = dc.hour != nil && dc.minute != nil
                                        let isMidnight = dc.hour == 0 && dc.minute == 0
                                        Text("Due Components: ")
                                            .bold() + Text("\(formatComponents(dc)) (\(isTimed ? (isMidnight ? "Explicit Midnight" : "Timed") : "Date-Only"))")
                                    } else {
                                        Text("Due Date: ").bold() + Text("None (Undated)")
                                    }
                                    
                                    Text("Priority: ")
                                        .bold() + Text("\(item.priority) (\(item.schoolworkPriority))")
                                    
                                    if item.isFlagged {
                                        Text("Flagged: ").bold() + Text("Yes")
                                    }
                                    
                                    if !item.notes.isEmpty {
                                        Text("Notes: ").bold() + Text(item.notes)
                                    }
                                    
                                    if !item.tags.isEmpty {
                                        Text("Tags: ").bold() + Text(item.tags.joined(separator: ", "))
                                    }
                                    
                                    if item.hasRecurrenceRules {
                                        Text("Recurrence: ").bold() + Text(item.recurrenceRuleDescription ?? "Rules Present")
                                    }
                                }
                                .font(.caption)
                                .foregroundColor(.secondary)
                            }
                            .padding(.vertical, 4)
                        }
                    }
                    
                    Section(header: Text("Schoolwork Wire Format Preview")) {
                        let previewText = exportPreview
                        Text(previewText)
                            .font(.system(.caption2, design: .monospaced))
                            .textSelection(.enabled)
                    }
                }
            }
            .disabled(isLoading)
            .onChange(of: selectedID) { _ in
                probedItems = []
                calendarFound = false
                reportCopied = false
            }
            .navigationTitle("EventKit Probe")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
            .onAppear {
                guard selectedCalendar == nil else { return }
                let paired = syncManager.pairings.first?.calendarId
                selectedID = syncManager.availableLists.first { $0.id == paired }?.id
                    ?? syncManager.availableLists.first?.id ?? ""
            }
        }
    }
    
    private func runProbe() async {
        isLoading = true
        let (items, found, _) = await EventKitService.shared.fetchReminders(
            in: selectedList, calendarId: selectedCalendar?.id
        )
        self.probedItems = items
        self.calendarFound = found
        self.isLoading = false
    }
    
    private func formatComponents(_ dc: DateComponents) -> String {
        var parts: [String] = []
        if let y = dc.year, let m = dc.month, let d = dc.day {
            parts.append("\(y)-\(String(format: "%02d", m))-\(String(format: "%02d", d))")
        }
        if let h = dc.hour, let min = dc.minute {
            parts.append("\(String(format: "%02d", h)):\(String(format: "%02d", min))")
        }
        return parts.joined(separator: " ")
    }
    
    private var exportPreview: String {
        (try? SchoolworkClient.shared.formatExportText(listName: selectedList, items: probedItems))
            ?? "Unable to encode the reminder preview."
    }

    private func copyProbeReport() {
        var report = "=== EventKit Probe Report ===\n"
        report += "List: \(selectedList)\n"
        report += "Items count: \(probedItems.count)\n"
        report += "Calendar found: \(calendarFound)\n\n"
        
        for item in probedItems {
            report += "--- Item ---\n"
            report += "ID: \(item.id)\n"
            report += "Title: \(item.title)\n"
            report += "Created: \(item.creationDate?.description ?? "none")\n"
            report += "Start: \(item.startDateComponents.map(formatComponents) ?? "none")\n"
            report += "Due: \(item.dueDateComponents.map(formatComponents) ?? "none")\n"
            report += "Completed: \(item.isCompleted)\n"
            report += "Priority: \(item.priority) (\(item.schoolworkPriority))\n"
            report += "Flagged: \(item.isFlagged)\n"
            report += "Notes: \(item.notes)\n"
            report += "Tags: \(item.tags.joined(separator: ", "))\n"
            report += "Recurrence: \(item.hasRecurrenceRules ? (item.recurrenceRuleDescription ?? "yes") : "none")\n\n"
        }
        
        report += "=== Wire Format ===\n"
        report += exportPreview
        
        UIPasteboard.general.string = report
        reportCopied = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) {
            reportCopied = false
        }
    }
}
