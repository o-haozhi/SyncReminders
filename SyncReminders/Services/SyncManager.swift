//
//  SyncManager.swift
//  SyncReminders
//
//  Coordinates EventKit extraction, pairing configuration, and sync execution.
//

import Foundation
import SwiftUI
import Combine

@MainActor
public final class SyncManager: ObservableObject {
    public static let shared = SyncManager()
    
    @Published public private(set) var pairingConfig: PairingConfig?
    @Published public private(set) var authStatus: EventKitAuthStatus = .notDetermined
    @Published public private(set) var availableLists: [ReminderListInfo] = []
    
    @Published public private(set) var isSyncing: Bool = false
    @Published public private(set) var syncProgress: String = ""
    @Published public private(set) var lastResult: SyncResultSummary?
    @Published public private(set) var errorMessage: String?
    
    private let keychain = KeychainService.shared
    private let eventKit = EventKitService.shared
    private let client = SchoolworkClient.shared
    
    public init() {
        loadPersistedState()
    }
    
    public func loadPersistedState() {
        do {
            self.pairingConfig = try keychain.loadPairingConfig()
        } catch {
            print("Failed to load pairing config from Keychain: \(error)")
        }
        Task {
            await refreshAuthAndLists()
        }
    }
    
    public func refreshAuthAndLists() async {
        let status = await eventKit.currentStatus()
        self.authStatus = status
        
        if status == .fullAccess {
            let lists = await eventKit.fetchAvailableLists()
            self.availableLists = lists
        } else {
            self.availableLists = []
        }
    }
    
    public func requestRemindersAccess() async -> Bool {
        do {
            let granted = try await eventKit.requestAccess()
            await refreshAuthAndLists()
            return granted
        } catch {
            self.errorMessage = "Reminders access error: \(error.localizedDescription)"
            await refreshAuthAndLists()
            return false
        }
    }
    
    public func pair(host: String, port: Int, listName: String, token: String) throws {
        let config = PairingConfig(host: host, port: port, listName: listName, pairingToken: token)
        guard config.isValid else {
            throw NSError(domain: "SyncReminders", code: 10, userInfo: [NSLocalizedDescriptionKey: "Please enter a valid PC address, port (1-65535), list name, and pairing token."])
        }
        
        try keychain.savePairingConfig(config)
        self.pairingConfig = config
        self.errorMessage = nil
    }
    
    public func pairFromQR(content: String) throws {
        // Supported QR Formats:
        // 1. JSON: {"host": "...", "port": 8443, "list": "...", "token": "..."} or {"url": "https://host:port", "token": "...", "list": "..."}
        // 2. URL Scheme: schoolwork://pair?url=https://host:8443&token=...&list=...
        // 3. Pipe/Delimiter: host|port|list|token
        
        let trimmed = content.trimmingCharacters(in: .whitespacesAndNewlines)
        
        if trimmed.hasPrefix("{") && trimmed.hasSuffix("}") {
            guard let data = trimmed.data(using: .utf8),
                  let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                throw NSError(domain: "SyncReminders", code: 11, userInfo: [NSLocalizedDescriptionKey: "Invalid JSON QR code payload."])
            }
            
            var host = json["host"] as? String ?? ""
            var port = json["port"] as? Int ?? 8443
            let list = json["list"] as? String ?? json["list_name"] as? String ?? ""
            let token = json["token"] as? String ?? json["pairing_token"] as? String ?? ""
            
            if host.isEmpty, let urlString = json["url"] as? String, let parsedURL = URL(string: urlString) {
                host = parsedURL.host ?? ""
                port = parsedURL.port ?? (parsedURL.scheme == "https" ? 8443 : 80)
            }
            
            try pair(host: host, port: port, listName: list, token: token)
            return
        }
        
        if let url = URL(string: trimmed), let components = URLComponents(url: url, resolvingAgainstBaseURL: false) {
            let queryItems = components.queryItems ?? []
            let token = queryItems.first(where: { $0.name == "token" || $0.name == "pairing_token" })?.value ?? ""
            let list = queryItems.first(where: { $0.name == "list" || $0.name == "list_name" })?.value ?? ""
            
            var host = components.host ?? ""
            var port = components.port ?? 8443
            
            if let rawURL = queryItems.first(where: { $0.name == "url" })?.value, let targetURL = URL(string: rawURL) {
                host = targetURL.host ?? host
                port = targetURL.port ?? port
            }
            
            if !host.isEmpty && !token.isEmpty {
                try pair(host: host, port: port, listName: list, token: token)
                return
            }
        }
        
        // Pipe separated: host|port|list|token
        let parts = trimmed.components(separatedBy: "|")
        if parts.count == 4 {
            let host = parts[0]
            let port = Int(parts[1]) ?? 8443
            let list = parts[2]
            let token = parts[3]
            try pair(host: host, port: port, listName: list, token: token)
            return
        }
        
        throw NSError(domain: "SyncReminders", code: 12, userInfo: [NSLocalizedDescriptionKey: "Unrecognized QR code format. Please check the QR code in Schoolwork PC settings."])
    }
    
    public func setPairedList(_ listName: String) throws {
        guard var config = pairingConfig else { return }
        config.listName = listName
        try keychain.savePairingConfig(config)
        self.pairingConfig = config
    }
    
    public func unpair() {
        do {
            try keychain.deletePairingConfig()
        } catch {
            print("Failed to delete pairing config: \(error)")
        }
        self.pairingConfig = nil
        self.lastResult = nil
        self.errorMessage = nil
    }
    
    // MARK: - Sync Execution
    public func triggerSync() async {
        guard !isSyncing else { return } // Prevent duplicate taps
        guard let config = pairingConfig, config.isValid, let baseURL = config.baseURL else {
            self.errorMessage = "Please complete pairing setup before syncing."
            return
        }
        
        self.isSyncing = true
        self.syncProgress = "Checking Reminders access…"
        self.errorMessage = nil
        
        do {
            // Verify access
            let status = await eventKit.currentStatus()
            if status != .fullAccess {
                let granted = try await eventKit.requestAccess()
                if !granted {
                    throw NSError(domain: "SyncReminders", code: 20, userInfo: [NSLocalizedDescriptionKey: "Reminders permission is required to read and sync reminders."])
                }
            }
            
            // Fetch reminders from EventKit
            self.syncProgress = "Reading \"\(config.listName)\"…"
            let (items, calendarFound) = await eventKit.fetchReminders(in: config.listName)
            
            guard calendarFound else {
                throw NSError(domain: "SyncReminders", code: 21, userInfo: [
                    NSLocalizedDescriptionKey: "List \"\(config.listName)\" was not found in Apple Reminders. To protect your Windows data, empty sync was prevented."
                ])
            }
            
            // Send to Schoolwork PC
            self.syncProgress = "Connecting to \(config.host)…"
            let summary = try await client.sendSync(
                baseURL: baseURL,
                pairingToken: config.pairingToken,
                listName: config.listName,
                items: items
            )
            
            // Update state
            var updatedConfig = config
            updatedConfig.lastSyncDate = Date()
            updatedConfig.lastDeliveryId = summary.deliveryId
            try? keychain.savePairingConfig(updatedConfig)
            self.pairingConfig = updatedConfig
            self.lastResult = summary
            self.syncProgress = "Done"
            
        } catch {
            self.errorMessage = error.localizedDescription
            self.syncProgress = ""
        }
        
        self.isSyncing = false
    }
}
