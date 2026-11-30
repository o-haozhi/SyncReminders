# SyncReminders implementation plan

## Scope

Build a native SwiftUI iPhone companion that reads selected Apple Reminders lists through EventKit and sends them one way to Schoolwork on Windows. After setup, the user opens the companion and taps **Sync** while the PC is awake and reachable on the same Wi-Fi network. A successful sync shows the Windows receiver's receipt and change counts. The companion reads Apple Reminders without changing them, uses no hosted sync service, and performs sync only in the foreground.

## Phase 1 — Validate EventKit on a real iPhone

- Create a minimal Xcode project. Install it on the test iPhone through Xcode using a free Personal Team. Budget for weekly reprovisioning while using free signing.
- Request full Reminders permission, as required by EventKit for reading. Explain in the permission prompt that the app exports only user-selected lists. Handle denied and revoked access.
- Read a synthetic test list. Record which fields are available, including title, due date and time, completion, notes, priority, recurrence, flags, tags, and subtask relationships. Compare all-day and explicit midnight reminders. Mark unavailable fields explicitly.
- Compare available identifiers across repeated reads, app relaunch, title and date edits, completion, list renames, moves, and deletion. Document identifier-reset behavior and unresolved cases before defining the matching strategy.
- Exit when the app reads the test list on the physical iPhone and the field and identity findings are recorded.

## Phase 2 — Connect to a Windows test profile

- Inspect the existing Schoolwork receiver, snapshot contract, and merge rules. Reuse receiver authentication, ordering safeguards, merge logic, and receipts where compatible. Add a versioned structured payload only if required by the native client.
- Validate repeat sync, updates, completions, list moves, and scoped deletions against an isolated Windows profile. Preserve PC-created tasks and PC-owned fields such as class, including deliberately cleared values.
- Apply deletion only after a validated, complete snapshot for the same paired list. Define how to distinguish a genuinely empty list from an unavailable list. For permission loss, failed reads, missing lists, and ambiguous identity, preserve existing tasks and report that reconciliation is needed.
- Verify retry behavior after a lost response and rejection of stale deliveries. Confirm that a success receipt reflects a committed merge.

## Phase 3 — Add pairing and the one-tap workflow

- Add a Windows pairing QR code with the receiver endpoint, a verifiable PC identity, and a short-lived single-use pairing secret. Store the resulting revocable credential in the iOS Keychain. Keep trust scoped to the companion's paired receiver and verify TLS before sending data. Document how to re-pair when the PC identity changes.
- On iPhone, request local-network access, scan the QR code, and save the selected lists. Provide a way to change lists or remove the pairing. Verify that revoking a pairing on Windows prevents future syncs.
- Add a foreground **Sync** button with progress, a receipt summary, and actionable messages for an unreachable PC, denied permissions, or expired pairing. Disable duplicate taps during a sync. Verify how a changed PC address is handled.
- Exit when a fresh installation can pair once and complete repeated syncs with one tap.

## Phase 4 — Real-device acceptance and distribution decision

- On a physical iPhone and Windows PC, verify first sync, unchanged repeat sync, edits, completion, supported deletions, local task preservation, and failed reads that leave existing data intact.
- Verify retry after Wi-Fi loss, recovery when the PC returns, and rejection of mismatched receiver identity. Check that logs omit reminder contents and pairing secrets.
- If ongoing testing or distribution warrants it, evaluate paid signing and TestFlight after the direct Wi-Fi workflow passes acceptance.

## References

- [EventKit permissions](https://developer.apple.com/documentation/eventkit/accessing-the-event-store)
- [EventKit item identifiers](https://developer.apple.com/documentation/eventkit/ekcalendaritem/calendaritemidentifier)
- [Xcode Personal Team and development signing](https://developer.apple.com/help/account/basics/about-your-developer-account)
