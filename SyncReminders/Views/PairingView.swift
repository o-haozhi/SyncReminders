//
//  PairingView.swift
//  SyncReminders
//
//  View to pair with the Schoolwork Windows PC (QR code scan or manual entry).
//

import SwiftUI

public struct PairingView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var syncManager: SyncManager
    
    @State private var pairingData = ""
    @State private var isPairing = false
    @State private var showingScanner: Bool = false
    @State private var errorMessage: String?
    @State private var successAlert: Bool = false
    
    public init() {}
    
    public var body: some View {
        NavigationStack {
            Form {
                if let current = syncManager.pairingConfig {
                    Section(header: Text("Current Pairing")) {
                        LabeledContent("PC Address", value: "\(current.host):\(current.port)")
                        LabeledContent("Paired List", value: current.listName)
                        if !current.isValid {
                            Text("Scan a fresh pairing QR to verify this PC.")
                        }
                        if let date = current.lastSyncDate {
                            LabeledContent("Last Synced", value: date.formatted(date: .abbreviated, time: .shortened))
                        }
                        
                        Button(role: .destructive) {
                            syncManager.unpair()
                            pairingData = ""
                        } label: {
                            Label("Unpair this PC", systemImage: "link.badge.xmark")
                        }
                        .disabled(isPairing)
                    }
                }
                
                Section {
                    Button {
                        showingScanner = true
                    } label: {
                        HStack {
                            Image(systemName: "qrcode.viewfinder")
                                .font(.title2)
                                .foregroundColor(.accentColor)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Scan Pairing QR Code")
                                    .font(.headline)
                                Text("Point camera at Schoolwork pairing code on PC")
                                    .font(.caption)
                                    .foregroundColor(.secondary)
                            }
                        }
                        .padding(.vertical, 4)
                    }
                    .disabled(isPairing)
                } header: {
                    Text("Scan QR Code")
                }
                
                Section {
                    TextField("Pairing data", text: $pairingData)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    Button("Pair") {
                        handleScannedCode(pairingData)
                    }
                    .disabled(pairingData.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isPairing)
                    if isPairing {
                        ProgressView("Pairing…")
                    }
                } header: {
                    Text("Enter Pairing Data")
                } footer: {
                    Text("Generate a pairing QR under iPhone Sync in Schoolwork, then paste its pairing data here.")
                }

                if let error = errorMessage {
                    Section {
                        Text(error)
                            .foregroundColor(.red)
                            .font(.caption)
                    }
                }
            }
            .interactiveDismissDisabled(isPairing)
            .navigationTitle("Pair with PC")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }.disabled(isPairing)
                }
            }
            .sheet(isPresented: $showingScanner) {
                QRScannerView { code in
                    showingScanner = false
                    handleScannedCode(code)
                } onCancel: {
                    showingScanner = false
                }
            }
            .alert("Paired Successfully", isPresented: $successAlert) {
                Button("OK") { dismiss() }
            } message: {
                Text("SyncReminders is now paired with your Schoolwork PC for \"\(syncManager.pairingConfig?.listName ?? "")\".")
            }
        }
    }
    
    private func handleScannedCode(_ code: String) {
        guard !isPairing else { return }
        errorMessage = nil
        isPairing = true
        Task { @MainActor in
            defer { isPairing = false }
            do {
                try await syncManager.pairFromQR(content: code.trimmingCharacters(in: .whitespacesAndNewlines))
                pairingData = ""
                successAlert = true
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
