# Schoolwork 2 design decisions

| Evidence | Source | Observation |
| --- | --- | --- |
| EV-004 | Requester, revised requirements | Schoolwork must be portable, type safe, memory safe, and use a highly customizable interface. |
| EV-005 | Requester, scope clarification | Portability means running on Windows, macOS, and Linux. |
| EV-006 | Requester, implementation approval | The requester said “Rebuild it” after the revised Tauri plan and comparison with Electron. |
| EV-007 | Requester, follow-up during the rebuild | Use Ubuntu 24.04 LTS with GNOME as the first Linux target. Start fresh and leave the Windows prototype data in place. |
| EV-008 | Requester, startup reminder review | The requester confirmed that startup alerts follow each active assignment’s enabled reminder periods and share a popup with due scheduled reminders. |
| EV-009 | Requester, startup popup follow-up | The requester approved showing overdue unsubmitted assignments with reminders enabled at launch and skipping elapsed reminders when adding an assignment. |
| EV-010 | Requester, Apple Reminders trial | The requester provided the four-row iPhone Shortcut export and approved previewing a manual import, matching by list and creation timestamp, preserving absent items, and skipping elapsed reminders. The sample distinguished intentional midnight with a `Schoolwork-midnight` tag. |
| EV-011 | Requester, deletion follow-up | The requester treats the Apple import as the master list and wants deleted assignments to be added when imported again. |
| EV-012 | Requester, layout follow-up | The requester approved fixing the left menu and right-side header while the assignment list scrolls, and fitting the interface without horizontal scrolling. |
| EV-013 | Requester, version 3 planning | The requester wants a PC version with most or all Apple Reminders features and a single-click, one-way sync from iPhone to PC. |
| EV-014 | Requester, version 3 transport follow-up | One tap on the iPhone works. The requester wants to avoid iCloud. |
| EV-015 | Requester, version 3 phase planning | The requester chose direct Wi-Fi sync and accepts the requirement that the PC is awake. They asked for phased agent work before any coding. |
| EV-016 | Requester, version 3 prototype | The requester approved Phase 1 only. |
| EV-017 | Requester, Phase 1 Test 1 | One-tap HTTPS transfer returned a receipt from the Windows probe after the requester enabled full trust for the hostname test CA. |
| EV-018 | Requester, Phase 1 Test 2 | The Shortcut exported titles, lists, deadlines, completion, creation, notes, flags, priorities, and tags. A rename and due-time edit preserved the creation timestamp. Date-only and explicit midnight returned the same due value. |
| EV-020 | Requester, Phase 2 deletion clarification | Delete reminders created by sync if absent from a later sync. Keep reminders created separately on the PC. |
| EV-019 | Requester, Phase 1 field follow-up | The picker exposed no stable identifier or recurrence rule. The parent reminder exported two subtask names. Nested-loop extraction of individual subtask details was unsuccessful. |
| EV-021 | Requester, Phase 2 checkpoint | Approved implementation of Phase 2 after confirming the source deletion behavior. |

