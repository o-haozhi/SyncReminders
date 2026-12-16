# SyncReminders & Schoolwork

Sync **Apple Reminders** on iPhone with **Schoolwork** on Windows over local Wi-Fi. One tap sends the paired list to the PC. Enabling **Two-Way Sync (Beta)** also lets the companion apply pending PC edits to that list.

---

## 🌟 Overview

The project consists of two components:

1. **SyncReminders iOS Companion App** (`SyncReminders/`): A native SwiftUI app that accesses selected Apple Reminders lists via EventKit and sends list snapshots over local HTTPS to an awake Windows PC with a single tap.
2. **Schoolwork Desktop Application** (`Schoolwork/`): A high-performance desktop application built with **Tauri 2**, **safe Rust**, and modern **TypeScript/HTML/CSS**, featuring a list-first workspace modeled after Apple Reminders, local recurrence scheduling, custom early alerts, and background tray notifications.

---

## 📱 iOS Companion App (`SyncReminders`)

Built with SwiftUI and targeted for iOS 16.0+, the companion app provides a streamlined foreground sync workflow and comprehensive EventKit diagnostics.

### Key Features
- **One-Tap Foreground Sync**: Send updates to your PC over local Wi-Fi and see progress and commit receipts (`+added`, `~updated`, `=unchanged`, `-deleted`).
- **EventKit write-back** saves title, deadline and completion edits to existing non-recurring reminders in the opted-in writable list. The companion checks the current phone value before saving each field and reports confirmed and outstanding edits.
- **QR Code Pairing**: Scan the QR in Schoolwork to exchange a five-minute, single-use code for a revocable sync credential. The companion trusts the receiver certificate from the QR.
- **Secure Keychain Storage**: Pairing tokens and receiver endpoints are encrypted and stored in the iOS Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`).
- **List Switcher**: Easily switch between available Reminders lists or configure dedicated lists.
- **EventKit Diagnostic Probe**: Inspect reminder identifiers, due dates, notes, priorities, and export text. Tags shown in the probe are extracted from reminder notes. Identifier stability and all-day versus explicit midnight handling still need real-device verification.

### Project Structure
- `SyncReminders/App/`: SwiftUI application lifecycle and entry point.
- `SyncReminders/Models/`: EventKit data contracts, reminder items, and pairing configuration models.
- `SyncReminders/Services/`:
  - `EventKitService.swift`: Reminders authorization and list extraction.
  - `SchoolworkClient.swift`: Two-step ticketed HTTPS transport client (`/v1/sync-ticket` and `/v1/sync-text`).
  - `KeychainService.swift`: iOS Keychain wrapper for persistent credentials.
  - `SyncManager.swift`: Central `@MainActor` state coordinator.
- `SyncReminders/Views/`: SwiftUI views including `ContentView`, `PairingView`, `ListPickerView`, `QRScannerView`, and `EventKitProbeView`.
- `SyncReminders.xcodeproj/`: Standard Xcode project configured for automatic Personal Team development signing.

---

## 💻 Schoolwork Windows Desktop App (`Schoolwork`)

Schoolwork combines assignment tracking and school deadline prioritization with general personal task organization.

### Key Features
- **List-First Workspace**:
  - **Smart Lists**: Today, Scheduled, All, Flagged, Completed, and a dedicated **To submit** queue for school assignments.
  - **List Hierarchy**: Pinned lists, collapsible groups, and individual PC or paired lists.
  - **In-Place Section Controls**: Sections with stable UUID keys, keyboard focus retention, and support for apostrophes (e.g., `Lab's work`).
  - **View-Specific Quick Add**: Smart defaulting for due dates, flags, classes, and PC list destinations.
- **Embedded Local HTTPS Receiver**:
  - Local HTTPS receiver with a CA signing key protected by Windows DPAPI.
  - Two-step ticket authentication with SHA-256 digests, duplicate delivery suppression, and replay protection. Commit receipts include a UUID and change counts.
  - Local QR code generation for companion pairing.
- **PC-Local Recurrence (Repeat)**:
  - Daily, weekly, monthly, and yearly recurring schedules with custom intervals and optional end dates.
  - Single active occurrence model: advancing on completion skips missed cycles to eliminate backlogs.
  - Month-end calendar clamping with anchor retention (e.g., Jan 31 → Feb 28/29 → Mar 31).
  - Bounded undo to safely revert accidental completions.
- **Configurable Early Alerts**:
  - Custom alert intervals (minutes, hours, days) counted back from the deadline minute or 8:00 AM local time for all-day reminders.
  - Supported as a PC-only preference on Apple-synced reminders.
