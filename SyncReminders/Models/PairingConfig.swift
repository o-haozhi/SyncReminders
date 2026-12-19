//
//  PairingConfig.swift
//  SyncReminders
//
//  Holds the pairing configuration and connection credentials for Schoolwork.
//

import Foundation

public struct PairingConfig: Codable, Hashable, Sendable {
    enum CalendarRecovery: String, Codable, Sendable { case mismatch, awaitingSync }
    var calendarRecovery: CalendarRecovery?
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
        case calendarRecovery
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
        self.calendarRecovery = try container.decodeIfPresent(CalendarRecovery.self, forKey: .calendarRecovery)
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
        baseURL != nil && !listName.isEmpty && listName.utf8.count <= 512
            && listName == listName.trimmingCharacters(in: .whitespacesAndNewlines)
            && !listName.unicodeScalars.contains { $0.properties.generalCategory == .control }
            && pairingToken.utf8.count == 64 && pairingToken.utf8.allSatisfy { byte in
                (48...57).contains(byte) || (97...102).contains(byte) || (65...70).contains(byte)
            }
            && receiverCertificate?.isEmpty == false
    }
}

extension PairingConfig {
    func sharesReceiver(with other: PairingConfig) -> Bool {
        host == other.host && port == other.port && receiverCertificate == other.receiverCertificate
    }

    var boundID: String? {
        guard let calendarId, !calendarId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return nil
        }
        return calendarId
    }
}

// A single Keychain item preserves order and avoids partial writes across accounts.
struct PairingCollection: Codable {
    let version: Int
    let pairings: [PairingConfig]

    init(_ pairings: [PairingConfig]) {
        version = 1
        self.pairings = pairings
    }

    func validated() throws -> [PairingConfig] {
        guard version == 1 else { throw KeychainError.invalidRecord }
        guard let first = pairings.first else { return [] }
        var names = Set<String>()
        var calendars = Set<String>()
        for pairing in pairings {
            guard pairing.isValid, pairing.sharesReceiver(with: first),
                  names.insert(pairing.listName.lowercased()).inserted else {
                throw KeychainError.invalidRecord
            }
            if pairing.calendarRecovery != nil && (pairing.boundID == nil || pairing.isTwoWay) {
                throw KeychainError.invalidRecord
            }
            if let id = pairing.boundID, !calendars.insert(id).inserted {
                throw KeychainError.invalidRecord
            }
        }
        return pairings
    }

    static func read(_ data: Data) throws -> (pairings: [PairingConfig], legacy: Bool) {
        let decoder = JSONDecoder()
        // Never reinterpret a damaged or newer envelope as a legacy single entry.
        guard let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw KeychainError.invalidRecord
        }
        if json["version"] != nil || json["pairings"] != nil {
            let record = try decoder.decode(PairingCollection.self, from: data)
            return (try record.validated(), false)
        }
        let legacy = try decoder.decode(PairingConfig.self, from: data)
        return (try PairingCollection([legacy]).validated(), true)
    }
}
