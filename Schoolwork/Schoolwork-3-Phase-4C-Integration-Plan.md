# Schoolwork 3 · Phase 4C integration plan

**Status** · Proposed for approval, November 30, 2026.  
**Starting point** · The Schoolwork 3.2 Windows candidate and its list-first workspace.  
**Open verification** · Phase 4B.2’s actual iPhone Shortcut check stays open for the next integrated review. It can run alongside Phase 4C and does not block development with synthetic data. Moving to a new everyday build comes after that review.

## 1. What Phase 4C delivers

Add **Repeat** and **Early alert** to the PC reminder workflow. Keep the current deadline views, one-tap iPhone-to-PC Wi‑Fi sync, and tray reminder window. The scheduler must still work while the main window is closed and the app is running in the tray.

Apple Reminders provides the interaction reference for repeat frequencies and alerts before a deadline. The decisions below specify how those features should work in Schoolwork, including cases where the PC sleeps or changes time zones. [Apple’s reminder scheduling guide](https://support.apple.com/en-euro/guide/iphone/iphec7a1de82/ios)

## 2. Proposed scheduling decisions

### DD-051 · PC-local recurrence

- Repeat a **dated PC-created reminder** every day, week, month, or year, with a positive interval such as every two weeks. Offer an optional inclusive end date. The initial weekly rule uses the anchor date’s weekday. Custom weekday sets and repeat-after-completion can be considered separately.
- Use a fixed calendar anchor. Keep **one active occurrence**. Completing it records that occurrence in **Completed** and creates at most one successor. Select the first scheduled deadline after both the completed occurrence’s deadline and the completion time. Finishing early keeps the next regular date. Finishing late skips elapsed cycles and avoids a backlog. Apple also documents exposing the first incomplete reminder in a recurring set. [Apple’s recurrence documentation](https://developer.apple.com/documentation/eventkit/creating-a-recurring-event)
- Keep the original day as the monthly or yearly anchor. Clamp short months to their final day and return to the original day when it exists. For example, January 31 → February 28 → March 31. Apply that rule to February 29 in non-leap years. Once the end date is reached, completion creates no successor beyond it.
- Copy list, section, class, notes, tags, links, and alert preferences into the next occurrence. Reset the copied subtasks’ completion. A date override for **This occurrence** leaves the series anchor in place. **This and future** updates the active occurrence and future defaults. Past completed entries retain their details.
- Give each series and occurrence a stable ID. Complete the current occurrence and create its successor in one transaction. A double click, stale command, or restart cannot advance a series twice. Offer **Undo completion** for the latest occurrence when its automatically generated successor has no user edits or acknowledgments and is still active. If that successor has changed, keep both records intact and explain why the series cannot be rolled back through that action. If the series has ended without a successor, the latest completion can be undone.

### DD-052 · Early alerts and existing choices

- Keep the existing day-before alert at **7 p.m.** and the due-day alert at **8 a.m.**, or at the deadline when it is earlier. An old reminder retains its saved preferences after upgrade.
- Add one configurable early alert per dated reminder. Offer common offsets and a custom positive interval in minutes, hours, or days. For a timed reminder, count back from its deadline. For a date-only reminder, use **8 a.m. local time** on the due day as the alert reference. Minutes and hours use elapsed time. For an offset in days, count back calendar days and keep the same local clock time.
- Allow an early alert on its own or together with the standard alerts. Provide an explicit **All alerts off** action. Merge alerts for the same reminder when they become due together and acknowledge each underlying slot on dismissal. An undated reminder schedules no alert.
- Early alerts may also be set as a **PC-only preference** on an iPhone-synced reminder. Apple continues to control its deadline and completion. A sync edit recalculates the local alert from the new deadline, and synced completion or deletion cancels that reminder’s pending notices. PC recurrence stays limited to PC-created reminders. The Shortcut payload and pairing protocol stay as they are.

### DD-053 · Time zones, catch-up, and acknowledgment

- Keep deadlines and recurring rules in PC-local calendar time. After a time-zone change, recompute pending alerts using the new local zone. A previously acknowledged alert stays acknowledged. When daylight saving skips a local time, use the first valid local minute afterward. When a local time occurs twice, use the first occurrence.
- Reuse the tray scheduler. After sleep or restart, show eligible missed alerts together by reminder. Record acknowledgment against the occurrence and alert slot. A late or stale dismissal must leave a rescheduled alert alone.
- Preserve the approved launch behavior for overdue reminders with alerts enabled. An eligible reminder can appear at launch even if its prior scheduled alert was dismissed. An early-only reminder that is still open and due in the future follows missed-alert catch-up for its unacknowledged slot. Preserve quiet creation, including for old imported reminders. If an initial alert time has already passed when a reminder or successor is created, skip that slot and keep future slots eligible. A new early-alert offset configured after its trigger time also starts quietly.

## 3. Integration sequence

| Step | Owner | Deliverable |
| --- | --- | --- |
| **4C.1 · Freeze the rules** | Integration owner | Approve recurrence, edit and undo behavior, all-day alert timing, and time-zone policies before implementation. |
| **4C.2 · Store and scheduler** | Rust store and scheduling workstream | Add a versioned store for series, occurrences, and alert acknowledgments. Upgrade a copy of the 3.2 store. Route completion and deletion through the existing atomic store writer. Use controlled time and zone inputs for deterministic tests. |
| **4C.3 · Editor and desktop behavior** | Desktop workstream | Add Repeat, Early alert, next-date preview, and edit-scope controls. Keep Quick Add at its current defaults. Extend the typed IPC bridge and the same reminder window for the new alert type. Preserve keyboard focus and list scroll behavior. |
| **4C.4 · Verify and review** | Integration owner and independent verification workstream | Package the standalone Windows build with bundled UI. Test an isolated profile and a copy of 3.2 data before reviewing the build on the actual PC and iPhone. |

The store and desktop workstreams can proceed in parallel once the schema and IPC contract are agreed. Existing assignments, organization IDs, paired source identities, sync receipts, and reminder acknowledgments must survive migration. Keep an untouched 3.2-compatible backup and the newer store separately so rollback preserves the earlier build and later work.

## 4. Acceptance and verification

| Requirement | Pass condition |
| --- | --- |
| **REQ-020 v1 · Repeat** | Daily, weekly, monthly, and yearly rules work offline. Cover early, on-time, and late completion, repeated commands, month ends, leap years, end dates, edit scope, and undo. Confirm that Completed keeps the old occurrence and only one successor appears in the active list after restart. |
| **REQ-021 v1 · Early alerts** | Verify timed, date-only, and explicit midnight reminders, custom-only alerts, all-off, undated items, and coincident alerts. Check cancellation when a reminder is completed, deleted, or rescheduled. Keep another reminder’s alert intact. |
| **REQ-004, REQ-009, REQ-010 · Notification regressions** | Run deterministic clock tests for existing schedules, quiet creation, startup overdue catch-up, dismissal, clock changes, and sleep recovery. On Windows, verify delivery while the main window is closed, dismissal, and opening the associated reminder. Use synthetic data and avoid changing the PC’s clock. |
| **REQ-019 and REQ-014 · Workspace and sync** | Verify Smart List counts, completion, grouping, and focus as occurrences advance. Check packaged loopback sync with the window active and in the tray, including events arriving during a read or write. Verify a synced due-date edit and selective alert cancellation. Keep the **4B.2 real-iPhone Shortcut check** open and run it during this integrated review. |
| **Upgrade and recovery** | Reopen a copied 3.2 store with stable assignment and list IDs, receipts, and preferences. Verify a failed upgrade or write leaves the last good data intact. Reopen the preserved 3.2 backup with the previous Windows build. Run strict TypeScript, Vite, and locked Rust tests, then launch the standalone executable with the development server stopped. |

## Approval checkpoint

Approve Phase 4C as a batch, including **fixed-calendar recurrence with one active occurrence**, **skipping missed cycles on completion**, **the 8 a.m. all-day early-alert reference**, and **PC-only early alerts for synced reminders**. The outstanding iPhone check remains part of the next integrated review. Approval of this plan starts development against an isolated store. Everyday rollout remains a separate decision after review.
