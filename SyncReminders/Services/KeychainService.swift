//
//  KeychainService.swift
//  SyncReminders
//
//  Secure storage for Schoolwork pairing tokens and configuration using the iOS Keychain.
//

import Foundation
import Security

public final class KeychainService: @unchecked Sendable {
    public static let shared = KeychainService()
    
    private let serviceName = "app.schoolwork.SyncReminders"
    private let accountKey = "SchoolworkPairingConfig"
    
    private init() {}
    
    private var query: [String: Any] {
        [kSecClass as String: kSecClassGenericPassword,
         kSecAttrService as String: serviceName,
         kSecAttrAccount as String: accountKey]
    }

    func savePairings(_ pairings: [PairingConfig], migrating: Bool = false) throws {
        let record = PairingCollection(pairings)
        _ = try record.validated()
        let attributes: [String: Any] = [
            kSecValueData as String: try JSONEncoder().encode(record),
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        ]
        var status = SecItemUpdate(query as CFDictionary, attributes as CFDictionary)
        if status == errSecItemNotFound && !migrating {
            let item = query.merging(attributes) { _, new in new }
            status = SecItemAdd(item as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw KeychainError.unhandledError(status: status) }
    }

    func loadPairings() throws -> (pairings: [PairingConfig], migrationPending: Bool) {
        var request = query
        request[kSecReturnData as String] = true
        request[kSecMatchLimit as String] = kSecMatchLimitOne
        var value: AnyObject?
        let status = SecItemCopyMatching(request as CFDictionary, &value)
        if status == errSecItemNotFound { return ([], false) }
        guard status == errSecSuccess, let data = value as? Data else {
            throw KeychainError.unhandledError(status: status)
        }
        let record = try PairingCollection.read(data)
        if record.legacy {
            // Never delete the original. A failed update can be retried on the next save.
            do { try savePairings(record.pairings, migrating: true) }
            catch { return (record.pairings, true) }
        }
        return (record.pairings, false)
    }
}

enum KeychainError: Error {
    case invalidRecord
    case unhandledError(status: OSStatus)
}
