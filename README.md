# SyncReminders & Schoolwork

Sync **Apple Reminders** on iPhone with **Schoolwork** on Windows over local Wi-Fi. One tap sends all paired lists to one PC. Choose **Two-Way Sync (Beta)** separately for each writable list. For example, send Schoolwork edits both ways, keep Personal one-way and leave a third list private.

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
- **Paired lists** show each list’s mode, latest attempt and last successful delivery. Retry one list without resending the others.
- **EventKit Diagnostic Probe** reads a selected list by its calendar ID. It shows summary counts first. Reveal the private report only when you need identifiers, exact notes, raw priority, dates or the export preview. Copying the report includes that information. Hashtags and the flag estimate come from notes. High priority alone no longer sets the flag estimate.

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

1. **Local Transport**: The companion sends reminder snapshots directly to Schoolwork over local Wi-Fi. The companion validates HTTPS against the receiver certificate supplied during pairing. All lists must use the same PC address, port and certificate.
2. **Authoritative Ownership**:
   - One-way lists follow the iPhone snapshot. For two-way lists, Windows keeps each pending edit until the phone value agrees. If both devices change the same field, the Windows reminder shows both values. Choose **Use iPhone** to accept the phone value or **Keep PC** to send the PC value on the next eligible sync. Other fields and reminders continue syncing. If an edited reminder disappears from the paired list, Windows offers **Keep PC-only copy** and **Discard PC edits**. Keeping it preserves your edits, notes and alert settings as an independent task. A replacement with a different phone ID syncs separately. If the original returns before you choose, Windows reconciles it with the existing task.
   - When you move a reminder between paired lists in Apple Reminders, its PC class and custom alerts follow if both the reminder ID and creation time still match. A new identifier or a matching title alone cannot transfer them. Pending PC edits stay with the original list for missing-item review. Sync both lists after a move. If the destination syncs first, it waits for the original list to confirm the move before applying settings or firing alerts. If the original syncs first, it keeps up to 5,000 sets of preferences until a match, revocation or the next successful snapshot from every eligible destination. A failed upload does not consume that opportunity.
   - PC-only reminders and unselected lists stay independent. A Windows draft explicitly sent to a paired list becomes an Apple reminder when the link is confirmed. Normal sync rules apply after that.
3. **Empty Snapshot Protection**: The receiver rejects empty snapshots with HTTP 409 (empty_list_unverified). Deleting or moving the last reminder leaves the previous Windows copy intact. Check the list on iPhone and retry when it contains an item. A verified nonempty sync can still remove other deleted reminders from Windows.

---

## 🚀 Getting Started

**Upgrading an existing installation**

Quit Schoolwork from the tray and back up your Windows profile first. Update Schoolwork before installing the new iPhone companion. Install over the existing app using the same signing identity and bundle ID. Check that your existing pairing, two-way setting and last receipt carry over. If prompted, tap **Verify List** and select the original list before syncing. Check consent again after verification. Windows accepts both export formats. The updated companion sends a versioned export so multiline notes can contain field names and row separators. When Apple supplies no creation date, the companion marks it unknown. Windows can still update that reminder by its exact ID in the same list. It will leave PC settings behind if it cannot verify a move to another list. Update Windows first because earlier receivers may reject these reminders.

**Rolling back** requires keeping the newer Windows profile separately and restoring the previous build with its matching backup. An older companion may require a fresh QR for one list. Never export Keychain credentials. Restoring a PC backup cannot undo changes already saved to Apple Reminders.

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