- **Desktop System Tray & Catch-Up**:
  - Runs in the system tray when the main window is closed.
  - Startup overdue alerts and automatic catch-up after sleep or reboot.

---

## 🔒 Security & Data Invariants

1. **Local Transport**: The companion sends reminder snapshots directly to Schoolwork over local Wi-Fi. The companion validates HTTPS against the receiver certificate supplied during pairing. Generate a fresh QR to upgrade an older pairing or reconnect after the PC receiver identity changes.
2. **Authoritative Ownership**:
   - One-way lists follow the iPhone snapshot. For two-way lists, Windows keeps each pending edit until the phone value agrees. If both devices change the same field, the Windows reminder shows both values. Choose **Use iPhone** to accept the phone value or **Keep PC** to send the PC value on the next eligible sync. Other fields and reminders continue syncing. If an edited reminder disappears from the paired list, Windows offers **Keep PC-only copy** and **Discard PC edits**. Keeping it preserves your edits, notes and alert settings as an independent task. A replacement with a different phone ID syncs separately. If the original returns before you choose, Windows reconciles it with the existing task.
   - Schoolwork on PC preserves local-only fields (course/class, PC alert preferences, notes).
   - PC-created reminders and unselected lists are never overwritten or deleted by sync.
3. **Empty Snapshot Protection**: The receiver rejects empty snapshots with HTTP 409 (empty_list_unverified). Deleting the last reminder from an Apple list leaves its existing Windows copy intact.

---

## 🚀 Getting Started

**Upgrading an existing installation**

Quit Schoolwork from the tray and back up your Windows profile first. Update Windows before installing the new iPhone companion. Windows accepts both export formats. The updated companion sends a versioned export so multiline notes can contain field names and row separators. Older receivers reject this format.

New recurring reminders can store information about single-occurrence edits and undo. Keep your backup if you need to return to an older Windows build. Schoolwork blocks undo for earlier series completions when it cannot verify whether the next reminder has been edited.

### 1. Running the iOS Companion App
1. Open `SyncReminders.xcodeproj` in Xcode on macOS.
2. In **Signing & Capabilities**, select your Apple ID under **Team** (supports free Personal Team provisioning).
3. Connect your iPhone via USB or Wi-Fi and click **Run** (⌘R).
4. Launch the app on your iPhone, grant **Reminders**, **Camera**, and **Local Network** permissions when prompted.

#### Building the companion on Linux or WSL

With Python 3 and xtool 2.0 beta 2 set up, run this from the repository root in your Linux shell.

```bash
python3 scripts/build-xtool.py
```

The helper prints the temporary project directory and runs `xtool dev build` there. It copies the Swift sources, permissions and project settings, omitting the app icon and accent color catalog that this beta cannot compile on Linux. The app may use a placeholder icon and the system accent color. The original Xcode project stays unchanged.

Use `python3 scripts/build-xtool.py --prepare-only` to inspect the copy without building. Each run creates a fresh directory. Keep the printed path to inspect the output or run further xtool commands there. Rerun the helper after editing the source. Building alone does not install the app on your phone.

### 2. Running Schoolwork on Windows
1. Install Node.js, Rust with the MSVC toolchain, Visual Studio C++ Build Tools, and WebView2.
2. From the `Schoolwork/` directory, build the assets and standalone release binary:
   ```powershell
   npm.cmd ci
   npm.cmd run build
   cargo build --locked --release --features custom-protocol --manifest-path .\src-tauri\Cargo.toml
   ```
3. Run the resulting executable from `src-tauri\target\release\schoolwork.exe`.

### 3. Pairing and Syncing
1. In Schoolwork on PC, open **iPhone Sync** (`#sync-dialog`).
2. Enable sync, enter the exact Reminders list name, and choose **Generate pairing QR**.
3. In **SyncReminders**, tap **Settings** → **Scan Pairing QR Code** and point the camera at the PC screen. If camera scanning is unavailable, paste the pairing data into **Enter Pairing Data**. Keep that data private.
4. Tap **Sync Now** to perform your first synchronization.

## Verification Status

- The Windows x64 release build, strict TypeScript check and Vite production bundle passed.
- All 53 Rust core tests and 12 sync-server tests passed. Coverage includes concurrent edits, recurring reminders, alert rescheduling, pairing revocation and HTTPS delivery of both export formats.
- The updated iPhone export still needs an Xcode build and real-device verification. Windows loopback tests use simulated companion requests.
