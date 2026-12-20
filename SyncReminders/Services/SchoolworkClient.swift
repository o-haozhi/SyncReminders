//
//  SchoolworkClient.swift
//  SyncReminders
//
//  Communicates with the Windows Schoolwork local HTTPS receiver.
//

import Foundation
import Security

public struct SyncResultSummary: Codable, Hashable, Sendable {
    public let ok: Bool
    public let deliveryId: String
    public let calendarId: String?
    public let added: Int
    public let updated: Int
    public let unchanged: Int
    public let deleted: Int
    public let timestamp: Date
    public let conflicts: Int?
    public var message: String
    
    public init(
        ok: Bool,
        deliveryId: String,
        calendarId: String? = nil,
        added: Int,
        updated: Int,
        unchanged: Int,
        deleted: Int,
        timestamp: Date = Date(),
        conflicts: Int? = nil,
        message: String = "Sync completed successfully"
    ) {
        self.ok = ok
        self.deliveryId = deliveryId
        self.calendarId = calendarId
        self.added = added
        self.updated = updated
        self.unchanged = unchanged
        self.deleted = deleted
        self.timestamp = timestamp
        self.conflicts = conflicts
        self.message = message
    }
}

public enum SchoolworkClientError: LocalizedError, Sendable {
    case invalidPairingCode
    case receiverIdentityMismatch
    case calendarMismatch
    case invalidBaseURL
    case connectionFailed
    case unauthorized // 401: bad token or list name mismatch
    case expiredOrUnknownTicket // 409
    case emptyListUnverified // 409: receiver requires populated list
    case linkReviewRequired // 409: legacy items need approval on PC
    case syncPaused // 503
    case serverUnavailable(Int)
    case invalidResponse(String)
    
    public var errorDescription: String? {
        switch self {
        case .invalidPairingCode:
            return "This pairing code is invalid, expired, or already used. Generate a fresh QR code in Schoolwork."
        case .receiverIdentityMismatch:
            return "The receiver certificate does not match your paired Schoolwork PC."
        case .calendarMismatch:
            return "Your PC expects a different Reminders list. Tap Verify List and choose the original account and list."
        case .invalidBaseURL:
            return "Invalid Schoolwork PC address or port."
        case .connectionFailed:
            return "Cannot reach Schoolwork PC. Ensure your PC is awake, Schoolwork is running, and both devices are on the same Wi-Fi."
        case .unauthorized:
            return "This connection expired or was revoked. Re-pair this list with a fresh QR code."
        case .expiredOrUnknownTicket:
            return "Sync ticket expired or was rejected. Retrying will obtain a fresh ticket."
        case .emptyListUnverified:
            return "Empty list rejected by Schoolwork PC. Your PC kept the previous copy. Check the list in Reminders and retry once it contains an item."
        case .linkReviewRequired:
            return "Legacy match review required. Please open Schoolwork on PC to review matching assignments."
        case .syncPaused:
            return "iPhone Sync is paused in Schoolwork settings on PC."
        case .serverUnavailable(let code):
            return "Schoolwork server error (\(code)). Check the list on your PC and retry."
        case .invalidResponse(let message):
            return "Invalid response from PC: \(message)"
        }
    }
}

struct ReminderCreate: Codable, Equatable, Sendable {
    let opId: UUID
    let originId: UUID
    let calendarId: String
    let title: String
    let dueDate: String?
    let dueTime: String?
    let completed: Bool

    var deadline: SyncDeadline { SyncDeadline(date: dueDate, time: dueTime) }

    static func validate(_ commands: [Self], calendar: String?, fresh: Bool) throws {
        guard commands.isEmpty || (fresh && Set(commands.map(\.opId)).count == commands.count
            && Set(commands.map(\.originId)).count == commands.count) else {
            throw SchoolworkClientError.invalidResponse("Unexpected creation request")
        }
        for command in commands {
            guard command.calendarId == calendar, !command.calendarId.isEmpty,
                  !command.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                throw SchoolworkClientError.invalidResponse("Invalid creation request")
            }
            _ = try command.deadline.components(timeZone: nil)
        }
    }
}