| Decision | Outcome | Evidence and rationale | Related requirements |
| --- | --- | --- | --- |
| DD-001 | Superseded for v2 by DD-004 and DD-006. | The initial Windows-only desktop target was expanded. The local storage and background reminder workflow still apply. | REQ-001, REQ-004 |
| DD-002 | Retained. | Deadline order serves the submission priority workflow. | REQ-001 through REQ-003 |
| DD-003 | Retained. | The requester approved the existing reminder schedule and catch-up behavior. | REQ-003, REQ-004 |
| DD-004 | Tauri 2 with safe Rust for the scheduling and persistence core and strict TypeScript for the interface. Use local HTML and CSS for UI layout. | EV-004 through EV-006. Tauri supports the three desktop targets and lets the scheduling code run in Rust alongside a customizable HTML interface. Platform webviews require testing on each target. | REQ-005 through REQ-008 |
| DD-005 | First Linux target is Ubuntu 24.04 LTS with GNOME. | EV-007 identifies the target to package and verify. | REQ-004, REQ-005 |
| DD-006 | Begin with separate local storage and omit import from the prototype. | EV-007. The user chose a fresh dataset and retention of the prototype files. | REQ-001 |
| DD-007 | Check the enabled periods once per process launch. Merge by assignment in deadline order and keep launch-only acknowledgments in memory. Interpret a timed deadline using its displayed minute. | EV-008. Launch alerts can include items whose scheduled reminder was already dismissed. An overlapping due reminder is shown in the same row and acknowledged when dismissed. Future reminders keep their original schedule. | REQ-009 |
| DD-008 | Include overdue items with reminders enabled in the launch check, including overdue items with acknowledged reminder slots. | EV-009. Overdue work remains urgent across launches until submitted or reminders are turned off. | REQ-009 v2 |
| DD-009 | When creating an assignment, record enabled scheduled reminder slots at or before the save time as accounted for. | EV-009. This skips retroactive popups at creation and preserves later slots. Existing assignment edits continue to use the existing rescheduling rules. | REQ-010 v1 |
| DD-010 | Import a local Shortcut text export using a selected list name and a creation timestamp normalized to UTC. Require explicit choices for timestamp collisions. Preserve local class, reminder preference, and absent assignments on repeat imports. | EV-010. Completion and deadlines come from the export. The timestamp is a match key with collision review. The midnight tag resolves the sample's date-only ambiguity. | REQ-011 v1 |
| DD-011 | Delete locally after title-specific confirmation and allow future Apple imports to add the reminder back. | EV-011. Deletion removes the assignment, scheduled reminders, and any pending startup notice. The master export can add the item again. | REQ-012 v1 |
| DD-012 | Give the assignment list a bounded, keyboard-focusable scroll region and retain the sidebar in the left column. Wrap long text and stack assignment controls at narrow widths. | EV-012. Independent scrolling keeps navigation and header actions available while browsing either list. | REQ-013 v1 |

| Proposed decision | Rationale and tradeoff | Related requirements |
| --- | --- | --- |
| DD-013 | Use one tap on an iPhone Shortcut to write a structured snapshot to a dedicated iCloud Drive folder. Schoolwork applies the snapshot after it reaches Windows and displays its freshness. This uses the Shortcut already tested and requires iCloud for Windows. A Windows-only refresh can consume a prior snapshot, and a fresh fetch from a sleeping iPhone depends on iOS background execution. | REQ-014 v1 |
| DD-014 | Keep the Apple source authoritative for fields exposed by sync. PC-created items and per-PC alert preferences are handled locally. A PC-deleted copy can return on the next fresh sync. The Phase 2 deletion decision supersedes the earlier proposal to keep missing synced records. See DD-024. | REQ-014 v1, REQ-016 v1 |
| DD-015 | Keep the native desktop app and establish Windows first. Test field availability on the actual iPhone. Ship core personal reminder features in 3.0, then add advanced organizer features in follow-up increments. Assess an EventKit companion if the Shortcut omits essential fields. | REQ-014 v1, REQ-015 v1 |
| DD-016 | Migrate a copy of the 2.4.2 data and link existing imported items during the first sync. Resolve ambiguous identities in review before writing duplicate items. | REQ-016 v1 |
| DD-017 | Confirmed direct local Wi-Fi transfer in EV-015, replacing the transport proposed in DD-013. An iPhone tap initiates one-way transfer to an awake Windows PC. A private overlay and hosted relay remain alternatives for future reachability requirements. | REQ-014 v2 |
| DD-018 | Proposed phase sequence and ownership. Prove an authenticated connection on the real devices before parallel receiver and merge work. Freeze the contracts before parallel app and migration work. HTTPS trust, pairing setup, release scope, and missing-item handling await their checkpoints. | REQ-014 v2, REQ-015 v1, REQ-016 v1 |
| DD-019 | Approved Phase 1 is isolated from the assignment store. A temporary HTTPS probe accepts a fixed synthetic title and token and returns an in-memory receipt. Loopback uses test CA trust scoped to the client. The real iPhone test used a temporary hostname CA with full trust enabled. EV-017. | REQ-014 v2 |
| DD-020 | Approved in EV-021. Use a typed, versioned, structured snapshot for selected lists. Carry tested fields and subtask names when serializable as separate values. Store dates separately from optional time, default untagged midnight to date-only, and honor the existing explicit-midnight tag. Support undated reminders. Child metadata and recurrence stay outside the payload supported by this increment. EV-010, EV-018, EV-019. | REQ-017 v1 |
| DD-021 | Approved in EV-021. Match within the selected list by a configured list key and normalized creation timestamp, update Apple-owned fields, and preserve PC-only fields. Apply deletion according to DD-024. Reject ambiguous batches. A new snapshot can restore an item deleted on the PC. Preserve a renamed list's identity by keeping its configured key. Moves between lists use each list's snapshot and can assign a new local ID. EV-011, EV-018. | REQ-017 v1 |
| DD-022 | Approved in EV-021. Keep verified local HTTPS with an explicit trusted certificate and a revocable test credential. Use an isolated durable store, apply a validated snapshot in one commit, and acknowledge only after it persists. Persist the delivery ID and receipt with the data so identical retries are safe and a changed payload cannot reuse an ID. EV-015, EV-017. | REQ-017 v1 |
| DD-023 | Approved in EV-021. Run Phase 2 against synthetic lists and an isolated Rust test store, reusing the v2 matching and atomic write rules where compatible. Confirm representative payload delivery from the actual phone. Move live-store migration, persistent pairing UI, notification integration and desktop feature work to later phases. EV-013 through EV-019. | REQ-017 v1, REQ-016 v1 |

