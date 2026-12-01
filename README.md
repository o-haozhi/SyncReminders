# SyncReminders & Schoolwork

A prototype for one-tap, one-way sync from **Apple Reminders** on iOS to **Schoolwork** on Windows. The companion sends reminders directly over local Wi-Fi without using a hosted sync service.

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
- **Direct EventKit Integration**: Reads reminders directly from the device's event store without mutating Apple Reminders data.
- **QR Code Pairing**: Instant pairing by scanning the on-screen QR code displayed in Schoolwork on PC via AVFoundation camera capture.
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
  - Dynamic on-screen QR code generation for instant iPhone pairing.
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

1. **Local Transport**: The companion sends reminder snapshots directly to Schoolwork over local Wi-Fi. Receiver identity verification is still open. The current iPhone client accepts certificates that fail standard trust validation for private IP addresses and .local hosts. Use synthetic reminders and an isolated Schoolwork test profile until pairing verifies the PC identity.
2. **Authoritative Ownership**:
   - Apple Reminders is authoritative for synced task fields (title, deadline, completion).
   - Schoolwork on PC preserves local-only fields (course/class, PC alert preferences, notes).
   - PC-created reminders and unselected lists are never overwritten or deleted by sync.
3. **Empty Snapshot Protection**: The receiver rejects empty snapshots with HTTP 409 (empty_list_unverified). Deleting the last reminder from an Apple list leaves its existing Windows copy intact.

---

## 🌿 Branching & Build Governance Rules

1. **One Canonical Build**: Do not compile or distribute different divergent versions of the build (e.g. ad-hoc fix binaries). Maintain one canonical build on the `main` branch in the Git repository.
2. **Branch-Driven Phase Development**: Develop all new phases and features in dedicated Git branches (e.g., `phase-4c`, `phase-4d`).
3. **Verification Before Merge**: Phase branches may only be merged into `main` after their acceptance criteria, automated test suites, and manual verification checks have passed and received approval.

---

## 🚀 Getting Started

### 1. Running the iOS Companion App
1. Open `SyncReminders.xcodeproj` in Xcode on macOS.
2. In **Signing & Capabilities**, select your Apple ID under **Team** (supports free Personal Team provisioning).
3. Connect your iPhone via USB or Wi-Fi and click **Run** (⌘R).
4. Launch the app on your iPhone, grant **Reminders**, **Camera**, and **Local Network** permissions when prompted.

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
2. Pair a new Reminders list name. An on-screen QR code and pairing credentials will appear.
3. In the **SyncReminders** app on your iPhone, tap **Settings** → **Scan Pairing QR Code** and point your camera at the PC screen.
4. Tap **Sync Now** to perform your first synchronization.

## Verification Status

- The native Windows x64 release build passed, including the TypeScript check and Vite production bundle.
- All five sync-server tests passed, including the authenticated Windows HTTPS loopback test.
- All 26 Rust core tests passed after supplying defaults for new fields in an outdated organizer test fixture in the verification copy. The repository fixture still needs that update.
- The Xcode build and native iPhone-to-Windows acceptance test remain pending.
