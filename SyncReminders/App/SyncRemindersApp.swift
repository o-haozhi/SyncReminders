//
//  SyncRemindersApp.swift
//  SyncReminders
//
//  Application entry point.
//

import SwiftUI

@main
struct SyncRemindersApp: App {
    @StateObject private var syncManager = SyncManager.shared
    
    var body: some Scene {
        WindowGroup {
            ContentView()
                .environmentObject(syncManager)
        }
    }
}