| DD-024 | Source deletion behavior confirmed by the requester. Remove missing reminders created by sync and retain PC-created reminders. Proposed implementation checks absence only in a validated, complete snapshot of the item's source list. Omitted lists and failed transfers provide no deletion signal. | REQ-017 v1 |
| DD-025 | Approved in the Shortcut simplification follow-up. Add a one-list text endpoint using the Test 2 field layout, a selected-list name, a delivery ID, and the original Find Reminders count. Reject malformed rows and count mismatches before applying the complete snapshot. The text list identity derives from its name, so this test keeps the list name fixed. | REQ-017 v1 |
| DD-026 | Proposed. Integrate a local HTTPS listener into the Tauri tray process. Use opt-in list pairing, a protected per-install certificate authority, scoped Wi-Fi reachability, and visible sync status. The real iPhone prototype proved the full-trust setup and highlighted address changes during network switches. | REQ-014 v3 |
| DD-027 | Proposed. Keep the verified text export and JSON pairing token. Obtain a server-issued ticket before reading the list and use it as the delivery ID to reject delayed older snapshots. Persist a bounded digest and receipt history and a per-list commit sequence with the data. | REQ-014 v3 |
| DD-028 | Proposed. Migrate a copy into a separate v3 store. Preview unique legacy links using an explicit source-list mapping and normalized creation time. Review ambiguous matches and verify opening the preserved v2 data during rollback. | REQ-016 v2 |
| DD-029 | Proposed. Pair each list to a stable local source ID. Keep Apple-owned fields read-only on the PC for synced reminders and allow edits to PC-only options. Apply confirmed DD-024 within validated source scope. Verify empty, missing, and renamed list behavior before enabling empty-list deletions on real data. | REQ-014 v3, REQ-016 v2 |
| DD-030 | Proposed. Route sync commits through the same store writer and scheduler as desktop changes. Preserve existing reminder and layout behavior, add undated entries and source filters, and show captured metadata through the existing desktop workflow. | REQ-002–004, REQ-009–013, REQ-014 v3 |

