//
//  ContentView.swift
//  SyncReminders
//
//  Main user interface for one-tap Apple Reminders synchronization to Schoolwork PC.
//

import SwiftUI

public struct ContentView: View {
    @EnvironmentObject private var syncManager: SyncManager
    
    @State private var showingPairing: Bool = false
    @State private var showingListPicker: Bool = false
    @State private var showingProbe: Bool = false
    
    public init() {}
    
    public var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 20) {
                    // Header / Connection Status
                    connectionStatusCard
                    
                    // Permission Banner if required
                    if syncManager.authStatus != .fullAccess {
                        permissionCard
                    }
                    
                    // Primary One-Tap Sync Action
                    syncActionCard
                    
                    // Last Sync Receipt Summary
                    if let result = syncManager.lastResult,
                       result.pairingToken == syncManager.pairingConfig?.pairingToken,
                       result.calendarId == syncManager.pairingConfig?.calendarId {
                        lastSyncCard(result)
                    }
                    
                    // Error Banner if present
                    if let error = syncManager.errorMessage {
                        errorBanner(error)
                    }
                    
                    Spacer(minLength: 20)
                }
                .padding()
            }
            .navigationTitle("SyncReminders")
            .toolbar {
                ToolbarItemGroup(placement: .primaryAction) {
                    Button {
                        showingProbe = true
                    } label: {
                        Label("Probe", systemImage: "stethoscope")
                    }
                    
                    Button {
                        showingPairing = true
                    } label: {
                        Label("Settings", systemImage: "gearshape")
                    }
                }
            }
            .sheet(isPresented: $showingPairing) {
                PairingView()
            }
            .sheet(isPresented: $showingListPicker) {
                ListPickerView()
            }
            .sheet(isPresented: $showingProbe) {
                EventKitProbeView()
            }
            .refreshable {
                await syncManager.refreshAuthAndLists()
            }
        }
    }
    
    private var hasVerifiedPairing: Bool {
        syncManager.pairingConfig?.isValid == true
    }

    // MARK: - Connection Status Card
    private var connectionStatusCard: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Circle()
                    .fill(hasVerifiedPairing ? Color.green : Color.orange)
                    .frame(width: 10, height: 10)
                
                Text(hasVerifiedPairing ? "Paired with PC" : "Not Paired")
                    .font(.subheadline)
                    .fontWeight(.semibold)
                    .foregroundColor(.secondary)
                
                Spacer()
                
                Button(hasVerifiedPairing ? "Edit" : "Pair Now") {
                    showingPairing = true
                }
                .font(.subheadline)
            }
            
            if let config = syncManager.pairingConfig {
                Divider()
                
                HStack(alignment: .center) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Active List")
                            .font(.caption)
                            .foregroundColor(.secondary)
                        
                        Text(config.listName)
                            .font(.title3)
                            .fontWeight(.bold)
                    }
                    
                    Spacer()
                    
                    Button {
                        showingListPicker = true
                    } label: {
                        Text("Switch")
                            .font(.footnote)
                            .fontWeight(.medium)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(Color.secondary.opacity(0.15))
                            .cornerRadius(8)
                    }
                }

                Divider()

                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Two-Way Sync (Beta)")
                            .font(.subheadline)
                            .fontWeight(.semibold)
                        Text(config.isTwoWay ? "Edits sync between iPhone and PC" : "One-way sync from iPhone to PC")
                            .font(.caption)
                            .foregroundColor(.secondary)
                    }
                    Spacer()
                    Toggle("", isOn: Binding(
                        get: { config.isTwoWay },
                        set: { enabled in
                            Task {
                                do {
                                    try await syncManager.setTwoWayOptIn(enabled)
                                } catch {
                                    syncManager.setErrorMessage(error.localizedDescription)
                                }
                            }
                        }
                    ))
                    .labelsHidden()
                }

                if config.calendarId == nil {
                    Text("Multiple lists share this name. Tap 'Switch' to choose which specific list to bind.")
                        .font(.caption2)
                        .foregroundColor(.orange)
                }
                
                HStack {
                    Label(config.host, systemImage: "desktopcomputer")
                        .font(.caption)
                        .foregroundColor(.secondary)
                    
                    Spacer()
                    
                    Text("Port \(config.port)")
                        .font(.caption)
                        .foregroundColor(.secondary)
                }
            } else {
                Text("Pair with your Windows PC running Schoolwork to enable direct local Wi-Fi sync.")
                    .font(.footnote)
                    .foregroundColor(.secondary)
            }
        }
        .padding()
        .background(Color(.secondarySystemBackground))
        .cornerRadius(16)
    }
    
    // MARK: - Permission Card
    private var permissionCard: some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundColor(.orange)
                .font(.title2)
            
            VStack(alignment: .leading, spacing: 2) {
                Text("Reminders Access Needed")
                    .font(.subheadline)
                    .fontWeight(.bold)
                Text("SyncReminders requires permission to read your selected Apple Reminders list.")
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
            
            Spacer()
            
            Button("Allow") {
                Task {
                    _ = await syncManager.requestRemindersAccess()
                }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        }
        .padding()
        .background(Color.orange.opacity(0.1))
        .cornerRadius(12)
    }
    
    // MARK: - Sync Action Card
    private var syncActionCard: some View {
        VStack(spacing: 12) {
            Button {
                Task {
                    await syncManager.triggerSync()
                }
            } label: {
                HStack(spacing: 12) {
                    if syncManager.isSyncing {
                        ProgressView()
                            .progressViewStyle(CircularProgressViewStyle(tint: .white))
                    } else {
                        Image(systemName: "arrow.triangle.2.circlepath")
                            .font(.title3)
                            .fontWeight(.semibold)
                    }
                    
                    Text(syncManager.isSyncing ? (syncManager.syncProgress.isEmpty ? "Syncing…" : syncManager.syncProgress) : "Sync Now")
                        .font(.headline)
                        .fontWeight(.bold)
                }
                .frame(maxWidth: .infinity)
                .frame(height: 56)
                .background(hasVerifiedPairing ? Color.accentColor : Color.secondary.opacity(0.3))
                .foregroundColor(.white)
                .cornerRadius(16)
            }
            .disabled(syncManager.isSyncing || !hasVerifiedPairing)
            
            Text("Ensure your PC is awake and Schoolwork is running on the same Wi-Fi.")
                .font(.caption)
                .foregroundColor(.secondary)
                .multilineTextAlignment(.center)
        }
        .padding(.vertical, 8)
    }
    
    // MARK: - Last Sync Summary Card
    private func lastSyncCard(_ result: SyncResultSummary) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("Last Sync Receipt", systemImage: "checkmark.seal.fill")
                    .font(.subheadline)
                    .fontWeight(.bold)
                    .foregroundColor(.green)
                
                Spacer()
                
                Text(result.timestamp.formatted(date: .omitted, time: .shortened))
                    .font(.caption)
                    .foregroundColor(.secondary)
            }
            
            Divider()
            
            // Metrics Grid
            HStack(spacing: 0) {
                metricItem(count: result.added, label: "Added", color: .green, sign: "+")
                Divider()
                metricItem(count: result.updated, label: "Updated", color: .blue, sign: "~")
                Divider()
                metricItem(count: result.unchanged, label: "Unchanged", color: .secondary, sign: "=")
                Divider()
                metricItem(count: result.deleted, label: "Deleted", color: .red, sign: "-")
            }
            .frame(height: 50)
            
            Divider()
            
            VStack(alignment: .leading, spacing: 4) {
                Text("Delivery ID: \(result.deliveryId)")
                    .font(.system(.caption2, design: .monospaced))
                    .foregroundColor(.secondary)
                    .textSelection(.enabled)
                
                Text(result.message)
                    .font(.caption2)
                    .foregroundColor(.secondary)
            }
        }
        .padding()
        .background(Color(.secondarySystemBackground))
        .cornerRadius(16)
    }
    
    private func metricItem(count: Int, label: String, color: Color, sign: String) -> some View {
        VStack(spacing: 2) {
            Text("\(sign)\(count)")
                .font(.title3)
                .fontWeight(.bold)
                .foregroundColor(color)
            
            Text(label)
                .font(.caption2)
                .foregroundColor(.secondary)
        }
        .frame(maxWidth: .infinity)
    }
    
    // MARK: - Error Banner
    private func errorBanner(_ message: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "exclamationmark.circle.fill")
                .foregroundColor(.red)
                .font(.title3)
            
            VStack(alignment: .leading, spacing: 4) {
                Text("Sync Incomplete")
                    .font(.subheadline)
                    .fontWeight(.bold)
                    .foregroundColor(.red)
                
                Text(message)
                    .font(.caption)
                    .foregroundColor(.primary)
            }
            
            Spacer()
        }
        .padding()
        .background(Color.red.opacity(0.1))
        .cornerRadius(12)
    }
}