To install, make your unlocked iPhone available to xtool in Linux or WSL. In the same shell, replace the example path below with the exact **Temporary project** path printed above. Run [xtool’s build and install command](https://xtool.sh/tutorials/xtool/first-app/) from that copy and follow the device and signing prompts.

```bash
cd /tmp/SyncReminders-EXAMPLE
xtool dev
```

Use the latest copy each time. If the phone installs a second app, the original pairing has not been tested for migration.

### 2. Running Schoolwork on Windows
1. Install Node.js, Rust with the MSVC toolchain, Visual Studio C++ Build Tools, and WebView2.
2. From the `Schoolwork/` directory, build the assets and standalone release binary:
   ```powershell
   npm.cmd ci
   npm.cmd run build
   cargo build --locked --release --features custom-protocol --manifest-path .\src-tauri\Cargo.toml
   ```
3. Run the resulting executable from `src-tauri\target\release\schoolwork.exe`.

### 3. Connect lists and sync

1. Keep the PC awake with Schoolwork running on the same Wi-Fi as your iPhone. In **iPhone Sync**, enable sync. Under **Pair a list**, enter the exact Apple Reminders list name and choose **Generate pairing QR**.
2. On iPhone, tap **Pair First List** or **Add List**, then **Scan Pairing QR Code**. You can also paste the private pairing data and tap **Review Pairing**. Verify the PC and list. If names repeat, choose the correct account and list before tapping **Pair List**.
3. Repeat with a fresh QR for each additional list. Use distinct names, including differences beyond capitalization. Each Apple list can be connected only once. Newly paired lists start one-way.
4. Turn on **Two-Way Sync (Beta)** only for lists where you want PC edits. Read-only lists and recurring reminders cannot receive edits. Turning it off stops further writes and leaves outstanding PC work available for review. A save that already reached Reminders stays on your phone.
5. Tap **Sync Now** and keep the app open. Lists run in the order shown. **Sync This List** runs just one. Check the current result separately from **Last success**. On Windows, **iPhone Sync** shows the mode, pending work and last receipt known to the PC.

### Review notes and priority on a test list

Ordinary profiles keep Apple notes and priority read-only. This optional test can change real reminders. Use a disposable list with plain text, a separate Windows test profile and a matching companion. Do not use a personal list or a paired list containing important notes.

1. Quit Schoolwork from the tray. Open a new PowerShell window in the repository root and run the following commands. Keep the folder for repeat runs.

```powershell
$profilePath = Join-Path $env:TEMP ("Schoolwork-Review-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $profilePath
$env:SCHOOLWORK_TEST_DATA_DIR = $profilePath
$env:SCHOOLWORK_FIELD_REVIEW = "1"
& .\Schoolwork\src-tauri\target\release\schoolwork.exe
```

2. Pair the disposable list with this test profile. Leave at least one reminder in it. On iPhone enable **Two-Way Sync (Beta)** for this list and **Review notes and priority** for this app session. Use **Sync This List**. The session switch covers all eligible two-way lists on the test receiver.
3. On Windows, open **Edit** for an existing non-recurring reminder. Change **Notes** or **Priority** and save. An empty note clears it. Sync the same list again. Check Apple Reminders and the next receipt before moving on. The controls stay read-only for older companions, recurring items and one-way lists.
4. If both devices change a field, compare the values and choose **Keep PC** or **Use iPhone** for that field. A pending change stays on Windows if field review stops. Restore both switches and sync again to resume.
5. Turn off field review, quit Schoolwork from the tray and close the test PowerShell window. Launch normally to return to your usual Windows profile. An iPhone app restart also resets the review switch.

New Windows drafts still send only the title, deadline and completion. Wait for confirmation before testing notes and priority. Rich formatting, native flags, tags, attachments and subtask relationships remain unverified.

### Review Apple deletes and moves on disposable lists

**These controls can permanently change Apple Reminders.** Only use disposable reminders. Keep your everyday profile and pairing separate. Ordinary Windows profiles have neither capability.

1. Start the [Windows test profile](#review-notes-and-priority-on-a-test-list) and use the matching iPhone app. Pair two distinct writable lists to that PC. Keep an unrelated reminder in each list throughout the test. Give the source at least one additional non-recurring reminder.
2. Turn on **Two-Way Sync (Beta)** for both lists. Enable **Review notes and priority** and **Review Apple deletes and moves** for this session. Tap **Sync This List** for each list. The session switches reset when the app restarts. Confirm the list and reminder names on Windows before acting.
3. Choose **Delete from Apple Reminders** to request removal on the phone. Select **Keep a separate PC-only copy** to retain the Windows record after confirmed deletion. **Delete from PC** only removes the Windows row, which can return on the next sync. Disconnecting a list leaves Apple Reminders alone.
4. To move a reminder, choose **Move in Apple Reminders**, select the destination and check both names before confirming. The companion attempts a direct list change. After a verified move, the original Windows row retains its class and alerts.
5. While queued, choose **Cancel queued action** to withdraw the request. Otherwise sync the source on iPhone, then the destination for a move. Check Apple Reminders and Windows. Each involved list can have one outstanding delete or move. Unverified identifiers or timestamps, recurrence, pending edits, conflicts and the last reminder in a list can prevent an action.
6. If an acknowledgment is interrupted, sync the source again. Check both apps before choosing **Review manually**. This stops Windows waiting for a result. It cannot cancel an action already sent to iPhone. **Keep PC-only copy** and **Discard PC copy** resolve the Windows record only. If the companion offers **Archive Unmatched Results**, first compare the source and any destinations with Windows. Archiving ends retries for those results and keeps protection against replay.
7. Finish outstanding decisions, turn off both review switches, quit Schoolwork from the tray and close the review PowerShell window before returning to your normal profile.

### Add a reminder from Windows

1. Back up the Windows profile and update Windows first. Install the matching companion over the existing app. In the companion, enable **Two-Way Sync (Beta)** on a writable list containing at least one reminder. Tap **Sync Now** to let Windows know the list supports creation.
2. On Windows, select that paired list and use Quick Add or **Add reminder**. The full editor also lets you choose an eligible iPhone list explicitly. Quick Add in a Smart List still defaults to the PC. A queued draft can be edited, marked complete, kept locally or deleted before sending.
3. Tap **Sync Now** on the iPhone. The companion sends the title, optional date and time, and completion state to Apple Reminders. Class and alert preferences stay on this PC. When Windows receives the verified Apple identifier it keeps the original task and its settings.

**Awaiting confirmation** means the phone may already have saved the reminder. Sync that list again to recover the result. If Windows still cannot establish what happened, open **Review drafts** in the paired list or **Review** in iPhone Sync. Completed drafts are included. Inspect the actual list on the iPhone first.

- If the reminder exists, choose the corresponding entry and **Link selected**. Check its class and alerts before linking. A matching title alone is insufficient.
- If you are certain the reminder was never created, **Try again** requests a new attempt after confirmation. This can create a duplicate if the original exists.
- **Keep PC-only copy** stops sending the draft. Any reminder already saved on the iPhone remains there.

A replaced or revoked pairing pauses its existing drafts. Keep them locally and check the original list before deliberately creating another copy. The companion keeps local attempt identifiers to prevent repeated saves. An older build may reject a newer profile. Use the matching backup for rollback.

### 4. Recover a partial sync

- **Two-way sync is off for this session** — If the phone could not save your choice, keep the app open. Unlock your iPhone and pull down to refresh the list screen, even if the PC is offline. Check that the warning disappears and the switch stays off before closing the app. Otherwise, the old setting may return at launch.
- **One list failed** — Successful lists keep their results. Restore the original list or resolve the reported problem, pull down to refresh on iPhone and tap **Retry This List**. If a list became read-only, turn off two-way sync for it first.
- **Needs review** — In Schoolwork, open **iPhone Sync** and choose **Review** for the affected list. The view includes completed reminders and ignores your usual filters. If the phone saved an edit before the connection dropped, retry to reconcile it. Review conflicts before choosing which changes to keep.
- **Wrong calendar** — If the PC reports a mismatch, tap **Verify List** on iPhone. Check the account, color and list ID, then link the original list. Sync that list once in one-way mode. After success you can opt back into two-way sync. The PC retains the original calendar binding.
- **Pair for Shortcut is disabled** — A list already linked to an Apple calendar requires the companion. Generate a fresh pairing QR for that list if you need to reconnect.
- **Pairing registry unavailable** — Windows pauses syncing and retains paired rows as read-only. PC-created reminders remain usable. Restore access to the existing registry and reopen Schoolwork.
- **Skipped** — Check full Reminders access, Local Network access, Wi-Fi, PC availability and the Windows sync switch. Retry each skipped list individually, or use **Sync Now** for all. A failure before delivery may be visible only on iPhone.
- **Expired or revoked pairing** — Generate a fresh QR for the exact existing name. In the list’s menu, choose **Re-pair List**, scan, then choose **Review Replacement** and **Replace Pairing**. This resets only that list to one-way. If interrupted, start again with a new QR. A redeemed code can invalidate the old credential even if the reply was lost.
- **Unexpected PC address or certificate** — Stop and verify the change directly on your PC. Restore the original receiver if possible. To switch intentionally, revoke the old pairings on Windows where available, remove all saved connections on iPhone, then pair each list again using fresh codes from the trusted PC.

### 5. Disconnect a list

On iPhone, open the list’s menu and choose **Remove Pairing** to forget only that connection. Removing it offline leaves its Windows credential valid. To invalidate the credential, open **iPhone Sync** in Schoolwork and choose **Revoke pairing** for that list. Windows keeps the existing rows and pending decisions read-only until you pair the list again and sync it successfully. Neither action deletes Apple reminders.

## Windows and companion regression checks

On Windows, build the standalone release as described above and quit Schoolwork from the tray. Run `node scripts/test_windows_sync.mjs` from the repository root with Node.js 22.4 or later and WebView2 installed. The test launches the release with an isolated temporary profile, checks the tray and visible window, and sends synthetic reminders to a loopback HTTPS receiver. It checks pairing, moves in both orders, settings after re-pairing, a title-only save in an open editor, pending edits, creation through Quick Add and the full editor, lost confirmations, manual recovery, list-specific revocation and replacement, gated notes and priority changes, independent conflicts, confirmed Apple deletes and moves, delayed results, older clients and the two supported window sizes. It never connects to your phone.

From the repository root run `python3 scripts/test_companion.py -v` (Windows with Python installed can use `py -3 scripts/test_companion.py -v`). This checks the temporary project copy and simulates an xtool build failure. With `swiftc` on PATH it also runs the Swift pairing, coordinator and writeback logic with simulated storage, calendars and network responses. Without a compiler that check reports a skip.

Use disposable reminders and a backed-up profile for device verification. Check the in-place upgrade, a two-list repeat sync, an unselected list, a genuinely read-only list, opt-out during sync and a lost confirmation after a real EventKit save. Repeat with a newer phone edit before retrying. The command-line tests cannot verify device permissions, Keychain access, signing, real saves or log privacy.