private final class ReceiverTrust: NSObject, URLSessionTaskDelegate, Sendable {
    private let certificate: Data
    private let host: String
    private let port: Int

    init(certificate: Data, host: String, port: Int) {
        self.certificate = certificate
        self.host = host
        self.port = port
    }

    func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge,
                    completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void) {
        let space = challenge.protectionSpace
        guard space.authenticationMethod == NSURLAuthenticationMethodServerTrust else {
            completionHandler(.performDefaultHandling, nil)
            return
        }
        guard space.host == host, space.port == port, let trust = space.serverTrust,
              let root = SecCertificateCreateWithData(nil, certificate as CFData),
              SecTrustSetAnchorCertificates(trust, [root] as CFArray) == errSecSuccess,
              SecTrustSetAnchorCertificatesOnly(trust, true) == errSecSuccess,
              SecTrustEvaluateWithError(trust, nil) else {
            completionHandler(.cancelAuthenticationChallenge, nil)
            return
        }
        completionHandler(.useCredential, URLCredential(trust: trust))
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

public final class SchoolworkClient: Sendable {
    public static let shared = SchoolworkClient()

    public init() {}

    private func makeSession(baseURL: URL, certificate: Data) throws -> URLSession {
        guard baseURL.scheme == "https", let host = baseURL.host, let port = baseURL.port else {
            throw SchoolworkClientError.invalidBaseURL
        }
        guard SecCertificateCreateWithData(nil, certificate as CFData) != nil else {
            throw SchoolworkClientError.invalidPairingCode
        }
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 15
        config.timeoutIntervalForResource = 30
        config.waitsForConnectivity = false
        let trust = ReceiverTrust(certificate: certificate, host: host, port: port)
        return URLSession(configuration: config, delegate: trust, delegateQueue: nil)
    }

    private func send(_ request: URLRequest, using session: URLSession) async throws -> (Data, HTTPURLResponse) {
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch let error as URLError where [
            .cancelled, .secureConnectionFailed, .serverCertificateUntrusted,
            .serverCertificateHasUnknownRoot, .serverCertificateHasBadDate, .serverCertificateNotYetValid
        ].contains(error.code) {
            throw SchoolworkClientError.receiverIdentityMismatch
        } catch {
            throw SchoolworkClientError.connectionFailed
        }
        guard let http = response as? HTTPURLResponse else {
            throw SchoolworkClientError.invalidResponse("No HTTP response received")
        }
        return (data, http)
    }

    public func redeemPairingCode(baseURL: URL, listName: String, code: String, certificate: Data) async throws -> String {
        let session = try makeSession(baseURL: baseURL, certificate: certificate)
        defer { session.finishTasksAndInvalidate() }
        var request = URLRequest(url: baseURL.appendingPathComponent("v1/pair"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONSerialization.data(withJSONObject: ["list_name": listName, "code": code])
        let (data, response) = try await send(request, using: session)
        if response.statusCode == 409 {
            throw SchoolworkClientError.invalidPairingCode
        }
        try handleCommonHTTPStatus(response.statusCode, data: data)
        guard let body = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              body["ok"] as? Bool == true, let token = body["pairing_token"] as? String, token.utf8.count == 64 else {
            throw SchoolworkClientError.invalidResponse("Missing pairing credential")
        }
        return token
    }

    // MARK: - Sync Execution
    func sendSync(
        baseURL: URL,
        pairingToken: String,
        certificate: Data,
        listName: String,
        calendarId: String? = nil,
        twoWay: Bool = false,
        items: [ExtractedReminderItem],
        createResults: [UUID: String] = [:],
        outcomes: [UUID: OperationOutcome]? = nil,
        fieldReview: Bool = false,
        requiresFields: Bool = false,
        actionReview: Bool = false,
        actionResults: [UUID: String] = [:],
        beforeUpload: @MainActor @Sendable () async throws -> Void
    ) async throws -> (summary: SyncResultSummary, edits: [ReminderEdits], confirmed: [UUID],
                       creates: [ReminderCreate], created: [UUID], reviews: Int,
                       action: ReminderAction?, actionConfirmed: [UUID], actionUnmatched: [UUID]) {
        let session = try makeSession(baseURL: baseURL, certificate: certificate)
        defer { session.finishTasksAndInvalidate() }
        
        // Step 1: Request Sync Ticket (/v1/sync-ticket)
        let ticketURL = baseURL.appendingPathComponent("v1/sync-ticket")
        var ticketReq = URLRequest(url: ticketURL)
        ticketReq.httpMethod = "POST"
        ticketReq.setValue("application/json", forHTTPHeaderField: "Content-Type")
        
        let ticketPayload: [String: String] = [
            "list_name": listName,
            "pairing_token": pairingToken
        ]
        ticketReq.httpBody = try JSONSerialization.data(withJSONObject: ticketPayload)
        
        let (ticketData, ticketHttp) = try await send(ticketReq, using: session)
        try handleCommonHTTPStatus(ticketHttp.statusCode, data: ticketData)
        
        guard let ticketJSON = try? JSONSerialization.jsonObject(with: ticketData) as? [String: Any],
              ticketJSON["ok"] as? Bool == true,
              let deliveryId = ticketJSON["delivery_id"] as? String, UUID(uuidString: deliveryId) != nil else {
            throw SchoolworkClientError.invalidResponse("Missing delivery_id in ticket response")
        }
        
        // Step 2: Format export text conforming to export.rs parser
        let exportText = try formatExportText(listName: listName, items: items)
        
        // Step 3: Send Snapshot (/v1/sync-text)
        let syncURL = baseURL.appendingPathComponent("v1/sync-text")
        var syncReq = URLRequest(url: syncURL)
        syncReq.httpMethod = "POST"
        syncReq.setValue("application/json", forHTTPHeaderField: "Content-Type")
        
        var syncPayload: [String: Any] = [
            "list_name": listName,
            "pairing_token": pairingToken,
            "two_way": twoWay,
            "delivery_id": deliveryId,
            "count": items.count,
            "export": exportText
        ]
        if let calId = calendarId, !calId.isEmpty {
            syncPayload["calendar_id"] = calId
        }
        if twoWay { syncPayload["writeback"] = true }
        let ticket = try JSONDecoder().decode(SyncTicket.self, from: ticketData)
        let fields = ticket.permitsFields(review: fieldReview, twoWay: twoWay, calendar: calendarId)
        guard fields || !requiresFields else {
            throw SchoolworkClientError.invalidResponse("Field support changed. Retry to reconcile edits.")
        }
        if fields { syncPayload["field_capable"] = true }
        let actions = fields && actionReview && ticket.action_capable == true
        guard actions || actionResults.isEmpty else {
            throw SchoolworkClientError.invalidResponse("Action support changed. Review saved actions on your PC.")
        }
        if actions {
            syncPayload["action_capable"] = true
            var versions: [String: String] = [:]
            var seen = Set<String>()
            for item in items {
                guard !item.id.isEmpty, seen.insert(item.id).inserted else {
                    throw SchoolworkClientError.invalidResponse("Cannot identify reminders uniquely.")
                }
                if !item.hasRecurrenceRules, let version = item.actionVersion, !version.isEmpty {
                    versions[item.id] = version
                }
            }
            syncPayload["action_versions"] = versions
            if !actionResults.isEmpty {
                syncPayload["action_results"] = Dictionary(uniqueKeysWithValues:
                    actionResults.map { ($0.key.uuidString.lowercased(), $0.value) })
            }
        }
        let capable = twoWay && calendarId?.isEmpty == false && ticket.create_capable == true
        if capable {
            syncPayload["create_capable"] = true
            if !createResults.isEmpty {
                syncPayload["create_results"] = Dictionary(uniqueKeysWithValues:
                    createResults.map { ($0.key.uuidString.lowercased(), $0.value) })
            }
        }
        if let outcomes {
            syncPayload["outcomes"] = Dictionary(uniqueKeysWithValues: outcomes.map { ($0.key.uuidString, $0.value.rawValue) })
        }
        syncReq.httpBody = try JSONSerialization.data(withJSONObject: syncPayload)
        
        // A ticket request suspends, so the user may have withdrawn permission
        // or removed this list since we fetched its snapshot.
        try await beforeUpload()
        let (syncData, syncHttp) = try await send(syncReq, using: session)
        try handleCommonHTTPStatus(syncHttp.statusCode, data: syncData)
        
        struct Reply: Decodable {
            let ok: Bool
            let delivery_id: String
            let added: Int
            let updated: Int
            let unchanged: Int
            let deleted: Int
            let edits: [ReminderEdits]?
            let confirmed: [UUID]?
            let creates: [ReminderCreate]?
            let created: [UUID]?
            let create_reviews: Int?
            let action: ReminderAction?
            let action_confirmed: [UUID]?
            let action_unmatched: [UUID]?
            let conflicts: Int?
        }
        guard let reply = try? JSONDecoder().decode(Reply.self, from: syncData),
              reply.ok, reply.delivery_id == deliveryId,
              [reply.added, reply.updated, reply.unchanged, reply.deleted, reply.conflicts ?? 0].allSatisfy({ $0 >= 0 }) else {
            throw SchoolworkClientError.invalidResponse("Could not verify this delivery. Retry this list.")
        }
        let receipts = reply.action_confirmed ?? []
        let unmatched = reply.action_unmatched ?? []
        let reported = receipts + unmatched
        guard Set(reported).count == reported.count,
              reported.allSatisfy({ actions && actionResults[$0] != nil }),
              reply.action == nil || (actions && outcomes == nil) else {
            throw SchoolworkClientError.invalidResponse("Unexpected action or receipt. Review deletes and moves on your PC.")
        }
        let creates = reply.creates ?? []
        let created = reply.created ?? []
        let reviews = reply.create_reviews ?? 0
        try ReminderCreate.validate(creates, calendar: calendarId, fresh: capable && outcomes == nil)
        guard reviews >= 0, Set(created).count == created.count,
              created.allSatisfy({ capable && createResults[$0] != nil }) else {
            throw SchoolworkClientError.invalidResponse("Unexpected creation receipt")
        }
        let confirmed = reply.confirmed ?? []
        let edits = reply.edits ?? []
        try ReminderEdits.validateFields(edits, enabled: fields)
        guard Set(confirmed).count == confirmed.count,
              confirmed.allSatisfy({ outcomes?[$0] != nil }),
              edits.isEmpty || (twoWay && outcomes == nil) else {
            throw SchoolworkClientError.invalidResponse("Unexpected edit receipt. Retry this list.")
        }
        let summary = SyncResultSummary(
            ok: true,
            deliveryId: deliveryId,
            calendarId: calendarId,
            added: reply.added,
            updated: reply.updated,
            unchanged: reply.unchanged,
            deleted: reply.deleted,
            timestamp: Date(),
            conflicts: reply.conflicts,
            message: "\(reply.added) added, \(reply.updated) updated, \(reply.unchanged) unchanged, \(reply.deleted) deleted."
        )
        return (summary, edits, confirmed, creates, created, reviews, reply.action, receipts, unmatched)
    }

    private func handleCommonHTTPStatus(_ code: Int, data: Data) throws {
        if (200...299).contains(code) { return }
        
        var serverReason = "HTTP \(code)"
        if let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let errorStr = json["error"] as? String {
            serverReason = errorStr
        }
        
        switch code {
        case 401:
            throw SchoolworkClientError.unauthorized
        case 409:
            if serverReason == "expired_or_unknown_ticket" {
                throw SchoolworkClientError.expiredOrUnknownTicket
            } else if serverReason == "empty_list_unverified" {
                throw SchoolworkClientError.emptyListUnverified
            } else if serverReason == "link_review_required" {
                throw SchoolworkClientError.linkReviewRequired
            } else if serverReason == "calendar_mismatch" {
                throw SchoolworkClientError.calendarMismatch
            }
            throw SchoolworkClientError.serverUnavailable(code)
        case 503:
            if serverReason == "sync_paused" {
                throw SchoolworkClientError.syncPaused
            }
            throw SchoolworkClientError.serverUnavailable(code)
        default:
            throw SchoolworkClientError.serverUnavailable(code)
        }
    }
    
    // MARK: - Export Formatter
    /// Version 2 frames free text as JSON strings so embedded newlines, field
    /// names and literal row separators cannot change the snapshot structure.
    public func formatExportText(listName: String, items: [ExtractedReminderItem]) throws -> String {
        let encoder = JSONEncoder()
        func quoted(_ value: String) throws -> String {
            String(decoding: try encoder.encode(value), as: UTF8.self)
        }
        var lines = ["Schoolwork export v2"]

        let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        
        for item in items {
            lines.append("---\n   id: \(item.id)")
            lines.append("   title: \(try quoted(item.title))")
            lines.append("   list: \(listName.trimmingCharacters(in: .whitespacesAndNewlines))")
            
            // Format due date: e.g. "29 Nov 2026 at 5:15 PM"
            if let dc = item.dueDateComponents,
               let year = dc.year, let month = dc.month, let day = dc.day,
               month >= 1 && month <= 12 {
                let monthStr = months[month - 1]
                let hour = dc.hour ?? 0
                let minute = dc.minute ?? 0
                let isPM = hour >= 12
                let displayHour = hour == 0 ? 12 : (hour > 12 ? hour - 12 : hour)
                let period = isPM ? "PM" : "AM"
                lines.append(String(format: "   due: %d %@ %04d at %d:%02d %@", day, monthStr, year, displayHour, minute, period))
            } else {
                lines.append("   due: ")
            }
            
            lines.append("   completed: \(item.isCompleted ? "Yes" : "No")")
            
            // Format creation date: e.g. "28/11/26, 3:53:33 PM GMT+9"
            if let createdDate = item.creationDate {
                let cal = Calendar(identifier: .gregorian)
                let cDay = cal.component(.day, from: createdDate)
                let cMonth = cal.component(.month, from: createdDate)
                let cYear = cal.component(.year, from: createdDate) % 100
                let cHour = cal.component(.hour, from: createdDate)
                let cMin = cal.component(.minute, from: createdDate)
                let cSec = cal.component(.second, from: createdDate)
                let cIsPM = cHour >= 12
                let cDispHour = cHour == 0 ? 12 : (cHour > 12 ? cHour - 12 : cHour)
                let cPeriod = cIsPM ? "PM" : "AM"

                let tz = TimeZone.current
                let secondsOffset = tz.secondsFromGMT(for: createdDate)
                let sign = secondsOffset >= 0 ? "+" : "-"
                let absSeconds = abs(secondsOffset)
                let offsetHours = absSeconds / 3600
                let offsetMins = (absSeconds % 3600) / 60
                let tzString: String
                if offsetMins > 0 {
                    tzString = String(format: "GMT%@%d:%02d", sign, offsetHours, offsetMins)
                } else {
                    tzString = String(format: "GMT%@%d", sign, offsetHours)
                }

                lines.append(String(format: "   created: %d/%d/%02d, %d:%02d:%02d %@ %@", cDay, cMonth, cYear, cDispHour, cMin, cSec, cPeriod, tzString))
            } else {
                lines.append("   created: unknown")
            }
            
            lines.append("   notes: \(try quoted(item.notes))")

            // Flag
            lines.append("   flag: \(item.isFlagged ? "Yes" : "No")")
            
            // Priority
            lines.append("   priority: \(item.schoolworkPriority)")
            
            // Tags (include Schoolwork-midnight tag if midnight deadline was set)
            var tagList = item.tags.filter { $0.caseInsensitiveCompare("Schoolwork-midnight") != .orderedSame }
            if SyncDeadline(item.dueDateComponents).time == "00:00:00" {
                tagList.append("Schoolwork-midnight")
            }
            lines.append("   tags: \(tagList.joined(separator: ", "))")
            
            lines.append("   parent: ")
            
            let subtasks = item.subtaskTitles.joined(separator: "\n")
            lines.append("   subtask: \(try quoted(subtasks))")
            lines.append("   recurring: \(item.hasRecurrenceRules ? "Yes" : "No")")
        }
        
        return lines.joined(separator: "\n")
    }
}
