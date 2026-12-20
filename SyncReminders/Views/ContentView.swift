import SwiftUI

public struct ContentView: View {
    @EnvironmentObject private var manager: SyncManager
    @Environment(\.scenePhase) private var scenePhase
    @State private var adding = false
    @State private var probing = false

    public init() {}

    public var body: some View {
        NavigationStack {
            List {
                if manager.authStatus != .fullAccess { permission }
                if let error = manager.errorMessage {
                    Section {
                        Label(error, systemImage: "exclamationmark.triangle").foregroundColor(.red)
                    }
                }
                if let pc = manager.pairings.first {
                    overview(pc)
                    ForEach(manager.pairings, id: \.listName) { config in
                        PairedListSection(config: config)
                    }
                }
                Section {
                    if manager.pairings.isEmpty {
                        Label("Pair a Reminders list with Schoolwork on your Windows PC. Only the lists you add here will sync.", systemImage: "desktopcomputer")
                    }
                    Button { adding = true } label: {
                        Label(manager.pairings.isEmpty ? "Pair First List" : "Add List", systemImage: "plus.circle.fill")
                    }
                    .disabled(manager.isSyncing || manager.authStatus != .fullAccess)
                } footer: {
                    Text("Use a separate QR code for each list on the same PC.")
                }
                Section {
                    Toggle("Review notes and priority", isOn: $manager.fieldReviewEnabled)
                        .disabled(manager.isSyncing && !manager.fieldReviewEnabled)
                    Toggle("Review Apple deletes and moves", isOn: $manager.actionReviewEnabled)
                        .disabled(!manager.fieldReviewEnabled || (manager.isSyncing && !manager.actionReviewEnabled))
                } footer: {
                    Text("Synthetic lists only. During this app session, compatible test PCs can change notes and priority on all two-way lists when you sync. Enabling deletes and moves also lets the PC delete reminders or move them between two-way lists during sync.")
                }
            }
            .listStyle(.insetGrouped)
            .navigationTitle("SyncReminders")
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    Button { probing = true } label: {
                        Label("EventKit Probe", systemImage: "stethoscope")
                    }
                    .disabled(manager.isSyncing)
                    if !manager.pairings.isEmpty {
                        Button { adding = true } label: {
                            Label("Add List", systemImage: "plus")
                        }
                        .disabled(manager.isSyncing || manager.authStatus != .fullAccess)
                    }
                }
            }
            .sheet(isPresented: $adding) { PairingView() }
            .sheet(isPresented: $probing) { EventKitProbeView() }
            .refreshable { await manager.refreshAuthAndLists() }
            .onChange(of: scenePhase) { phase in
                if phase == .active { Task { await manager.refreshAuthAndLists() } }
            }
        }
    }

    private var permission: some View {
        Section {
            Label("Allow Reminders access to choose and sync lists.", systemImage: "lock.fill")
            if manager.authStatus == .notDetermined {
                Button("Allow Access") {
                    Task { _ = await manager.requestRemindersAccess() }
                }
            } else if let settings = URL(string: UIApplication.openSettingsURLString) {
                Link("Open Settings", destination: settings)
            }
        }
    }

    private func overview(_ pc: PairingConfig) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 12) {
                Label("Schoolwork · \(pc.host):\(String(pc.port))", systemImage: "desktopcomputer")
                    .font(.subheadline)
                    .foregroundColor(.secondary)
                Button {
                    Task { await manager.triggerSync() }
                } label: {
                    Label(manager.isSyncing ? "Syncing…" : "Sync Now", systemImage: "arrow.triangle.2.circlepath")
                        .font(.headline)
                        .frame(maxWidth: .infinity, minHeight: 32)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.large)
                .disabled(manager.isSyncing || manager.authStatus != .fullAccess)
                if manager.isSyncing {
                    ProgressView(manager.syncProgress)
                } else if !manager.attempts.isEmpty {
                    Text(latestResults).font(.subheadline.weight(.medium))
                }
            }
            .padding(.vertical, 4)
        } footer: {
            Text("Lists sync in the order shown. Keep this app open and Schoolwork running on the same Wi-Fi.")
        }
    }

    // A retry updates just one result. Count the latest known states across paired lists.
    private var latestResults: String {
        var synced = 0, attention = 0, skipped = 0
        for config in manager.pairings {
            guard let attempt = manager.attempts[config.listName] else { continue }
            switch attempt.state {
            case .success: synced += 1
            case .failed, .attention: attention += 1
            case .skipped: skipped += 1
            case .running: break
            }
        }
        var parts = ["\(synced) synced"]
        if attention > 0 { parts.append("\(attention) for review") }
        if skipped > 0 { parts.append("\(skipped) skipped") }
        return parts.joined(separator: " · ")
    }
}

