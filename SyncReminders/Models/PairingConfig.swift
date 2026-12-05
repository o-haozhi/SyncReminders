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
    public var calendarId: String?
    public var isTwoWay: Bool
    public var pairingToken: String
    public var receiverCertificate: Data?
    public var lastSyncDate: Date?
    public var lastDeliveryId: String?

    private enum CodingKeys: String, CodingKey {
        case host
        case port
        case listName
        case calendarId
        case isTwoWay
        case pairingToken
        case receiverCertificate
        case lastSyncDate
        case lastDeliveryId
    }
    
    public init(
        host: String,
        port: Int = 8443,
        listName: String,
        calendarId: String? = nil,
        isTwoWay: Bool = false,
        pairingToken: String,
        receiverCertificate: Data? = nil,
        lastSyncDate: Date? = nil,
        lastDeliveryId: String? = nil
    ) {
        self.host = host.trimmingCharacters(in: .whitespacesAndNewlines)
        self.port = port
        self.listName = listName.trimmingCharacters(in: .whitespacesAndNewlines)
        self.calendarId = calendarId?.trimmingCharacters(in: .whitespacesAndNewlines)
        self.isTwoWay = isTwoWay
        self.pairingToken = pairingToken.trimmingCharacters(in: .whitespacesAndNewlines)
        self.receiverCertificate = receiverCertificate
        self.lastSyncDate = lastSyncDate
        self.lastDeliveryId = lastDeliveryId
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.host = try container.decode(String.self, forKey: .host)
        self.port = try container.decode(Int.self, forKey: .port)
        self.listName = try container.decode(String.self, forKey: .listName)
        self.calendarId = try container.decodeIfPresent(String.self, forKey: .calendarId)
        self.isTwoWay = try container.decodeIfPresent(Bool.self, forKey: .isTwoWay) ?? false
        self.pairingToken = try container.decode(String.self, forKey: .pairingToken)
        self.receiverCertificate = try container.decodeIfPresent(Data.self, forKey: .receiverCertificate)
        self.lastSyncDate = try container.decodeIfPresent(Date.self, forKey: .lastSyncDate)
        self.lastDeliveryId = try container.decodeIfPresent(String.self, forKey: .lastDeliveryId)
    }
    
    public var baseURL: URL? {
        let parts = host.split(separator: ".", omittingEmptySubsequences: false)
        let octets = parts.compactMap { UInt8($0) }
        guard parts.count == 4, octets.count == 4,
              octets.map({ String($0) }).joined(separator: ".") == host,
              (1...65535).contains(port) else { return nil }
        guard octets[0] == 10 || (octets[0] == 172 && (16...31).contains(octets[1]))
            || (octets[0] == 192 && octets[1] == 168) else { return nil }
        return URL(string: "https://\(host):\(port)")
    }

    public var isValid: Bool {
        baseURL != nil && !listName.isEmpty && pairingToken.utf8.count == 64
            && receiverCertificate?.isEmpty == false
    }
}
