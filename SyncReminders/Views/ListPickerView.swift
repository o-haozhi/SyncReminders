//
//  ListPickerView.swift
//  SyncReminders
//
//  View to select and switch between Apple Reminders lists.
//

import SwiftUI

public struct ListPickerView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var syncManager: SyncManager
    
    @State private var selectedListId: String = ""
    
    public init() {}
    
    public var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(syncManager.availableLists) { list in
                        Button {
                            selectedListId = list.id
                            try? syncManager.setPairedList(list)
                            dismiss()
                        } label: {
                            HStack {
                                Circle()
                                    .fill(colorFromHex(list.colorHex) ?? Color.accentColor)
                                    .frame(width: 12, height: 12)
                                
                                Text(list.title)
                                    .foregroundColor(.primary)
                                
                                Spacer()
                                
                                if list.id == (syncManager.pairingConfig?.calendarId ?? selectedListId)
                                    || (syncManager.pairingConfig?.calendarId == nil && list.title == syncManager.pairingConfig?.listName) {
                                    Image(systemName: "checkmark")
                                        .foregroundColor(.accentColor)
                                        .fontWeight(.semibold)
                                }
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                } header: {
                    Text("Available Reminders Lists")
                } footer: {
                    Text("Only items from the selected list are read and synchronized with Schoolwork.")
                }
            }
            .navigationTitle("Select List")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .onAppear {
                selectedListId = syncManager.pairingConfig?.calendarId ?? ""
            }
        }
    }
    
    private func colorFromHex(_ hex: String?) -> Color? {
        guard let hex = hex, hex.hasPrefix("#"), hex.count == 7 else { return nil }
        let scanner = Scanner(string: String(hex.dropFirst()))
        var rgbValue: UInt64 = 0
        guard scanner.scanHexInt64(&rgbValue) else { return nil }
        let r = Double((rgbValue & 0xFF0000) >> 16) / 255.0
        let g = Double((rgbValue & 0x00FF00) >> 8) / 255.0
        let b = Double(rgbValue & 0x0000FF) / 255.0
        return Color(red: r, green: g, blue: b)
    }
}