The requester approved DD-026 through DD-030 together by instructing us to proceed after reviewing the Phase 3 plan. The implementation protects the Windows signing key with CurrentUser DPAPI. Credential Manager did not accept a write in the test session. The candidate accepts populated list snapshots and rejects an empty snapshot until the real iPhone test distinguishes an empty list from a missing or renamed one. The legacy review action now validates the displayed delivery and revision before applying it.

**EV-022.** On November 28, 2026, the requester reported a completed Phase 3 rehearsal and a successful review of the corrected Windows candidate. They asked for next steps. Everyday cutover requires separate approval.

| Proposed decision | Rationale | Related requirements |
| --- | --- | --- |
| DD-031 | Use the accepted standalone executable for a separately approved cutover. Verify a v2 backup, migrate into a clean everyday v3 profile, then pair a real list after checking the imported data. Keep v2 available for rollback. | REQ-014 v3, REQ-016 v2 |
| DD-032 | Prioritize PC list organization and editable details in Phase 4A. Preserve stable assignment and source identities, then build richer views and scheduling in Phase 4B. | REQ-015 v1 |
| DD-033 | Investigate the empty, missing, and renamed list cases on the actual phone. If the Shortcut cannot reliably distinguish them, bring back the proposed empty-list review rule for approval before enabling it. | REQ-014 v3 |
| DD-034 | Define PC-local recurrence and early alert semantics at the Phase 4B checkpoint. Keep the currently verified phone field contract unless new evidence supports extending it. | REQ-004 v2, REQ-015 v1 |

**EV-023.** The requester authorized Phase 4A after confirming that everyday iPhone data was unnecessary for development.

**DD-032 implementation.** Stable IDs identify PC lists, groups, and sections. A paired list uses its existing source ID. PC-local placement and task details persist in the assignment store. The candidate can open the previous format without writing and upgrades on its first successful write. It displays HTTP and HTTPS links as copyable text. Phase 4A implements local organization and details, while Phase 4B retains richer views and recurrence.

**DD-033 investigation.** The disposable-list procedure uses a copy of the Shortcut with network requests removed. Evidence from the actual phone is pending. The receiver keeps its existing empty-list behavior during the investigation.

**EV-024.** The requester asked for the next phases to achieve iOS Reminders functionality and UI while preserving the existing sync capabilities.

| Proposed decision | Rationale | Requirements |
| --- | --- | --- |
| DD-035 | Reorder the roadmap to deliver a list-first Windows workspace before scheduling and richer views. Review a synthetic fixture prototype before connecting the redesign to persisted data. Preserve the schoolwork workflow as To submit. | REQ-015 v1 |
| DD-036 | Keep the verified one-way LAN sync independent of the UI and scheduling milestones. Gate changes to empty-list handling, identity, and optional companion support on real-device evidence and review. | REQ-014 v3 |
| DD-037 | Assess advanced personal, collaborative, and platform-dependent features separately and verify Windows, macOS, and Ubuntu on native hosts before offering platform-specific capabilities. | REQ-005 v1, REQ-015 v1 |

The original plan and its verification record remain in the Schoolwork 1 source package.

| EV-025 | Requester, Phase 4B.1 planning | Confirmed REQ-018 v1, DD-038 (sidebar cards & hierarchy), DD-039 (sectioned task pane & details), and DD-040 (isolated prototype in sw4b with synthetic data). Instructed to proceed. |

| DD-038 | Sidebar structure & Smart List cards: Top grid of 5 iOS-style smart cards (Today, Scheduled, All, Flagged, Completed) + To submit schoolwork queue, followed by Pinned Lists, Groups, and Lists. Confirmed by developer in EV-025. | EV-025, REQ-018 v1 |
| DD-039 | Main content & section layout: Section headers with count/toggles and rich task cards (priority indicators, notes, tags, flags, links, subtasks). Confirmed by developer in EV-025. | EV-025, REQ-018 v1 |
| DD-040 | Implementation isolation: Develop 4B.1 prototype in `work/sw4b` with standalone synthetic fixture mode to verify desktop layouts without mutating real user stores. Confirmed by developer in EV-025. | EV-025, REQ-018 v1 |

