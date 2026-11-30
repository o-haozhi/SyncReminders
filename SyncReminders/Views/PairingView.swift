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
    
    @State private var host: String = ""
    @State private var portString: String = "8443"
    @State private var listName: String = ""
    @State private var pairingToken: String = ""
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
                        LabeledContent("Token", value: String(current.pairingToken.prefix(8)) + "…")
                        if let date = current.lastSyncDate {
                            LabeledContent("Last Synced", value: date.formatted(date: .abbreviated, time: .shortened))
                        }
                        
                        Button(role: .destructive) {
                            syncManager.unpair()
                            populateFromCurrent()
                        } label: {
                            Label("Unpair this PC", systemImage: "link.badge.xmark")
                        }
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
                } header: {
                    Text("Automatic Setup")
                }
                
                Section {
                    TextField("e.g. schoolwork-pc.local or 192.168.1.20", text: $host)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                    
                    TextField("Port (default 8443)", text: $portString)
                        .keyboardType(.numberPad)
                    
                    if !syncManager.availableLists.isEmpty {
                        Picker("Select List", selection: $listName) {
                            Text("Choose a list…").tag("")
                            ForEach(syncManager.availableLists) { list in
                                Text(list.title).tag(list.title)
                            }
                        }
                    } else {
                        TextField("Apple Reminders List Name", text: $listName)
                    }
                    
                    SecureField("Pairing Token (64 characters)", text: $pairingToken)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .font(.system(.body, design: .monospaced))
                    
                    Button("Save Pairing") {
                        saveManualPairing()
                    }
                    .disabled(host.isEmpty || listName.isEmpty || pairingToken.isEmpty)
                } header: {
                    Text("Manual Setup")
                } footer: {
                    Text("Find these values in Schoolwork on your PC under Settings → iPhone Sync.")
                }
                
                if let error = errorMessage {
                    Section {
                        Text(error)
                            .foregroundColor(.red)
                            .font(.caption)
                    }
                }
            }
            .navigationTitle("Pair with PC")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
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
            .onAppear {
                populateFromCurrent()
            }
            .alert("Paired Successfully", isPresented: $successAlert) {
                Button("OK") { dismiss() }
            } message: {
                Text("SyncReminders is now paired with your Schoolwork PC for \"\(listName)\".")
            }
        }
    }
    
    private func populateFromCurrent() {
        if let config = syncManager.pairingConfig {
            host = config.host
            portString = String(config.port)
            listName = config.listName
            pairingToken = config.pairingToken
        } else if let first = syncManager.availableLists.first {
            listName = first.title
        }
    }
    
    private func saveManualPairing() {
        errorMessage = nil
        let port = Int(portString.trimmingCharacters(in: .whitespaces)) ?? 8443
        do {
            try syncManager.pair(host: host, port: port, listName: listName, token: pairingToken)
            successAlert = true
        } catch {
            errorMessage = error.localizedDescription
        }
    }
    
    private func handleScannedCode(_ code: String) {
        errorMessage = nil
        do {
            try syncManager.pairFromQR(content: code)
            populateFromCurrent()
            successAlert = true
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
