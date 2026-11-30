//
//  PairingConfig.swift
//  SyncReminders
//
//  Holds the pairing configuration and connection credentials for Schoolwork.
//

import Foundation

public struct PairingConfig: Codable, Hashable, Sendable {
    public var host: String
    public var port: Int
    public var listName: String
    public var pairingToken: String
    public var lastSyncDate: Date?
    public var lastDeliveryId: String?
    
    public init(
        host: String,
        port: Int = 8443,
        listName: String,
        pairingToken: String,
        lastSyncDate: Date? = nil,
        lastDeliveryId: String? = nil
    ) {
        self.host = host.trimmingCharacters(in: .whitespacesAndNewlines)
        self.port = port
        self.listName = listName.trimmingCharacters(in: .whitespacesAndNewlines)
        self.pairingToken = pairingToken.trimmingCharacters(in: .whitespacesAndNewlines)
        self.lastSyncDate = lastSyncDate
        self.lastDeliveryId = lastDeliveryId
    }
    
    public var baseURL: URL? {
        // Strip any leading https:// or trailing slashes if user entered them in host field
        var cleanHost = host
        if cleanHost.lowercased().hasPrefix("https://") {
            cleanHost = String(cleanHost.dropFirst(8))
        } else if cleanHost.lowercased().hasPrefix("http://") {
            cleanHost = String(cleanHost.dropFirst(7))
        }
        cleanHost = cleanHost.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        
        // Handle port if user included host:port in the host string
        if cleanHost.contains(":") {
            return URL(string: "https://\(cleanHost)")
        }
        return URL(string: "https://\(cleanHost):\(port)")
    }
    
    public var isValid: Bool {
        !host.isEmpty && port > 0 && port <= 65535 && !listName.isEmpty && !pairingToken.isEmpty && baseURL != nil
    }
}