| EV-026 | Requester, Phase 4B.1 review feedback | Approved recommendations: Option A for sidebar scrolling at minimum size (independent vertical scrolling retained), Option A for To submit filter (active tasks with non-Personal course). Instructed to apply review fixes. |

| DD-041 | Sidebar scrolling at compact viewports: Keep independent vertical scrolling in the sidebar when window height is under 500px, avoiding sudden UI reshuffling and preserving desktop target sizes. Confirmed in EV-026. | EV-026, REQ-018 v1 |
| DD-042 | "To submit" qualification rule: Active tasks with a specified course/class (excluding "Personal") feed into To submit, preserving schoolwork workflow alongside general reminders. Confirmed in EV-026. | EV-026, REQ-018 v1 |

| EV-027 | Requester, Phase 4B.1 second review | Shared second review report (`outputs/Schoolwork-3-Phase-4B.1-Second-Review.md`) covering Apple-synced completion/creation boundary, section keyboard focus retention, section apostrophe handling, and Completed view quick-add visibility. |

| DD-043 | Synced Apple completion protection & creation boundary: Show completion for Apple-synced reminders as disabled/read-only across all views. In paired iPhone lists, replace Quick Add with sync guidance redirecting to Apple Reminders or PC lists. Ensure locally created reminders always have `source: 'pc'`. | EV-027, REQ-018 v1 |
| DD-044 | In-place section collapse & attribute delegation: Toggle `.section-tasks` display and chevron directly on the DOM element via event delegation and `data-section-name`. Retains keyboard focus on the section header button across toggles and prevents apostrophe syntax errors. | EV-027, REQ-018 v1 |
| DD-045 | Context-aware Quick Add visibility: Hide Quick Add input and header add action in Completed smart list to prevent inserting active items outside visible context. | EV-027, REQ-018 v1 |

| EV-028 | Requester, Phase 4B.2 plan approval | Approved REQ-019 v2 and DD-046 through DD-050 with two clarifications: existing iPhone Sync dialog is `#sync-dialog`, and Quick Add uses the current default alert preference (`both`) with undated reminders following existing no-scheduled-alert behavior. Instructed to proceed to implementation. |

| DD-046 | Production shell migration: Refactor `index.html`, `src/styles.css`, and `src/main.ts` in `work/sw4b` to replace the legacy 2-button sidebar with the accepted 4B.1 list-first workspace while preserving existing modal dialogs (`#editor`, `#organizer`, `#sync-dialog`, `#reminders-import`, `#delete-dialog`). Confirmed in EV-028. | EV-028, REQ-019 v2 |
| DD-047 | Optional class, first-import default & view-specific Quick Add: Allow blank `course` (`0..=100` chars) in Rust `Draft::validate`. New paired iPhone imports start with a blank class while preserving existing class values and PC edits (including clearing class). Quick Add uses default alert preference (`both`; undated reminders follow no-scheduled-alert behavior), saves to selected PC list/section or configured/first default PC list (falling back to unassigned when no PC list exists), uses store `today` in Today, requires a due date in Scheduled, sets `flagged: true` in Flagged, requires a non-blank non-`Personal` schoolwork class in To submit, hides in Completed, and redirects in paired iPhone lists. Confirmed in EV-028. | EV-028, REQ-019 v2 |
| DD-048 | "To submit" qualification predicate: Retain `Personal` exclusion from DD-042. A reminder qualifies if and only if `!submitted && course.trim() !== "" && course.trim().toLowerCase() !== "personal"`. Reused identically for the view, badge, and tests. Confirmed in EV-028. | EV-028, REQ-019 v2 |
| DD-049 | Sections, grouping, keyboard & wheel containment: Render sections strictly inside their parent list keyed by stable section IDs with in-place DOM collapse supporting apostrophes. Group Scheduled by date; sort To submit strictly in deadline order. Provide keyboard-focusable Edit button on each row; preserve/restore focus on collapse and completion. Allow independent wheel scrolling on `.sidebar-scroll`, `#assignment-scroll`, and `dialog[open]`. Confirmed in EV-028. | EV-028, REQ-019 v2 |
| DD-050 | Queued sync refresh & selective alert cancellation: Queue a follow-up refresh when `schoolwork-sync-committed` arrives during an in-flight read (`loading`), in-flight write (`changing`), or while `document.hidden`, executing immediately when the active operation completes or the window becomes visible. Synced completion or deletion cancels pending scheduled/startup alerts for that reminder while leaving other reminders' alerts intact. Confirmed in EV-028. | EV-028, REQ-019 v2 |

