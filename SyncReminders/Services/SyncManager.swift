//
//  SyncManager.swift
//  SyncReminders
//

import Foundation
import Combine

struct PairingProposal {
    let choices: [ReminderListInfo]
    fileprivate let candidate: PairingConfig
    fileprivate let original: PairingConfig?
    var isReplacement: Bool { original != nil }
    var listName: String { candidate.listName }
    var host: String { candidate.host }
    var port: Int { candidate.port }
}

struct ListSyncAttempt {
    enum State { case running, success, attention, failed, skipped }
    let state: State
    let message: String
    var summary: SyncResultSummary? = nil
}

private struct SyncIssue: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
    static let permission = SyncIssue("Allow full Reminders access in Settings, then retry.")
    static let missing = SyncIssue("Could not verify the original list. Restore it in Reminders and retry.")
    static let readOnly = SyncIssue("This list is read-only. Turn off two-way sync and retry.")
    static let changed = SyncIssue("The pairing or consent changed. Retry to reconcile any saved edits.")
    static let busy = SyncIssue("Wait for the current operation to finish, then try again.")
    static let storage = SyncIssue("Could not save connections. Unlock your phone and retry.")
}

@MainActor
public final class SyncManager: ObservableObject {
    public static let shared = SyncManager()

    @Published var fieldReviewEnabled = false {
        didSet { if !fieldReviewEnabled { actionReviewEnabled = false } }
    }
    @Published var actionReviewEnabled = false
    struct UnmatchedActions: Identifiable, Equatable {
        let id = UUID()
        let pairing: PairingConfig
        let operations: Set<UUID>
    }

    @Published private(set) var unmatchedActions: [String: UnmatchedActions] = [:]
    @Published private(set) var pairings: [PairingConfig] = [] {
        didSet {
            // Invalidate outstanding dialogs across receipt updates. A different
            // binding or credential needs its own receipt before manual archival.
            for (name, notice) in unmatchedActions {
                guard let current = pairings.first(where: { $0.listName == name }) else {
                    unmatchedActions[name] = nil
                    continue
                }
                var previous = notice.pairing
                previous.lastSyncDate = current.lastSyncDate
                previous.lastDeliveryId = current.lastDeliveryId
                previous.isTwoWay = current.isTwoWay
                guard previous == current else {
                    unmatchedActions[name] = nil
                    continue
                }
                if current != notice.pairing {
                    unmatchedActions[name] = UnmatchedActions(pairing: current, operations: notice.operations)
                }
            }
        }
    }

    func archiveUnmatched(_ notice: UnmatchedActions) throws {
        guard !isSyncing, !redeeming else { throw SyncIssue.busy }
        let config = notice.pairing
        let name = config.listName
        try checkCurrent(config)
        guard unmatchedActions[name] == notice, config.isTwoWay, config.calendarRecovery == nil else {
            throw SyncIssue.changed
        }
        let pending = try ReminderWriteback.actionProofs(config)
        guard notice.operations.isSubset(of: pending.keys) else { throw SyncIssue.changed }
        try ReminderWriteback.acknowledgeActions(Array(notice.operations), for: config)
        unmatchedActions[name] = nil
        attempts[name] = nil
    }
    @Published private(set) var pendingOptOuts: Set<String> = []
    @Published private(set) var attempts: [String: ListSyncAttempt] = [:]
    @Published private(set) var authStatus: EventKitAuthStatus = .notDetermined
    @Published private(set) var availableLists: [ReminderListInfo] = []
    @Published private(set) var isSyncing = false
    @Published private(set) var syncProgress = ""
    @Published private(set) var errorMessage: String?

    private let keychain = KeychainService.shared
    private let eventKit = EventKitService.shared
    private let client = SchoolworkClient.shared
    private var redeeming = false
    private var loaded = false

    private init() {
        loadIfNeeded()
        Task { await refreshAuthAndLists() }
    }

    private func loadIfNeeded() {
        guard !loaded else { return }
        do {
            let record = try keychain.loadPairings()
            pairings = record.pairings
            loaded = true
            errorMessage = record.migrationPending
                ? "Your existing pairing is available. The storage upgrade will retry on the next save."
                : nil
        } catch {
            // Never overwrite a locked, damaged or unsupported record with a new one.
            errorMessage = "Could not read saved connections. Unlock your phone and reopen the app."
        }
    }

