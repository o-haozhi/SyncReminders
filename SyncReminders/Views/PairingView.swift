import SwiftUI

struct PairingView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var manager: SyncManager
    var replacing: String? = nil

    @State private var pairingData = ""
    @State private var scanning = false
    @State private var busy = false
    @State private var proposal: PairingProposal?
    @State private var selection: String?
    @State private var confirming = false
    @State private var connected: String?
    @State private var failure: String?

    var body: some View {
        NavigationStack {
            Form {
                if let failure {
                    Label(failure, systemImage: "exclamationmark.triangle")
                        .foregroundColor(.red)
                }
                if let connected {
                    Section {
                        Label("Paired “\(connected)”", systemImage: "checkmark.circle.fill")
                            .font(.headline)
                        Text("Tap Sync Now on the main screen to send your paired lists to Schoolwork.")
                        Button("Done") { dismiss() }
                    }
                } else if busy {
                    ProgressView(proposal == nil ? "Checking code…" : "Connecting…")
                } else if let proposal {
                    review(proposal)
                } else {
                    codeEntry
                }
            }
            .interactiveDismissDisabled(busy)
            .navigationTitle(replacing == nil ? "Add List" : "Re-pair List")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    if connected == nil { Button("Cancel") { dismiss() }.disabled(busy) }
                }
            }
            .sheet(isPresented: $scanning) {
                QRScannerView { code in
                    guard scanning else { return }
                    scanning = false
                    prepare(code)
                } onCancel: {
                    scanning = false
                }
            }
            .alert("Replace the pairing for “\(proposal?.listName ?? "")”?", isPresented: $confirming) {
                Button("Cancel", role: .cancel) {}
                Button("Replace Pairing", role: .destructive) {
                    if let proposal { connect(proposal, replace: true) }
                }
            } message: {
                Text("This replaces the saved connection for this list and resets sync to one-way. Other lists stay connected. If interrupted, generate a fresh QR code on your PC.")
            }
        }
    }

    @ViewBuilder private var codeEntry: some View {
        Section {
            if let replacing {
                Text("On your PC, open iPhone Sync in Schoolwork and generate a fresh QR code for “\(replacing)”.")
            } else {
                Text("On your PC, open iPhone Sync in Schoolwork and generate a QR code using the exact name of your Reminders list. Use a different name for each paired list.")
            }
            Button {
                scanning = true
            } label: {
                Label("Scan Pairing QR Code", systemImage: "qrcode.viewfinder")
                    .font(.headline)
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
        } header: {
            Text("Connect over local Wi-Fi")
        }
        Section("Manual entry") {
            SecureField("Paste pairing data", text: $pairingData)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .privacySensitive()
            Button("Review Pairing") { prepare(pairingData) }
                .disabled(pairingData.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }

    @ViewBuilder private func review(_ plan: PairingProposal) -> some View {
        Section("Schoolwork on Windows") {
            LabeledContent("PC", value: "\(plan.host):\(String(plan.port))")
            LabeledContent("List", value: plan.listName)
            if plan.isReplacement {
                Label("This list is already paired.", systemImage: "exclamationmark.triangle")
            }
        }
        Section {
            CalendarChoices(lists: plan.choices, selection: $selection)
        } header: {
            Text(plan.choices.count > 1 ? "Choose a Reminders list" : "Apple Reminders")
        } footer: {
            Text("Only the selected list will be linked. Sync starts one-way from iPhone to PC. You can allow PC edits later for writable lists.")
        }
        Section {
            Button(plan.isReplacement ? "Review Replacement" : "Pair List") {
                if plan.isReplacement {
                    confirming = true
                } else {
                    connect(plan, replace: false)
                }
            }
            .disabled(selection == nil)
            Button("Use Another Code") {
                selection = nil
                proposal = nil
            }
        }
    }

    private func prepare(_ code: String) {
        guard !busy else { return }
        busy = true
        pairingData = ""
        failure = nil
        Task {
            defer { busy = false }
            do {
                let plan = try await manager.preparePairing(content: code.trimmingCharacters(in: .whitespacesAndNewlines))
                if let replacing, replacing != plan.listName || !plan.isReplacement {
                    failure = "Use a fresh QR code for “\(replacing)” from the same PC."
                    return
                }
                selection = plan.choices.count == 1 ? plan.choices.first?.id : nil
                proposal = plan
            } catch {
                failure = error.localizedDescription
            }
        }
    }

    private func connect(_ plan: PairingProposal, replace: Bool) {
        guard !busy, let selection, replace == plan.isReplacement else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                try await manager.completePairing(plan, calendarId: selection, replaceExisting: replace)
                proposal = nil
                connected = plan.listName
            } catch {
                proposal = nil
                self.selection = nil
                failure = error.localizedDescription
            }
        }
    }
}