**EV-031.** On November 30, 2026, the requester asked to keep the actual iPhone test from 4B.2 open and generate the Phase 4C Integration Plan. The standalone Windows candidate passed the native HTTPS checks already recorded. The request leaves device acceptance pending.

| Proposed decision | Rationale | Related requirements |
| --- | --- | --- |
| DD-051 | Use fixed-calendar recurrence with one active occurrence, stable IDs, atomic completion, end dates, explicit edits to this or future occurrences, and bounded undo. | REQ-020 v1, REQ-015 v1 |
| DD-052 | Add a single configurable early alert referenced to the exact deadline or 8 a.m. for all-day reminders. Support early-only and combined alert settings. Keep early alerts as desktop-only settings for synced reminders. | REQ-021 v1, REQ-004 v2, REQ-014 v3 |
| DD-053 | Use PC-local calendar rules and defined daylight-saving resolution. Persist slot acknowledgments, keep the approved overdue launch and quiet-creation behavior, and verify restart, sleep, and rescheduling with controlled test time. | REQ-004 v2, REQ-009 v2, REQ-010 v1, REQ-021 v1 |

| EV-029 | Verification agent, Phase 4B.2 independent verification | Verification report (`outputs/Schoolwork-3-Phase-4B.2-Verification.md`) confirmed Rust core changes passed all 26 core tests + 3 new acceptance tests (blank class validation, first-import blank class, repeat sync class preservation, and selective notice cancellation). The production frontend integration (`index.html`, `src/main.ts`, `src/styles.css`) is marked pending to complete the increment. |

| EV-030 | Native verification agent, Phase 4B.2 packaged build review | Verification report (`outputs/Schoolwork-3-Phase-4B.2-Native-Verification.md`) identified 4 regressions in the packaged executable: (1) `plugin:event|listen` ACL permission missing for main window event listener, (2) `setupOrganizer` callback not called on snapshot update, (3) section grouping by display name instead of stable ID causing merge collisions and missing section in Quick Add, and (4) keyboard focus lost to document body upon completing focused task. |

| EV-032 | Requester, Phase 4C plan approval | Approved REQ-020 v1 (Repeat), REQ-021 v1 (Early alerts), and DD-051 through DD-053 as presented in the Phase 4C Integration Plan. Instructed to proceed with implementation in `work/sw4c`. |

| DD-051 | PC-local recurrence: Fixed calendar recurrence with one active occurrence, stable IDs, atomic completion advancing, end dates, month end clamping with anchor retention, explicit edits to this or future occurrences, and bounded undo. Confirmed in EV-032. | EV-032, REQ-020 v1 |
| DD-052 | Early alerts and existing choices: Add a single configurable early alert per dated reminder, referenced to the exact deadline minute or 8 a.m. local time for all-day reminders. Support early-only, combined, and all-off alert preferences. Available as a PC-only preference on iPhone-synced reminders. Confirmed in EV-032. | EV-032, REQ-021 v1 |
| DD-053 | Time zones, catch-up, and acknowledgment: Recompute pending alert schedules upon local time zone / DST changes. Missed alerts catch up together upon sleep/restart. Preserve overdue startup alerts and quiet creation for elapsed intervals. Confirmed in EV-032. | EV-032, REQ-021 v1, REQ-004 v2, REQ-009 v2, REQ-010 v1 |