    private func persist(_ updated: [PairingConfig]) throws {
        guard loaded else { throw SyncIssue.storage }
        do { try keychain.savePairings(updated) }
        catch { throw SyncIssue.storage }
        pairings = updated
        // Every save replaces the whole collection, including any pending opt-outs.
        pendingOptOuts.removeAll()
    }

    func setErrorMessage(_ message: String?) { errorMessage = message }

    func refreshAuthAndLists() async {
        loadIfNeeded()
        // Sync also refreshes access before uploading. Retry even if the PC is offline.
        if !pendingOptOuts.isEmpty { try? persist(pairings) }
        let status = await eventKit.currentStatus()
        authStatus = status
        if status == .fullAccess {
            availableLists = await eventKit.fetchAvailableLists()
        } else {
            availableLists = []
        }
    }

    func requestRemindersAccess() async -> Bool {
        _ = try? await eventKit.requestAccess()
        await refreshAuthAndLists()
        if authStatus != .fullAccess { errorMessage = SyncIssue.permission.errorDescription }
        return authStatus == .fullAccess
    }

    private func requireAccess() async throws {
        await refreshAuthAndLists()
        if authStatus == .notDetermined { _ = await requestRemindersAccess() }
        guard authStatus == .fullAccess else { throw SyncIssue.permission }
    }

    private func validateReceiver(_ candidate: PairingConfig) throws {
        guard loaded else { throw SyncIssue.storage }
        if let receiver = pairings.first, !candidate.sharesReceiver(with: receiver) {
            throw SyncIssue("This code uses a different PC address or certificate. Use your paired PC, or remove all connections before switching PCs.")
        }
        if pairings.contains(where: {
            $0.listName.lowercased() == candidate.listName.lowercased()
                && !$0.listName.utf8.elementsEqual(candidate.listName.utf8)
        }) {
            throw SyncIssue("Use the exact Windows list name, including capitalization, or a distinct name for a new list.")
        }
    }

    private func requireUnused(_ id: String, for name: String) throws {
        guard !id.isEmpty, !pairings.contains(where: { $0.listName != name && $0.boundID == id }) else {
            throw SyncIssue("This calendar is already connected. Choose another Reminders list.")
        }
    }

    private func matches(_ list: ReminderListInfo, name: String, original: PairingConfig?) -> Bool {
        if let id = original?.boundID { return id == list.id }
        return list.title.trimmingCharacters(in: .whitespacesAndNewlines) == name
    }

    func preparePairing(content: String) async throws -> PairingProposal {
        struct Payload: Decodable {
            let version: Int
            let host: String
            let port: Int
            let list: String
            let code: String
            let certificate: Data
        }
        guard content.utf8.count <= 4096,
              let payload = try? JSONDecoder().decode(Payload.self, from: Data(content.utf8)),
              payload.version == 1 else { throw SchoolworkClientError.invalidPairingCode }
        let candidate = PairingConfig(host: payload.host, port: payload.port, listName: payload.list,
                                      pairingToken: payload.code, receiverCertificate: payload.certificate)
        guard candidate.isValid, candidate.listName == payload.list, candidate.pairingToken == payload.code else {
            throw SchoolworkClientError.invalidPairingCode
        }
        try await requireAccess()
        try validateReceiver(candidate)
        let original = pairings.first { $0.listName == candidate.listName }
        let choices = availableLists.filter { matches($0, name: candidate.listName, original: original) }
        guard !choices.isEmpty else {
            if original?.boundID != nil { throw SyncIssue.missing }
            throw SyncIssue("No matching Reminders list. Check the exact name on your PC and phone.")
        }
        if choices.count == 1 { try requireUnused(choices[0].id, for: candidate.listName) }
        return PairingProposal(choices: choices, candidate: candidate, original: original)
    }