private struct PairedListSection: View {
    @EnvironmentObject private var manager: SyncManager
    let config: PairingConfig

    private struct Verification: Identifiable {
        let id = UUID()
        let original: PairingConfig
    }
    @State private var verifying: Verification?
    @State private var replacing = false
    @State private var removing = false
    @State private var archiving: SyncManager.UnmatchedActions?
    @State private var changingMode = false
    @State private var failure: String?

    private var calendar: ReminderListInfo? {
        manager.availableLists.first { $0.id == config.boundID }
    }
    private var attempt: ListSyncAttempt? { manager.attempts[config.listName] }
    private var busy: Bool { manager.isSyncing || changingMode }

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: 8) {
                heading
                if let attempt {
                    status(attempt)
                }
                if let failure {
                    Label(failure, systemImage: "exclamationmark.circle").foregroundColor(.red)
                }
                if config.calendarRecovery == .mismatch {
                    if attempt == nil || attempt?.state == .skipped {
                        Text("Use Verify List to choose the original list linked to your PC.").font(.subheadline)
                    }
                } else if config.boundID == nil {
                    Text("Verify the original Reminders list before syncing.").font(.subheadline)
                } else if calendar == nil && manager.authStatus == .fullAccess {
                    Text("List unavailable. Restore it in Reminders, pull down to refresh, then retry.")
                        .font(.subheadline)
                }
                receipt
            }
            .padding(.vertical, 4)
            consent
            if let notice = manager.unmatchedActions[config.listName] {
                Label("Check \(notice.operations.count) unmatched delete or move results in Reminders and on your PC.",
                      systemImage: "exclamationmark.triangle")
                Button("Archive Unmatched Results…") { archiving = notice }
                    .disabled(busy || !config.isTwoWay)
                    .alert(item: $archiving) { captured in
                        Alert(title: Text("Have you checked \(captured.pairing.listName)?"),
                              message: Text("Compare this list and any move destinations with your PC. Archiving stops sending these \(captured.operations.count) unmatched results. It won’t change reminders or repeat an action."),
                              primaryButton: .destructive(Text("I Checked, Archive Results")) {
                                  do {
                                      try manager.archiveUnmatched(captured)
                                      failure = nil
                                  } catch { failure = error.localizedDescription }
                              },
                              secondaryButton: .cancel())
                    }
            }
            if manager.pendingOptOuts.contains(config.listName) {
                Label("Two-way sync is off for this session. The change hasn’t been saved. Unlock your phone and pull down to retry before closing the app.", systemImage: "exclamationmark.triangle")
                    .foregroundColor(.red)
            }
            if config.boundID == nil || config.calendarRecovery == .mismatch {
                Button("Verify List") { verifying = Verification(original: config) }
                    .disabled(busy || manager.authStatus != .fullAccess)
            } else {
                Button {
                    Task { await manager.triggerSync(only: config.listName) }
                } label: {
                    Label(retryTitle, systemImage: "arrow.clockwise")
                }
                .accessibilityLabel("\(retryTitle) · \(config.listName)")
                .disabled(busy || manager.authStatus != .fullAccess)
            }
        }
        .sheet(item: $verifying) { ListPickerView(original: $0.original) }
        .sheet(isPresented: $replacing) { PairingView(replacing: config.listName) }
        .alert("Remove “\(config.listName)” from this iPhone?", isPresented: $removing) {
            Button("Cancel", role: .cancel) {}
            Button("Remove Pairing", role: .destructive) {
                do { try manager.unpair(listName: config.listName) }
                catch { failure = error.localizedDescription }
            }
        } message: {
            Text("Only the saved connection is removed. Apple reminders stay intact. To revoke access, open iPhone Sync in Schoolwork on Windows and revoke this list separately.")
        }
    }

    private var heading: some View {
        HStack {
            Image(systemName: "list.bullet.circle.fill")
                .font(.title)
                .foregroundColor(calendar?.calendarColor ?? .accentColor)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(config.listName).font(.headline).accessibilityAddTraits(.isHeader)
                if let calendar, calendar.title != config.listName {
                    Text("iPhone · \(calendar.title)").font(.footnote).foregroundColor(.secondary)
                }
            }
            Spacer()
            Menu {
                Button { replacing = true } label: {
                    Label("Re-pair List", systemImage: "qrcode.viewfinder")
                }
                .disabled(manager.authStatus != .fullAccess)
                Button(role: .destructive) { removing = true } label: {
                    Label("Remove Pairing", systemImage: "trash")
                }
            } label: {
                Image(systemName: "ellipsis.circle").font(.title2).frame(width: 44, height: 44)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Manage \(config.listName)")
            .disabled(busy)
        }
    }

    private var retryTitle: String {
        switch attempt?.state {
        case .failed, .skipped, .attention: return "Retry This List"
        default: return "Sync This List"
        }
    }

    private func status(_ attempt: ListSyncAttempt) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Group {
                switch attempt.state {
                case .running: Label("Syncing", systemImage: "arrow.triangle.2.circlepath")
                case .success: Label("Synced", systemImage: "checkmark.circle.fill").foregroundColor(.green)
                case .attention: Label("Needs review", systemImage: "exclamationmark.triangle.fill")
                case .failed: Label("Sync failed", systemImage: "xmark.circle.fill").foregroundColor(.red)
                case .skipped: Label("Skipped", systemImage: "forward.end.fill")
                }
            }
            .font(.subheadline.weight(.semibold))
            if !attempt.message.isEmpty {
                Text(attempt.message).font(.footnote)
            }
        }
        .accessibilityElement(children: .combine)
    }

    @ViewBuilder private var receipt: some View {
        if let date = config.lastSyncDate, let id = config.lastDeliveryId {
            DisclosureGroup {
                Text("Delivery ID · \(id)")
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } label: {
                Text("Last success · \(date.formatted(date: .abbreviated, time: .shortened))")
                    .font(.footnote)
                    .foregroundColor(.secondary)
            }
        } else {
            if let date = config.lastSyncDate {
                Text("Last success · \(date.formatted(date: .abbreviated, time: .shortened))")
                    .font(.footnote).foregroundColor(.secondary)
            } else {
                Text("No successful sync yet").font(.footnote).foregroundColor(.secondary)
            }
        }
    }

    private var consent: some View {
        Toggle(isOn: Binding(get: { config.isTwoWay }, set: changeMode)) {
            VStack(alignment: .leading, spacing: 3) {
                Text("Two-Way Sync (Beta)").font(.subheadline.weight(.medium))
                Text(modeDescription).font(.footnote).foregroundColor(.secondary)
            }
        }
        .accessibilityLabel("Two-way sync for \(config.listName)")
        .accessibilityHint(modeDescription)
        // Revoking consent must stay available during a sync, even if access was lost.
        .disabled(changingMode || (!config.isTwoWay &&
            (manager.isSyncing || config.calendarRecovery != nil || calendar?.isWritable != true || manager.authStatus != .fullAccess)))
    }

    private var modeDescription: String {
        if config.calendarRecovery == .awaitingSync {
            return "Sync this list once to confirm it with your PC before enabling two-way sync."
        }
        if config.calendarRecovery == .mismatch {
            return "Two-way sync is off until you verify and sync the original list."
        }
        if calendar?.isWritable == false {
            return config.isTwoWay ? "Read-only list. Turn off two-way sync to continue." : "Read-only · iPhone to PC"
        }
        return config.isTwoWay
            ? "PC edits can change titles, deadlines and completion on non-repeating reminders."
            : "One-way · iPhone to PC"
    }

    private func changeMode(_ enabled: Bool) {
        changingMode = true
        failure = nil
        Task {
            defer { changingMode = false }
            do {
                try await manager.setTwoWayOptIn(enabled, listName: config.listName)
            } catch {
                // The live opt-out warning clears automatically when storage recovers.
                if enabled || !manager.pendingOptOuts.contains(config.listName) {
                    failure = error.localizedDescription
                }
            }
        }
    }
}
