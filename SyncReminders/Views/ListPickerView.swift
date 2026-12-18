import SwiftUI

// Shared by first-time pairing and verification of an unbound legacy connection.
struct CalendarChoices: View {
    let lists: [ReminderListInfo]
    @Binding var selection: String?

    var body: some View {
        ForEach(lists) { list in
            Button {
                selection = list.id
            } label: {
                HStack {
                    Image(systemName: "list.bullet.circle.fill")
                        .font(.title2)
                        .foregroundColor(list.calendarColor)
                        .accessibilityHidden(true)
                    VStack(alignment: .leading, spacing: 3) {
                        Text(list.title).foregroundColor(.primary)
                        Text(list.detail).font(.footnote).foregroundColor(.secondary)
                    }
                    Spacer()
                    if selection == list.id {
                        Image(systemName: "checkmark").accessibilityHidden(true)
                    }
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .accessibilityAddTraits(selection == list.id ? .isSelected : [])
        }
    }
}

extension ReminderListInfo {
    var calendarColor: Color {
        guard let hex = colorHex, hex.count == 7, hex.first == "#",
              let rgb = UInt32(hex.dropFirst(), radix: 16) else { return .accentColor }
        return Color(red: Double(rgb >> 16) / 255,
                     green: Double((rgb >> 8) & 255) / 255,
                     blue: Double(rgb & 255) / 255)
    }

    var detail: String {
        let mode = isWritable ? "Writable" : "Read-only"
        return [sourceTitle, mode, String(id.suffix(8))].compactMap { $0 }.joined(separator: " · ")
    }
}

struct ListPickerView: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var manager: SyncManager
    let listName: String
    @State private var selection: String?
    @State private var saving = false
    @State private var failure: String?

    private var choices: [ReminderListInfo] {
        manager.availableLists.filter { $0.title.trimmingCharacters(in: .whitespacesAndNewlines) == listName }
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    if choices.isEmpty {
                        Text("No matching list found. Check Reminders access and the list name, then pull down to refresh.")
                    } else {
                        CalendarChoices(lists: choices, selection: $selection)
                    }
                } header: {
                    Text("Apple Reminders")
                } footer: {
                    Text("Choose the original list for “\(listName)” on your PC. Check the account and color before saving.")
                }

                if let failure {
                    Text(failure).foregroundColor(.red)
                }
                Button("Link Selected List") {
                    guard let list = choices.first(where: { $0.id == selection }) else { return }
                    saving = true
                    Task {
                        defer { saving = false }
                        do {
                            try await manager.setPairedList(list, listName: listName)
                            dismiss()
                        } catch {
                            failure = error.localizedDescription
                        }
                    }
                }
                .disabled(!choices.contains { $0.id == selection })
            }
            .disabled(saving)
            .refreshable { await manager.refreshAuthAndLists() }
            .navigationTitle("Verify List")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }.disabled(saving)
                }
            }
            .interactiveDismissDisabled(saving)
        }
    }
}