    func completePairing(_ proposal: PairingProposal, calendarId: String, replaceExisting: Bool) async throws {
        guard !redeeming, !isSyncing else { throw SyncIssue.busy }
        redeeming = true
        defer { redeeming = false }
        try await requireAccess()
        var candidate = proposal.candidate
        try validateReceiver(candidate)
        let index = pairings.firstIndex { $0.listName == candidate.listName }
        guard proposal.original == index.map({ pairings[$0] }),
              proposal.isReplacement == replaceExisting else {
            throw SyncIssue("Review and confirm the replacement before pairing again.")
        }
        guard proposal.choices.contains(where: { $0.id == calendarId }),
              availableLists.contains(where: {
                  $0.id == calendarId && matches($0, name: candidate.listName, original: proposal.original)
              }) else { throw SyncIssue.missing }
        try requireUnused(calendarId, for: candidate.listName)
        guard let url = candidate.baseURL, let certificate = candidate.receiverCertificate else {
            throw SchoolworkClientError.invalidPairingCode
        }
        candidate.calendarRecovery = proposal.original?.calendarRecovery
        candidate.calendarId = calendarId
        candidate.lastSyncDate = proposal.original?.lastSyncDate
        candidate.lastDeliveryId = proposal.original?.lastDeliveryId
        do {
            candidate.pairingToken = try await client.redeemPairingCode(
                baseURL: url, listName: candidate.listName, code: candidate.pairingToken, certificate: certificate)
            var updated = pairings
            if let index { updated[index] = candidate } else { updated.append(candidate) }
            try persist(updated)
        } catch SchoolworkClientError.receiverIdentityMismatch {
            throw SchoolworkClientError.receiverIdentityMismatch
        } catch {
            // Redemption can rotate the Windows token even if its reply is lost.
            throw SyncIssue("Pairing did not finish. Generate a fresh QR on your PC and re-pair just this list.")
        }
        attempts[candidate.listName] = nil
        errorMessage = nil
    }

    func verificationChoices(for original: PairingConfig) -> [ReminderListInfo] {
        guard original.boundID == nil || original.calendarRecovery == .mismatch else { return [] }
        return availableLists.filter {
            $0.id != original.boundID && matches($0, name: original.listName, original: nil)
        }
    }

    func setPairedList(_ list: ReminderListInfo, for original: PairingConfig) async throws {
        let listName = original.listName
        try await requireAccess()
        guard !redeeming, !isSyncing else { throw SyncIssue.busy }
        try checkCurrent(original)
        guard let index = pairings.firstIndex(of: original),
              verificationChoices(for: original).contains(list) else { throw SyncIssue.missing }
        try requireUnused(list.id, for: listName)
        var updated = pairings
        updated[index].calendarId = list.id
        if original.calendarRecovery == .mismatch { updated[index].calendarRecovery = .awaitingSync }
        updated[index].isTwoWay = false
        try persist(updated)
        attempts[listName] = nil
    }

    func setTwoWayOptIn(_ enabled: Bool, listName: String) async throws {
        if enabled {
            guard !redeeming, !isSyncing else { throw SyncIssue.busy }
            guard let original = pairings.first(where: { $0.listName == listName }) else { throw SyncIssue.changed }
            try await requireAccess()
            guard !redeeming, !isSyncing else { throw SyncIssue.busy }
            try checkCurrent(original)
            guard original.calendarRecovery == nil else {
                throw SyncIssue("Verify the original list and sync it successfully before enabling two-way sync.")
            }
        }
        guard let index = pairings.firstIndex(where: { $0.listName == listName }) else { throw SyncIssue.changed }
        if enabled {
            guard let list = availableLists.first(where: { $0.id == pairings[index].boundID }) else {
                throw SyncIssue.missing
            }
            guard list.isWritable else { throw SyncIssue.readOnly }
        }
        var updated = pairings
        updated[index].isTwoWay = enabled
        do { try persist(updated) }
        catch {
            if !enabled {
                pairings = updated
                pendingOptOuts.insert(listName)
            }
            throw error
        }
    }

    func unpair(listName: String) throws {
        guard !redeeming else { throw SyncIssue.busy }
        try persist(pairings.filter { $0.listName != listName })
        attempts[listName] = nil
    }

    // MARK: - Sequential foreground sync

