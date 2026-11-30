//
//  SchoolworkClient.swift
//  SyncReminders
//
//  Phase 2 & 3: Communicates with Windows Schoolwork HTTPS Receiver.
//

import Foundation

public struct SyncResultSummary: Sendable {
    public let ok: Bool
    public let deliveryId: String
    public let added: Int
    public let updated: Int
    public let unchanged: Int
    public let deleted: Int
    public let message: String
}

public actor SchoolworkClient {
    public static let shared = SchoolworkClient()
    
    public func sendSync(
        baseURL: URL,
        pairingToken: String,
        listName: String,
        items: [ExtractedReminderItem]
    ) async throws -> SyncResultSummary {
        // Step 1: Request Sync Ticket (/v1/sync-ticket)
        let ticketURL = baseURL.appendingPathComponent("v1/sync-ticket")
        var ticketReq = URLRequest(url: ticketURL)
        ticketReq.httpMethod = "POST"
        ticketReq.setValue("application/json", forHTTPHeaderField: "Content-Type")
        
        let ticketBody: [String: String] = [
            "list_name": listName,
            "pairing_token": pairingToken
        ]
        ticketReq.httpBody = try JSONSerialization.data(withJSONObject: ticketBody)
        
        let session = URLSession(configuration: .ephemeral)
        let (ticketData, ticketResp) = try await session.data(for: ticketReq)
        guard let httpResp = ticketResp as? HTTPURLResponse, httpResp.statusCode == 200 else {
            throw NSError(domain: "SyncReminders", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to get sync ticket from Schoolwork PC"])
        }
        
        guard let ticketJSON = try JSONSerialization.jsonObject(with: ticketData) as? [String: Any],
              let deliveryId = ticketJSON["delivery_id"] as? String else {
            throw NSError(domain: "SyncReminders", code: 2, userInfo: [NSLocalizedDescriptionKey: "Invalid ticket response format"])
        }
        
        // Step 2: Format text export matching Schoolwork export parser
        let exportText = formatExportText(listName: listName, items: items)
        
        // Step 3: Post Snapshot (/v1/sync-text)
        let syncURL = baseURL.appendingPathComponent("v1/sync-text")
        var syncReq = URLRequest(url: syncURL)
        syncReq.httpMethod = "POST"
        syncReq.setValue("application/json", forHTTPHeaderField: "Content-Type")
        
        let syncBody: [String: Any] = [
            "list_name": listName,
            "pairing_token": pairingToken,
            "delivery_id": deliveryId,
            "count": items.count,
            "export": exportText
        ]
        syncReq.httpBody = try JSONSerialization.data(withJSONObject: syncBody)
        
        let (syncData, syncResp) = try await session.data(for: syncReq)
        guard let syncHttpResp = syncResp as? HTTPURLResponse, (200...299).contains(syncHttpResp.statusCode) else {
            throw NSError(domain: "SyncReminders", code: 3, userInfo: [NSLocalizedDescriptionKey: "Failed to sync snapshot to Schoolwork PC"])
        }
        
        guard let syncJSON = try JSONSerialization.jsonObject(with: syncData) as? [String: Any] else {
            throw NSError(domain: "SyncReminders", code: 4, userInfo: [NSLocalizedDescriptionKey: "Invalid sync response format"])
        }
        
        let added = syncJSON["added"] as? Int ?? 0
        let updated = syncJSON["updated"] as? Int ?? 0
        let unchanged = syncJSON["unchanged"] as? Int ?? 0
        let deleted = syncJSON["deleted"] as? Int ?? 0
        
        return SyncResultSummary(
            ok: true,
            deliveryId: deliveryId,
            added: added,
            updated: updated,
            unchanged: unchanged,
            deleted: deleted,
            message: "Sync completed successfully"
        )
    }
    
    private func formatExportText(listName: String, items: [ExtractedReminderItem]) -> String {
        var lines: [String] = ["Schoolwork export"]
        
        let dateFormatter = DateFormatter()
        dateFormatter.locale = Locale(identifier: "en_US_POSIX")
        dateFormatter.dateFormat = "M/d/yy, h:mm:ss a 'GMT'Z"
        
        let dueFormatter = DateFormatter()
        dueFormatter.locale = Locale(identifier: "en_US_POSIX")
        dueFormatter.dateFormat = "d MMM yyyy 'at' h:mm a"
        
        for item in items {
            lines.append("---")
            lines.append("title: \(item.title)")
            lines.append("list: \(listName)")
            
            if let dc = item.dueDateComponents, let date = Calendar.current.date(from: dc) {
                lines.append("due: \(dueFormatter.string(from: date))")
            } else {
                lines.append("due: ")
            }
            
            lines.append("completed: \(item.isCompleted ? "Yes" : "No")")
            
            let created = item.creationDate ?? Date()
            lines.append("created: \(dateFormatter.string(from: created))")
            lines.append("notes: \(item.notes)")
            lines.append("flag: \(item.isFlagged ? "Yes" : "No")")
            lines.append("priority: \(item.schoolworkPriority)")
            lines.append("tags: \(item.tags.joined(separator: ", "))")
            lines.append("parent: ")
            lines.append("subtask: \(item.subtaskTitles.joined(separator: "\n"))")
        }
        
        return lines.joined(separator: "\n")
    }
}
