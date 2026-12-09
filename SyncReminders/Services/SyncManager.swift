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
    
    public func pairFromQR(content: String) async throws {
        struct PairingPayload: Decodable {
            let version: Int
            let host: String
            let port: Int
            let list: String
            let code: String
            let certificate: Data
        }

        guard content.utf8.count <= 4096,
              let payload = try? JSONDecoder().decode(PairingPayload.self, from: Data(content.utf8)),
              payload.version == 1 else {
            throw SchoolworkClientError.invalidPairingCode
        }

        // Lookup matching lists by title
        let lists = await eventKit.fetchAvailableLists()
        let matchingLists = lists.filter { $0.title == payload.list }

        let boundCalendarId: String?
        if matchingLists.count == 1 {
            boundCalendarId = matchingLists[0].id
        } else {
            boundCalendarId = nil
        }

        var config = PairingConfig(
            host: payload.host,
            port: payload.port,
            listName: payload.list,
            calendarId: boundCalendarId,
            isTwoWay: false,
            pairingToken: payload.code,
            receiverCertificate: payload.certificate
        )
        guard config.isValid, let baseURL = config.baseURL else {
            throw SchoolworkClientError.invalidPairingCode
        }
        config.pairingToken = try await client.redeemPairingCode(baseURL: baseURL, listName: config.listName,
                                                               code: payload.code, certificate: payload.certificate)
        try keychain.savePairingConfig(config)
        self.pairingConfig = config
        self.lastResult = nil
    }

    public func setPairedList(_ list: ReminderListInfo) throws {
        guard var config = pairingConfig else {
            throw NSError(domain: "SyncReminders", code: 30, userInfo: [NSLocalizedDescriptionKey: "No active pairing found."])
        }
        guard list.title.trimmingCharacters(in: .whitespacesAndNewlines) == config.listName else {
            throw NSError(domain: "SyncReminders", code: 34, userInfo: [
                NSLocalizedDescriptionKey: "List \"\(list.title)\" does not match the paired Windows list \"\(config.listName)\". To sync a different list, please generate a new pairing QR code in Schoolwork on PC."
            ])
        }
        if config.calendarId == list.id {
            return
        }
        if let establishedId = config.calendarId, !establishedId.isEmpty {
            throw NSError(domain: "SyncReminders", code: 35, userInfo: [
                NSLocalizedDescriptionKey: "This pairing is already bound to a specific Apple Reminders list and remains bound to the original calendar."
            ])
        }
        config.calendarId = list.id
        config.isTwoWay = false
        try keychain.savePairingConfig(config)
        self.pairingConfig = config
        self.lastResult = nil
    }

    public func setTwoWayOptIn(_ enabled: Bool) async throws {
        guard var config = pairingConfig else {
            throw NSError(domain: "SyncReminders", code: 30, userInfo: [NSLocalizedDescriptionKey: "No active pairing found."])
        }
        if enabled {
            guard let calId = config.calendarId, !calId.isEmpty else {
                throw NSError(domain: "SyncReminders", code: 31, userInfo: [
                    NSLocalizedDescriptionKey: "Multiple lists share the name \"\(config.listName)\" or the list is not bound. Please tap 'Switch' to select the specific list before enabling Two-Way Sync."
                ])
            }
            let lists = await eventKit.fetchAvailableLists()
            self.availableLists = lists
            guard let matchedList = lists.first(where: { $0.id == calId }) else {
                throw NSError(domain: "SyncReminders", code: 33, userInfo: [
                    NSLocalizedDescriptionKey: "List \"\(config.listName)\" could not be verified in Apple Reminders. Please select the list again."
                ])
            }
            guard matchedList.isWritable else {
                throw NSError(domain: "SyncReminders", code: 32, userInfo: [
                    NSLocalizedDescriptionKey: "List \"\(config.listName)\" is read-only. Two-Way Sync requires an Apple Reminders list that allows modifications."
                ])
            }
            config.isTwoWay = true
        } else {
            config.isTwoWay = false
        }
        try keychain.savePairingConfig(config)
        self.pairingConfig = config
    }

    public func setErrorMessage(_ message: String?) {
        self.errorMessage = message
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
        guard let config = pairingConfig, config.isValid, let baseURL = config.baseURL,
              let certificate = config.receiverCertificate else {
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
            
            let isTwoWay = config.isTwoWay
            if isTwoWay && (config.calendarId == nil || config.calendarId?.isEmpty == true) {
                throw NSError(domain: "SyncReminders", code: 23, userInfo: [
                    NSLocalizedDescriptionKey: "Multiple lists share the name \"\(config.listName)\" or the list is not bound. Please tap 'Switch' to bind the specific list before syncing two-way."
                ])
            }

            // Fetch reminders from EventKit using bound calendarId when available
            self.syncProgress = "Reading \"\(config.listName)\"…"
            let (items, calendarFound, isWritable) = await eventKit.fetchReminders(
                in: config.listName,
                calendarId: config.calendarId,
                requireWritable: isTwoWay
            )

            guard calendarFound else {
                throw NSError(domain: "SyncReminders", code: 21, userInfo: [
                    NSLocalizedDescriptionKey: "List \"\(config.listName)\" was not found in Apple Reminders. To protect your Windows data, empty sync was prevented."
                ])
            }

            if isTwoWay && !isWritable {
                throw NSError(domain: "SyncReminders", code: 22, userInfo: [
                    NSLocalizedDescriptionKey: "List \"\(config.listName)\" is read-only and cannot be synced two-way. Please select a writable list or disable Two-Way Sync."
                ])
            }

            // Send to Schoolwork PC: send explicit two-way consent and bound calendarId
            self.syncProgress = "Connecting to \(config.host)…"
            let first = try await client.sendSync(
                baseURL: baseURL,
                pairingToken: config.pairingToken,
                certificate: certificate,
                listName: config.listName,
                calendarId: config.calendarId,
                twoWay: isTwoWay,
                items: items
            )
            
            var summary = first.summary
            if !first.edits.isEmpty {
                guard let calendarId = config.calendarId, config.isTwoWay,
                      first.edits.allSatisfy({ $0.calendarId == calendarId }) else {
                    throw SchoolworkClientError.calendarMismatch
                }
                func checkConsent() throws {
                    guard let current = pairingConfig, current.isTwoWay,
                          current.pairingToken == config.pairingToken,
                          current.calendarId == calendarId else {
                        throw SchoolworkClientError.invalidResponse("Pairing or two-way consent changed during sync.")
                    }
                }
                syncProgress = "Applying PC edits…"
                var results: [UUID: OperationOutcome] = [:]
                for edit in first.edits {
                    await Task.yield()
                    try checkConsent()
                    results.merge(ReminderWriteback.apply(edit)) { _, latest in latest }
                }
                try checkConsent()
                let saved = await eventKit.fetchReminders(in: config.listName, calendarId: calendarId,
                                                          requireWritable: true, fresh: true)
                try checkConsent()
                guard saved.calendarFound, saved.isWritable else {
                    throw SchoolworkClientError.invalidResponse("Could not verify the saved reminders. Sync again.")
                }
                let acknowledgment = try await client.sendSync(
                    baseURL: baseURL, pairingToken: config.pairingToken, certificate: certificate,
                    listName: config.listName, calendarId: calendarId, twoWay: true,
                    items: saved.items, outcomes: results)
                ReminderWriteback.forgetConfirmed(acknowledgment.confirmed)
                summary = acknowledgment.summary
                let waiting = results.count - acknowledgment.confirmed.count
                let conflicts = results.values.filter { $0 == .conflict }.count
                let unavailable = results.values.filter { $0 == .unavailable }.count
                let failed = results.values.filter { $0 == .failed }.count
                summary.message = "PC edits confirmed: \(acknowledgment.confirmed.count). Unconfirmed: \(waiting)."
                if waiting > 0 {
                    summary.message += " Conflicts: \(conflicts). Unavailable: \(unavailable). Save failures: \(failed)."
                }
            }

            // Update state: preserve any configuration changes (such as opt-out) made while sync was running.
            // Show a sync receipt only for the pairing and calendar that produced it.
            if var currentConfig = self.pairingConfig,
               currentConfig.pairingToken == config.pairingToken,
               currentConfig.calendarId == config.calendarId {
                currentConfig.lastSyncDate = Date()
                currentConfig.lastDeliveryId = summary.deliveryId
                try? keychain.savePairingConfig(currentConfig)
                self.pairingConfig = currentConfig
                self.lastResult = summary
            }
            self.syncProgress = "Done"
            
        } catch {
            self.errorMessage = error.localizedDescription
            self.syncProgress = ""
        }
        
        self.isSyncing = false
    }
}