    func triggerSync(only listName: String? = nil) async {
        guard !isSyncing, !redeeming else { return }
        let names = pairings.map(\.listName).filter { listName == nil || $0 == listName }
        guard !names.isEmpty else { return }
        isSyncing = true
        errorMessage = nil
        defer {
            syncProgress = ""
            isSyncing = false
        }
        for name in names { attempts[name] = nil }
        var stopped: String?
        for (offset, name) in names.enumerated() {
            guard let config = pairings.first(where: { $0.listName == name }) else { continue }
            if let stopped {
                attempts[name] = ListSyncAttempt(state: .skipped, message: stopped)
                continue
            }
            syncProgress = "\(offset + 1) of \(names.count) · \(name)"
            attempts[name] = ListSyncAttempt(state: .running, message: "Checking Reminders access…")
            do {
                try await requireAccess()
                let attempt = try await sync(config)
                try checkCurrent(config)
                guard let index = pairings.firstIndex(of: config), let summary = attempt.summary else {
                    throw SyncIssue.changed
                }
                var updated = pairings
                updated[index].calendarRecovery = nil
                updated[index].lastSyncDate = summary.timestamp
                updated[index].lastDeliveryId = summary.deliveryId
                do {
                    try persist(updated)
                    attempts[name] = attempt
                } catch {
                    attempts[name] = ListSyncAttempt(state: .attention,
                        message: "\(attempt.message) Unlock your phone and retry to save the receipt.", summary: summary)
                }
            } catch {
                // Only the receiver's 409 authorizes a new choice. Local edit
                // validation failures never change the binding or consent.
                if let failure = error as? SchoolworkClientError, case .calendarMismatch = failure,
                   let index = pairings.firstIndex(of: config) {
                    var updated = pairings
                    updated[index].calendarRecovery = .mismatch
                    updated[index].isTwoWay = false
                    do { try persist(updated) }
                    catch {
                        pairings = updated
                        pendingOptOuts.insert(name)
                    }
                    attempts[name] = ListSyncAttempt(state: .failed, message: failure.localizedDescription)
                    continue
                }
                let status = await eventKit.currentStatus()
                authStatus = status
                let message: String
                if status != .fullAccess {
                    availableLists = []
                    message = SyncIssue.permission.localizedDescription
                    stopped = message
                } else if Task.isCancelled {
                    message = "Sync interrupted. Retry this list."
                    stopped = message
                } else if let failure = error as? SchoolworkClientError {
                    message = failure.localizedDescription
                    switch failure {
                    case .receiverIdentityMismatch, .connectionFailed, .syncPaused, .invalidBaseURL:
                        stopped = message
                    default: break
                    }
                } else {
                    message = (error as? SyncIssue)?.errorDescription ?? "Sync did not finish. Retry this list."
                }
                guard let current = pairings.first(where: { $0.listName == name }) else { continue }
                attempts[name] = ListSyncAttempt(state: .failed,
                    message: current == config ? message : SyncIssue.changed.localizedDescription)
            }
        }
    }

    private func checkCurrent(_ config: PairingConfig) throws {
        try Task.checkCancellation()
        // Match the entire captured pairing, including its credential and consent.
        // An opt-in or replacement cannot begin while a sync is running.
        guard pairings.contains(config) else { throw SyncIssue.changed }
    }

    private func verifyCalendar(_ config: PairingConfig) async throws {
        let status = await eventKit.currentStatus()
        guard status == .fullAccess else { throw SyncIssue.permission }
        let lists = await eventKit.fetchAvailableLists()
        try checkCurrent(config)
        guard let list = lists.first(where: { $0.id == config.boundID }) else { throw SyncIssue.missing }
        if config.isTwoWay && !list.isWritable { throw SyncIssue.readOnly }
    }

