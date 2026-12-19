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
    @State private var snapshot: EventKitService.ProbeSnapshot?
    @State private var isLoading = false
    @State private var failed = false
    @State private var reveal = false
    @State private var reportCopied = false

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
                        Text("Load available lists before probing.")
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
                    .disabled(!syncManager.availableLists.contains(where: { $0.id == selectedID }) || isLoading)
                }
                
                Section(header: Text("Permission & Discovery")) {
                    LabeledContent("Permission Status", value: syncManager.authStatus.rawValue)
                    if failed {
                        Text("Unable to verify this list. Check access and refresh lists.")
                    }
                }

                if let result = snapshot, result.calendarID == selectedID {
                    Section("EventKit observations") {
                        LabeledContent("List", value: result.title)
                        LabeledContent("Allows modifications", value: result.writable ? "Yes" : "No")
                        LabeledContent("Fetched", value: "\(result.rows.count)")
                        LabeledContent("Nonempty notes", value: "\(result.rows.filter { !$0.item.notes.isEmpty }.count)")
                        LabeledContent("Native URL present", value: "\(result.rows.filter { $0.hasURL }.count)")
                        LabeledContent("Recurring", value: "\(result.rows.filter { $0.ruleCount > 0 }.count)")
                        Text(Self.scope).font(.caption)
                        Toggle("Reveal private details and preview", isOn: $reveal)
                    }

                    if reveal {
                        Section("Private details") {
                            Text("Calendar ID: \(result.calendarID)")
                            Text("Copying includes titles, notes, identifiers and the full wire preview.")
                            Button(reportCopied ? "Report Copied!" : "Copy Full Probe Report") {
                                copyProbeReport(result)
                            }
                        }
                        Section("Individual reminders") {
                            ForEach(result.rows.indices, id: \.self) { index in
                                Text(verbatim: describe(result.rows[index]))
                                    .font(.caption)
                            }
                        }
                        Section("Schoolwork Wire Format Preview") {
                            Text(verbatim: exportPreview(result))
                                .font(.system(.caption2, design: .monospaced))
                                .textSelection(.enabled)
                        }
                    }
                }
            }
            .disabled(isLoading)
            .onChange(of: selectedID) { _ in
                clearResults()
            }
            .navigationTitle("EventKit Probe")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
            .onAppear {
                guard !syncManager.availableLists.contains(where: { $0.id == selectedID }) else { return }
                let paired = syncManager.pairings.first?.calendarId
                selectedID = syncManager.availableLists.first { $0.id == paired }?.id
                    ?? syncManager.availableLists.first?.id ?? ""
            }
        }
    }
    
    private func clearResults() {
        snapshot = nil
        reveal = false
        failed = false
        reportCopied = false
    }

    private func runProbe() async {
        clearResults()
        isLoading = true
        defer { isLoading = false }
        let target = selectedID
        let result = await EventKitService.shared.probe(calendarID: target)
        guard target == selectedID else { return }
        snapshot = result
        failed = result == nil
    }

    private func formatComponents(_ dc: DateComponents) -> String {
        var parts: [String] = []
        if let y = dc.year, let m = dc.month, let d = dc.day {
            parts.append("\(y)-\(String(format: "%02d", m))-\(String(format: "%02d", d))")
        }
        if let h = dc.hour, let min = dc.minute {
            parts.append("\(String(format: "%02d", h)):\(String(format: "%02d", min))")
        }
        if dc.hour == 0 && dc.minute == 0 {
            parts.append("(explicit midnight)")
        } else if dc.hour == nil && dc.minute == nil {
            parts.append("(date only)")
        }
        return parts.joined(separator: " ")
    }
    
    private static let scope = """
    Tags come from hashtags in notes. The flag estimate checks for the case-sensitive substring #flag in notes.
    Native tags, flags, subtasks and attachments are unverified. Missing values describe this read only. No writes tested.
    """

    private func describe(_ row: EventKitService.ProbeSnapshot.Row) -> String {
        let item = row.item
        let notes = row.notesWereNil ? "nil" : String(reflecting: item.notes)
        return """
        EventKit
        Title: \(String(reflecting: item.title))
        ID: \(item.id)
        Created: \(item.creationDate?.description ?? "none")
        Start: \(item.startDateComponents.map(formatComponents) ?? "none")
        Due: \(item.dueDateComponents.map(formatComponents) ?? "none")
        Completed: \(item.isCompleted)
        Priority (raw): \(item.priority)
        Notes: \(notes)
        Native URL: \(row.hasURL ? "present" : "nil")
        Recurrence rules: \(row.ruleCount)
        First rule: \(item.recurrenceRuleDescription ?? "none")

        Derived by SyncReminders
        Priority: \(item.schoolworkPriority)
        Notes hashtags: \(item.tags)
        Flag estimate: \(item.isFlagged)
        """
    }

    private func exportPreview(_ result: EventKitService.ProbeSnapshot) -> String {
        (try? SchoolworkClient.shared.formatExportText(listName: result.title, items: result.rows.map(\.item)))
            ?? "Unable to encode the reminder preview."
    }

    private func copyProbeReport(_ result: EventKitService.ProbeSnapshot) {
        let report = """
        === EventKit Probe Report ===
        List: \(result.title)
        Calendar ID: \(result.calendarID)
        Allows modifications: \(result.writable)
        Items count: \(result.rows.count)
        \(Self.scope)

        \(result.rows.map(describe).joined(separator: "\n\n"))

        === Wire Format ===
        \(exportPreview(result))
        """
        UIPasteboard.general.string = report
        reportCopied = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.0) {
            reportCopied = false
        }
    }
}
