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
    @State private var errorMessage: String?
    
    public init() {}
    
    public var body: some View {
        NavigationStack {
            List {
                if let pairedName = syncManager.pairingConfig?.listName {
                    let matchingLists = syncManager.availableLists.filter {
                        $0.title.trimmingCharacters(in: .whitespacesAndNewlines) == pairedName
                    }
                    let otherLists = syncManager.availableLists.filter {
                        $0.title.trimmingCharacters(in: .whitespacesAndNewlines) != pairedName
                    }

                    Section {
                        if matchingLists.isEmpty {
                            Text("No list in Apple Reminders currently matches \"\(pairedName)\".")
                                .foregroundColor(.secondary)
                                .font(.subheadline)
                        } else {
                            ForEach(matchingLists) { list in
                                Button {
                                    do {
                                        try syncManager.setPairedList(list)
                                        selectedListId = list.id
                                        dismiss()
                                    } catch {
                                        errorMessage = error.localizedDescription
                                    }
                                } label: {
                                    listRow(list: list, isSelected: list.id == (syncManager.pairingConfig?.calendarId ?? selectedListId))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    } header: {
                        Text("Matching Lists for \"\(pairedName)\"")
                    } footer: {
                        Text("Select the specific Apple Reminders list to bind to your Schoolwork pairing.")
                    }

                    if !otherLists.isEmpty {
                        Section {
                            ForEach(otherLists) { list in
                                Button {
                                    errorMessage = "List \"\(list.title)\" does not match your paired Schoolwork list \"\(pairedName)\". To sync a different list, please generate a new pairing QR code in Schoolwork on PC."
                                } label: {
                                    listRow(list: list, isSelected: false)
                                        .opacity(0.55)
                                }
                                .buttonStyle(.plain)
                            }
                        } header: {
                            Text("Other Lists")
                        } footer: {
                            Text("Lists with a different name cannot be bound to this pairing.")
                        }
                    }
                } else {
                    Section {
                        ForEach(syncManager.availableLists) { list in
                            Button {
                                do {
                                    try syncManager.setPairedList(list)
                                    selectedListId = list.id
                                    dismiss()
                                } catch {
                                    errorMessage = error.localizedDescription
                                }
                            } label: {
                                listRow(list: list, isSelected: list.id == selectedListId)
                            }
                            .buttonStyle(.plain)
                        }
                    } header: {
                        Text("Available Reminders Lists")
                    }
                }

                if let error = errorMessage {
                    Section {
                        Text(error)
                            .foregroundColor(.red)
                            .font(.caption)
                    }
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

    private func listRow(list: ReminderListInfo, isSelected: Bool) -> some View {
        HStack {
            Circle()
                .fill(colorFromHex(list.colorHex) ?? Color.accentColor)
                .frame(width: 12, height: 12)
            
            Text(list.title)
                .foregroundColor(.primary)
            
            if !list.isWritable {
                Text("Read-only")
                    .font(.caption2)
                    .fontWeight(.medium)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.secondary.opacity(0.15))
                    .foregroundColor(.secondary)
                    .cornerRadius(4)
            }
            
            Spacer()
            
            if isSelected {
                Image(systemName: "checkmark")
                    .foregroundColor(.accentColor)
                    .fontWeight(.semibold)
            }
        }
        .contentShape(Rectangle())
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