    private func sync(_ config: PairingConfig) async throws -> ListSyncAttempt {
        let name = config.listName
        if config.calendarRecovery == .mismatch {
            throw SyncIssue(SchoolworkClientError.calendarMismatch.localizedDescription)
        }
        guard let calendarID = config.boundID else {
            throw SyncIssue("Choose and verify the matching Reminders list before syncing.")
        }
        guard let url = config.baseURL, let certificate = config.receiverCertificate else {
            throw SchoolworkClientError.invalidBaseURL
        }
        try checkCurrent(config)
        attempts[name] = ListSyncAttempt(state: .running, message: "Reading reminders…")
        let review = fieldReviewEnabled && config.isTwoWay && config.calendarRecovery == nil
        let actions = review && actionReviewEnabled
        let connections = pairings
        let checkConsent: @MainActor @Sendable () throws -> Void = {
            try self.checkCurrent(config)
            if review && !self.fieldReviewEnabled { throw SyncIssue.changed }
            if actions && (!self.actionReviewEnabled || self.pairings != connections) { throw SyncIssue.changed }
        }
        let verifyUpload: @MainActor @Sendable () async throws -> Void = {
            try await self.verifyCalendar(config)
            try checkConsent()
        }
        let snapshot = await eventKit.fetchReminders(in: name, calendarId: calendarID,
                                                       requireWritable: config.isTwoWay, fresh: true)
        try checkConsent()
        guard snapshot.calendarFound else { throw SyncIssue.missing }
        if config.isTwoWay && !snapshot.isWritable { throw SyncIssue.readOnly }
        attempts[name] = ListSyncAttempt(state: .running, message: "Sending to PC…")
        let proofs = actions ? try ReminderWriteback.verifiedActionProofs(config, connections: connections) : [:]
        let first = try await client.sendSync(
            baseURL: url, pairingToken: config.pairingToken, certificate: certificate,
            listName: name, calendarId: calendarID, twoWay: config.isTwoWay, items: snapshot.items,
            createResults: try ReminderWriteback.proofs(config, items: snapshot.items),
            fieldReview: review, actionReview: actions, actionResults: proofs, beforeUpload: verifyUpload)
        try await verifyUpload()

        let manual = SyncIssue("Could not verify a delete or move. Check both Reminders and your PC before retrying.")
        func accept(_ ids: [UUID], unmatched: [UUID], sent: [UUID: String]) throws {
            let reported = ids + unmatched
            guard Set(reported).count == reported.count,
                  reported.allSatisfy({ sent[$0] != nil }) else { throw manual }
            if !ids.isEmpty { try ReminderWriteback.acknowledgeActions(ids, for: config) }
            if !reported.isEmpty {
                var outstanding = unmatchedActions[name]?.operations ?? []
                outstanding.subtract(ids)
                outstanding.formUnion(unmatched)
                unmatchedActions[name] = outstanding.isEmpty ? nil :
                    UnmatchedActions(pairing: config, operations: outstanding)
            }
        }
        try accept(first.actionConfirmed, unmatched: first.actionUnmatched, sent: proofs)
        var needsReview = proofs.values.contains("review")
        var pendingActions = Set(proofs.keys).subtracting(first.actionConfirmed)
        var destination: PairingConfig?
        if let command = first.action {
            let matches = snapshot.items.filter { $0.id == command.externalId }
            guard actions, proofs[command.opId] == nil, command.calendarId == calendarID,
                  !command.externalId.isEmpty, !command.version.isEmpty,
                  matches.count == 1, !matches[0].hasRecurrenceRules,
                  matches[0].actionVersion == command.version,
                  !first.edits.contains(where: { $0.externalId == command.externalId }) else { throw manual }
            switch command.kind {
            case "delete":
                guard command.destinationCalendarId == nil else { throw manual }
            case "move":
                guard let target = command.destinationCalendarId, !target.isEmpty, target != calendarID else { throw manual }
                let candidates = connections.filter { $0.boundID == target }
                guard candidates.count == 1, let other = candidates.first,
                      other.isTwoWay, other.calendarRecovery == nil, other.isValid,
                      config.sharesReceiver(with: other) else { throw manual }
                destination = other
            default: throw manual
            }
        }
        try ReminderWriteback.acknowledge(first.created, for: config)
        var reviews = first.reviews
        var summary = first.summary
        var waiting = 0
        var localConflicts = 0
        if first.action != nil || !first.edits.isEmpty || !first.creates.isEmpty {
            let eligible = Set(snapshot.items.filter { !$0.hasRecurrenceRules }.map(\.id))
            guard config.isTwoWay, first.edits.allSatisfy({
                $0.calendarId == calendarID && eligible.contains($0.externalId)
            }) else { throw SyncIssue("PC edits did not match eligible reminders in this list. Review them on your PC.") }
            attempts[name] = ListSyncAttempt(state: .running, message: "Applying PC edits…")
            var results: [UUID: OperationOutcome] = [:]
            for command in first.creates {
                await Task.yield()
                try checkConsent()
                try ReminderWriteback.create(command, for: config) { try checkConsent() }
            }
            for edit in first.edits {
                let outcomes = try await ReminderWriteback.apply(edit, fieldsEnabled: review) {
                    try checkConsent()
                }
                results.merge(outcomes) { _, latest in latest }
                if outcomes.values.contains(.conflict) { localConflicts += 1 }
            }
            try checkConsent()
            if let command = first.action {
                if let destination {
                    try await verifyCalendar(destination)
                    try checkConsent()
                }
                try await verifyUpload()
                do {
                    let outcome = try await ReminderWriteback.performAction(command, for: config,
                        destination: destination, checkConsent: checkConsent)
                    try checkConsent()
                    if outcome == "review" { needsReview = true }
                } catch {
                    try checkConsent()
                    throw manual
                }
            }
            attempts[name] = ListSyncAttempt(state: .running, message: "Verifying saved edits…")
            let saved = await eventKit.fetchReminders(in: name, calendarId: calendarID,
                                                       requireWritable: true, fresh: true)
            try checkConsent()
            guard saved.calendarFound else { throw SyncIssue.missing }
            guard saved.isWritable else { throw SyncIssue.readOnly }
            let savedProofs = actions ? try ReminderWriteback.verifiedActionProofs(config, connections: connections) : [:]
            if let command = first.action {
                guard !saved.items.isEmpty, savedProofs[command.opId] != nil else { throw manual }
            }
            let acknowledgment = try await client.sendSync(
                baseURL: url, pairingToken: config.pairingToken, certificate: certificate,
                listName: name, calendarId: calendarID, twoWay: true, items: saved.items,
                createResults: try ReminderWriteback.proofs(config, items: saved.items), outcomes: results,
                fieldReview: review, requiresFields: first.edits.contains { $0.pending.hasFields },
                actionReview: actions, actionResults: savedProofs, beforeUpload: verifyUpload)
            try await verifyUpload()
            guard acknowledgment.action == nil else { throw manual }
            try accept(acknowledgment.actionConfirmed, unmatched: acknowledgment.actionUnmatched, sent: savedProofs)
            pendingActions = Set(savedProofs.keys).subtracting(acknowledgment.actionConfirmed)
            needsReview = needsReview || savedProofs.values.contains("review")
            try ReminderWriteback.acknowledge(acknowledgment.created, for: config)
            let accepted = Set(acknowledgment.created)
            reviews = max(acknowledgment.reviews, first.creates.filter { !accepted.contains($0.opId) }.count)
            ReminderWriteback.forgetConfirmed(acknowledgment.confirmed)
            waiting = results.count - acknowledgment.confirmed.count
            // Display changes from the first import and the final delivery receipt.
            let receipt = acknowledgment.summary
            summary = SyncResultSummary(ok: true, deliveryId: receipt.deliveryId, calendarId: calendarID,
                added: summary.added, updated: summary.updated, unchanged: summary.unchanged,
                deleted: summary.deleted, timestamp: receipt.timestamp, conflicts: receipt.conflicts,
                message: "\(summary.message) PC edits confirmed: \(acknowledgment.confirmed.count).")
        }
        let conflicts = max(summary.conflicts ?? 0, localConflicts)
        if waiting > 0 { summary.message += " Unconfirmed edits: \(waiting). Check Reminders and retry." }
        if conflicts > 0 { summary.message += " Review \(conflicts) conflicting or missing reminders on your PC." }
        if reviews > 0 { summary.message += " Review \(reviews) unconfirmed creations on your PC." }
        if needsReview { summary.message += " Check the delete or move in Reminders and review it on your PC." }
        if let notice = unmatchedActions[name] {
            needsReview = true
            pendingActions.subtract(notice.operations)
            summary.message += " Your PC could not match \(notice.operations.count) delete or move results. Check this list manually."
        }
        if !pendingActions.isEmpty { summary.message += " Unconfirmed deletes or moves: \(pendingActions.count). Retry sync." }
        return ListSyncAttempt(state: needsReview || !pendingActions.isEmpty || reviews > 0 || waiting > 0 || conflicts > 0 ? .attention : .success,
                               message: summary.message, summary: summary)
    }
}
