# Schoolwork 2 project state

## Baseline

Schoolwork helps the requester prioritize school assignments and receive desktop reminders after closing the main window. The requester is the sole user and review decision-maker. The first Windows prototype and its data are retained. The requester approved the cross-platform rebuild in chat, specified Ubuntu 24.04 LTS with GNOME for the first Linux target, and chose to start with fresh assignment data.

| Requirement | Current acceptance criteria | Decisions |
| --- | --- | --- |
| REQ-001 v2 | Create and edit assignments with title, class, date, and optional time. Reload from local storage after restart. Use a new store and preserve the prototype data. | DD-002, DD-004, DD-006 |
| REQ-002 v1 | Show active work by deadline, including overdue work and labels for today and tomorrow. Sort untimed work at the end of its due day. | DD-002 |
| REQ-003 v1 | Move submitted work to the Submitted view and suppress its reminders. Reopen to return it to the active list. | DD-002, DD-003 |
| REQ-004 v2 | Preserve the 7 p.m. day-before and 8 a.m. due-day reminders. Use earlier due times when applicable. Verify window-closed, deadline-edit, dismissal, and sign-in catch-up behavior on supported desktop targets. | DD-003, DD-004, DD-005 |
| REQ-005 v1 | Build and run on Windows, macOS, and Ubuntu 24.04 LTS with GNOME. Verify packages and desktop integrations on each target. | DD-004, DD-005 |
| REQ-006 v1 | Pass strict TypeScript checks and validate persisted records and IPC payloads. | DD-004 |
| REQ-007 v1 | Forbid unsafe code in the project's Rust crates. | DD-004 |
| REQ-008 v1 | Keep the interface in editable HTML and CSS, with scheduling and persistence in Rust. | DD-004 |
| REQ-009 v2 | At process launch, show a single deadline-ordered popup for overdue unsubmitted assignments with reminders enabled and for active assignments in their enabled reminder periods. Use 7 p.m. through the end of the previous day, and 8 a.m. through the displayed deadline minute on the due date. Earlier deadlines qualify in their deadline minute. Include eligible assignments whose scheduled reminder was dismissed, merge overlapping reminders, and retain future scheduled reminders after dismissal. | DD-003, DD-007, DD-008 |
| REQ-010 v1 | Adding a new assignment skips its enabled reminder times at or before creation. Future reminders still fire as scheduled. An eligible new assignment can appear in the next launch popup. | DD-009 |
| REQ-011 v1 | Preview and manually import one Apple Reminders list from the approved Shortcut text format. Preserve dates, explicit midnight, and completion. Match repeat imports by list and creation timestamp, resolve collisions in the preview, flag invalid or undated rows, preserve absent assignments, and skip elapsed reminders for newly imported work. | DD-010 |
| REQ-012 v1 | Confirm and permanently delete an assignment from either view, cancel its reminders, and offer a deleted Apple reminder as an addition on a later import. | DD-011 |
| REQ-013 v2 | The assignment list scrolls vertically in both views. Wheel input outside the list and open dialogs leaves the panel in place, and reaching a list edge does not scroll the shell. Long text, actions, and dialogs fit at the default and minimum supported window sizes without horizontal scrolling. | DD-012 |

## Current increment

Version 2.4.1 confines assignment scrolling to the right-hand list and makes long titles, dates, and controls fit smaller windows.

## Verification and review

The prior Windows prototype's evidence is preserved in the Schoolwork 1 source package. For version 2.2, review by adding an assignment that is already in a reminder period, then quitting from the tray and relaunching with an overdue assignment present. The version 2.1 evidence below covers startup alerts in enabled reminder periods before overdue items were explicitly included.

| Criteria | Result | Evidence |
| --- | --- | --- |
| REQ-001 v2, REQ-002 v1, REQ-003 v1 | Pass on Windows | The release executable displayed the seeded assignments in deadline order, saved a new assignment, and moved it to Submitted. The Rust tests verified reopening, reloading persisted data, and atomic write failures. |
| REQ-004 v2, Windows application behavior | Partial pass | Starting the executable with its background argument displayed a missed reminder without opening the main list. The reminder reopened the list. A reminder generated for a newly saved assignment stayed visible after closing the main window. Rust tests covered reminder timing, dismissal persistence, edits, and cancellation on submission. |
| REQ-004 v2, Windows sign-in | Pending | Windows startup settings returned Access is denied in the test session. The test used the background launch argument directly. No sign-out or sign-in was performed. |
| REQ-005 v1, Windows | Pass for x64 executable | A release build completed with Rust 1.100.0 and the Microsoft C++ toolchain. The standalone executable was tested on Windows with WebView2. |
| REQ-004 v2 and REQ-005 v1, macOS and Ubuntu | Pending | Package configuration and build instructions are included. Native packages and desktop integration remain unverified. This session has no macOS host and access to its local WSL and Docker Linux backends was denied. |
| REQ-006 v1, REQ-007 v1 and REQ-008 v1 | Pass for project code | The TypeScript check and frontend production build passed. All six Rust core tests passed, including malformed data and the frontend serialization contract. Both project Rust crates forbid unsafe code. UI files are editable HTML and CSS. |
| REQ-009 v1, Schoolwork 2.1 | Pass on Windows | A fresh foreground launch showed one deadline-ordered urgent popup. It combined a missed reminder, an already acknowledged assignment in its due-day period, and an assignment with both launch and scheduled reminders. Disabled, submitted, and out-of-period fixture rows were excluded. After dismissal, a fresh background launch showed the two in-period assignments without the acknowledged catch-up. The TypeScript production build and all nine Rust tests passed. |
| REQ-009 v2 and REQ-010 v1, Schoolwork 2.2 | Pass on Windows | A foreground launch showed an already acknowledged overdue assignment and excluded overdue submitted and muted assignments. Adding an assignment due that day with both reminder options enabled saved it without showing a popup. A fresh background launch showed the overdue assignment first and the newly saved assignment second. All eleven Rust tests passed, including future-slot delivery after quiet creation, and the strict TypeScript production build passed. |
| REQ-011 v1, Schoolwork 2.3 | Pass for text paste on Windows | The supplied sample previewed and saved as three active assignments and one submitted assignment. The same text re-previewed as four unchanged. A simulated rename and deadline change previewed the old and new values and updated the saved assignment with its original ID. Saved data preserved date-only and tagged midnight. The strict TypeScript production build and all 15 Rust tests passed, including collision choices, skipped rows, and preservation of omitted assignments. |
| REQ-011 v1, verification still open | Pending | The native file picker could not be exercised in the restricted Windows test session. An iPhone re-export after a real rename remains a review check. Native macOS and Ubuntu checks are pending. |
| REQ-013 v1, Schoolwork 2.4.1 | Pass on Windows | Each view had 25 fixture assignments. At the 970 × 680 default and 520 × 470 minimum content sizes, mouse-wheel scrolling moved the list while the left menu and right header stayed in place. Long unbroken titles and class names wrapped. Horizontal wheel input did not displace either list at minimum size. The editor and import form fit the minimum width and their buttons were reachable by vertical scrolling. |

For the 2.3 Windows review, paste the Schoolwork Test export, preview and import, then preview the same list again. Cross-platform acceptance is pending native verification on macOS and Ubuntu 24.04 LTS with GNOME, plus sign-in verification on Windows.

## Candidate artifacts

The Schoolwork 2.0 Windows executable is `Schoolwork-2-Windows-x64.exe` with SHA-256 `bcfd1f04789e7d742783cab0e00ef975662b8afb4a0c1fb1f074e0548d02a776`. The source packages preserve the build configuration, tests, and dependency locks.

The tested Schoolwork 2.1 Windows executable is `Schoolwork-2.1-Windows-x64.exe` with SHA-256 `522eb6a9537c418cd9761f23f17f2f05c1233278addcce6158947f9ab4ffdc64`. Its matching source package is `Schoolwork-2.1-source.zip`.

The tested Schoolwork 2.2 Windows executable is `Schoolwork-2.2-Windows-x64.exe` with SHA-256 `76234d409997160d9add80db02bdb1647c5c5a45c812fc10280defcd98874e61`. Its matching source package is `Schoolwork-2.2-source.zip`.

The tested Schoolwork 2.3 Windows executable is `Schoolwork-2.3-Windows-x64.exe` with SHA-256 `64cf57b6b9956f6179248f07588cd666b969aa8403332cca8ff5a2c12c3ce7e3`. Its matching source package is `Schoolwork-2.3-source.zip`.

The Schoolwork 2.4 Windows executable is `Schoolwork-2.4-Windows-x64.exe` with SHA-256 `4480e0b0fda0cb1f922edd4e81216b2d7a8b78345fab775a6c1447935e057e89`. All 16 Rust tests and the strict TypeScript build passed. The Windows UI showed the task-specific delete confirmation. Rust tests verified deletion in both states, dismissal of pending startup reminders, persistence, and reimport as new assignments.

The tested Schoolwork 2.4.1 Windows executable is `Schoolwork-2.4.1-Windows-x64.exe` with SHA-256 `5f763ef470d52c240ea4974df1f061a06bcbf077c4712266f74c79f562ff7ffb`. The strict TypeScript build and all 16 Rust tests passed.

The Schoolwork 2.4.2 Windows build is `Schoolwork-2.4.2-Windows-x64.exe` with SHA-256 `9614684981f969a7e0555988465521e0f9c4e39f631a681cd6fbe437ce8e170a`. Wheel routing tests covered the shell, list, open dialogs, and zoom. The strict TypeScript build and 16 Rust tests passed. Native verification of the new patch remains pending because the previous single-instance version was open.

## Version 3 planning checkpoint

The requester wants a Windows reminders app with broad Apple Reminders feature coverage and one-click, one-way iPhone-to-PC sync. The requester confirmed direct Wi-Fi sync after one-time setup, with a tap on the iPhone and the Windows PC awake. Apple remains authoritative for items imported from the phone. The design and acceptance details below await approval. See DD-014 through DD-018 in [the design decision log](DESIGN_DECISIONS.md).

| Proposed requirement | Priority | Acceptance checks |
| --- | --- | --- |
| REQ-014 v2 | First increment | After one-time pairing, a tap on the iPhone Shortcut transfers the selected lists directly over a reachable local Wi-Fi network to an awake Windows PC running Schoolwork. A completed update is acknowledged and last-successful-sync time is visible. Verify across two lists with a rename, due-date edit, completion, date-only and midnight deadlines, duplicate delivery, invalid input, unreachable PC and retry, and re-adding a locally deleted assignment. Version 1 proposed iCloud Drive as the transport. |
| REQ-015 v1 | First release | Windows users can organize and search PC reminders with lists, groups, pinned lists, sections, subtasks, tags, priorities, notes, links, standard smart views, and date, early, and recurring reminders. Verify local and synced capability separately for each field, along with offline desktop use. |
| REQ-016 v1 | First release | Upgrade a copy of 2.4.2 data with assignment identity, completion, deadlines, and reminder preferences preserved. Link the first sync to existing imports and present ambiguous matches for review. Verify migration, repeated sync, and recovery of the pre-upgrade data. |

### Proposed agent phases

1. Prove the connection using a test reminder on the actual iPhone and awake Windows PC. A transport agent investigates private-network reachability, pairing, and HTTPS trust. A Shortcut agent checks field coverage and one-tap delivery. Gate later implementation on verified receipt, clear failure on an unreachable PC, and an approved one-time setup.
2. Freeze the payload, identity, and receipt contracts. A receiver agent, a merge agent, and a verification agent work in parallel. Test an atomic update using two synthetic lists, duplicate delivery, a fresh sync after local deletion, rejected input, and preservation of the last good state. Confirm Apple-side removal handling before implementing affected merge behavior.
3. Build the Windows app after the storage and UI contracts are agreed. A migration agent owns versioned storage and a rehearsed 2.4.2 upgrade. A desktop agent owns pairing, status, lists, search, and standard smart views. A reminder agent owns notification behavior and its regression tests. Integrate against copied data before using the live store.
4. Add desktop features in reviewable batches. Divide list organization, scheduling, and search and metadata into independently testable work. Use the field coverage checklist from Phase 1 to distinguish phone-synced features from PC-local capabilities. Confirm the initial release scope before dependent work.
5. Review the Windows candidate on the real devices, verify upgrade and recovery, and package the approved build and source. An independent verification agent reviews the integrated candidate.

Each phase has one integration owner. Agents use separate modules or work copies and integrate through a reviewed contract. The initial release feature cutoff remains open. The requester confirmed removal of missing sync-created items from complete snapshots of their source lists. The last Windows candidate is Schoolwork 2.4.2, recorded above.

### Phase 1 verification

The requester approved the test prototype. The receiver and Shortcut guide are in `work/schoolwork-v3-phase1`. All seven receiver tests passed. On Windows, a live loopback client validated the generated CA and received the same receipt twice for the approved synthetic title. The test rejected an untrusted certificate, invalid pairing token, and non-synthetic title, and reported the stopped receiver as unreachable.

On November 28, 2026, the requester enabled full trust for the temporary hostname test CA and reported a successful receipt from the real iPhone Shortcut. The field test returned completed and undated items. The creation timestamp stayed the same after a rename and due-time edit. Date-only and explicit midnight exported identically. The picker exposed neither a stable identifier nor recurrence rules. The Grocery reminder exposed Milk and Water through its subtask property. The nested-loop attempt did not verify individual subtask metadata. An intentional stopped-receiver test and recovery from the phone remain to be recorded.

### Phase 2 implementation

**REQ-017 v1.** A versioned snapshot from two synthetic iPhone lists passes through an authenticated LAN HTTPS receiver and merges atomically into an isolated test store. A response acknowledges a committed import and reports counts. Verify the real Shortcut path, repeated delivery, edits, completion, local deletion and restoration, deletion of missing sync-created items from complete snapshots of their source lists, preservation of PC-created items and unselected lists, and recovery from a rejected or interrupted transfer. This verifies the import engine and transport for REQ-014 v2. App integration and REQ-016 migration follow in Phase 3.

1. Review and freeze the snapshot, matching, and receipt contracts in DD-020 through DD-023. Verify the actual Shortcut can send the structured payload. Keep the two-list test data synthetic through this increment.
2. The receiver agent implements authenticated HTTPS, request limits, version validation and acknowledgments. The merge agent implements identity matching and transactional persistence in a scratch Rust store. The verification agent prepares independent synthetic fixtures and verifies the combined path. The integration owner freezes the shared contract before parallel implementation and packages the tested prototype and Shortcut instructions.
3. Verify add and update counts, unchanged repeats, same-ID retries, local deletion followed by a fresh snapshot, source deletion in a complete list snapshot, an explicitly empty source list, preservation of PC-created items and omitted lists, and unchanged state after ambiguous, malformed, or unauthorized input. Check date-only, explicit midnight, undated items, completion and subtask name round trips. Compare timestamps after restart, confirm the last good state and receipt survive a lost response or failed write, and run the controlled unavailable-PC and retry test on the iPhone.

The requester approved Phase 2 implementation after confirming the deletion rule. Schoolwork 2.4.2 remains the desktop candidate. Phase 2 uses an independent test prototype. Real records, pairing UI, upgrade and reminder behavior are covered by later checkpoints.

### Phase 2 verification and review

The Windows x64 candidate is `Schoolwork-3-Phase-2-Prototype.zip` with SHA-256 `741371ef493a546b00cb7929a6bdcf32f91e239ea8be72b4421069dcd476cd13`. The package contains the tested release executable, source and lockfile, the Python TLS receiver, tests, a sample snapshot and setup instructions.

| Criteria | Result | Evidence |
| --- | --- | --- |
| REQ-017 v1, Windows merge and loopback transport | Pass | Four Rust tests and eight Python tests passed. The latter include HTTPS integration against the packaged Windows release. They verified two-list updates, typed due fields, stable IDs across edits, scoped deletion, local protection and restoration, rejected input and retained last good state, and receipt replay after losing the response and restarting. |
| REQ-017 v1, bundled example | Pass on Windows CLI | The example added three items, returned the original receipt on an exact retry, and returned three unchanged on a fresh delivery. |
| REQ-017 v1, iPhone acceptance | Pending | Use the setup guide on the actual iPhone to verify the fixed example, full selected-list extraction, and the phone's unreachable-PC and retry behavior. Phase 1 already verified a single synthetic phone POST. |

The test ledger stores snapshots for replay and assumes fresh deliveries are sent in source order. Review this design before using real data. User acceptance is pending the iPhone review.

The requester approved a simpler Shortcut that reuses the Test 2 text. The updated candidate is `Schoolwork-3-Phase-2-Text-Sync.zip`, SHA-256 `c352973d6dbb6d0499ea377f058d4204f741d52310ebc476aa652074278dcc62`. All nine Python tests passed against the packaged release binary. The additional HTTPS test verifies text import, receipt replay, subtask names, explicit midnight, rejection of a missing export when the count is nonzero, and deletion for an explicitly empty list. The Rust merge executable is unchanged. The actual iPhone Shortcut remains pending.

On November 28, 2026, the actual iPhone passed initial import (7 added), a fresh repeat (7 unchanged), and deletion (1 deleted, 6 unchanged). The final receipt and six remaining records were verified in the Windows test store. This run used the extracted receiver with its later JSON pairing-token fallback and diagnostics. The ZIP predates those changes. Real-device edit and offline recovery checks and final user acceptance remain pending.

The requester then reported edit receipt `b0c37f51-32df-4d35-8bd8-1126548403a6`. The Windows store confirmed one update, five unchanged and zero additions or deletions. The offline recovery check and final user acceptance remain pending.

The requester reported successful recovery after the stop-and-restart check. The Windows store confirmed delivery `20261128183108936` with six unchanged and zero additions, updates or deletions. The recoverable tested candidate is `Schoolwork-3-Phase-2-Verified-Prototype.zip`, SHA-256 `44e19fc7ebe8e3e3fcad97b272b2c1ac280347112a6b31e1fcf41f2235b22925`. It packages the actual receiver used with the iPhone, the unchanged Windows merge executable, and updated Shortcut instructions for sending the pairing token in the encrypted JSON body. Five receiver unit tests passed on the packaged files. Real-device import, repeat, edit, deletion and recovery are verified for the one-list text path. Desktop app integration belongs to Phase 3.

### Phase 3 Windows candidate

See [Schoolwork 3 Phase 3 Integration Plan](../../outputs/Schoolwork-3-Phase-3-Integration-Plan.md) for REQ-014 v3 and REQ-016 v2, agent assignments, and review gates. The requester approved implementation and asked to finish it. Live-data migration remains a separate checkpoint.

The Windows x64 3.0.0 candidate implements an embedded Rust HTTPS listener, DPAPI protection of the CA signing key, iPhone pairing and sync status, tickets and durable receipts, source-scoped deletion, a separate v3 store and copied-data migration, and desktop source filters and notification integration. The legacy approval command requires the exact reviewed delivery and store revision. Empty source snapshots are rejected pending real-device evidence on how Shortcuts behaves for empty, missing, and renamed lists.

| Check | Result |
| --- | --- |
| Rust core | 22 tests passed, including migrated identity, legacy links, deadline and notification behavior, stale deliveries, and scoped deletion. |
| Rust transport | Five tests passed, including the trusted HTTPS loopback path and a Windows DPAPI signing-key round trip that restored the same CA on reopening. |
| Desktop UI | Strict TypeScript and Vite build passed. Mocked Chromium smoke passed at the minimum window width, including list filters, undated items, source-owned fields, pairing UI, and delivery-bound legacy approval. |
| Native Windows release | The background Tauri executable passed loopback HTTPS with certificate validation, a real ticket, durable sync, exact receipt replay, and stale request rejection in an isolated test folder. |
| User review | The requester reported that the rehearsal was completed and the review passed. Acceptance applies to the reviewed Windows candidate. Everyday rollout remains a separate authorization. |

The user's first launch exposed a packaging error. The original release executable was built without Tauri's custom protocol and tried to load the development server. `Schoolwork-3-Windows-x64-Standalone.exe` supersedes it. With no process listening on development port 1420, the rebuilt native WebView loaded the bundled interface and initialized the assignment view through desktop IPC. The native tray-process HTTPS smoke test passed again.

### Phase 3 acceptance and next checkpoint

On November 28, 2026, the requester reported that the rehearsal “has been completed” and the review “passed successfully.” Record this as product acceptance of the corrected standalone Windows x64 candidate, SHA-256 `2abb6eb4505ff2036e28e693d0cb5f707ecdbaabc12ec3d4487897adce277f6b`. The requester asked for the next plan. Their report did not authorize switching the everyday store.

The [Everyday cutover and Phase 4 plan](../../outputs/Schoolwork-3-Phase-4-and-Cutover-Plan.md) proposes an optional walk-through to move to everyday v3 use and separately proposes the organization and task-details increment for REQ-015 v1. The Phase 4 proposal keeps empty-list deletion gated on evidence and postpones recurrence behavior decisions to the scheduling increment. The next checkpoint is explicit approval for either cutover or Phase 4A.

The requester approved the everyday Windows cutover and explicitly declined the 2.4.2 migration because the iPhone supplies the same data. After the requester quit the rehearsal from the tray, the reviewed standalone executable was relaunched from the regular desktop. The new app window showed zero active and zero completed assignments. The everyday launch is verified and no store was migrated. Pairing and first sync in the everyday profile remain pending. Phase 4A remains unapproved.

### Phase 4A Windows candidate

The requester then authorized Phase 4A. The implementation used an isolated source copy and synthetic fixtures. The everyday profile did not receive a data upgrade. Schoolwork 3.1 reads the Phase 3 store format and upgrades it atomically on the first successful write. Existing assignment IDs, Apple source IDs, and sync receipts carry forward.

The organizer supports PC lists, groups, pins, list ordering, and sections. Use the task editor for local notes, tags, flags, priority, copyable web links, and subtasks with completion. Paired Apple lists can be grouped, pinned, or reordered after their first sync. Apple-owned reminder fields remain read-only.

| Check | Result |
| --- | --- |
| Core | 26 tests passed, including old-file read compatibility, placement and details persistence, and preservation of a paired list's group and pin after repeat sync. |
| Transport | Five tests passed, including trusted HTTPS, replay, and empty-list rejection. |
| Native Windows bundle | Production WebView assets and IPC worked on Windows. The executable read a synthetic Phase 3 store without rewriting it, then atomically saved a list, group, section, pin, and task details. A native tray-process HTTPS smoke test verified a durable sync, exact receipt replay, and rejection of an older delivery. |
| User review | Review the copied or synthetic Windows profile. The empty-list investigation guide is ready. Results from the actual iPhone remain pending, and the receiver continues rejecting empty snapshots. |

The Phase 4A executable and source package are review candidates. Everyday use of 3.1 and Phase 4B are separate checkpoints.

The requester clarified that iOS Reminders is the product reference. The next proposed increment is a list-first redesign that matches familiar Reminders workflows in a distinct Windows interface. It brings list navigation, Smart Lists, sections, and quick creation into the main workspace. The existing one-way iPhone sync and schoolwork deadline behavior inform that design. Implementation scope awaits review.

The requester asked to replan the later phases around iOS Reminders functionality and UI while retaining sync. The [Reminders roadmap](../../outputs/Schoolwork-3-Reminders-Roadmap.md) supersedes the previously proposed post-4A sequence. It proposes a list-first design review in 4B.1 before store integration, then scheduling, deeper organization, sync fidelity, advanced features, and platform verification. Phase 4A remains a candidate. The next checkpoint is approval to prototype the list-first workspace. No new implementation or rollout was authorized by this planning request.

## Increment 4B.1 · List-first workspace design prototype

**REQ-018 v1.** Prototype a Windows layout using synthetic data. Put **Today, Scheduled, All, Flagged, Completed** and **To submit** in the sidebar along with pins, collapsible groups, and personal lists. Show the selected list and its sections in the main pane. Bounded vertical scrolling with layout containment at 970 × 680 and 520 × 470.

- Confirmed decisions: DD-038, DD-039, DD-040 (EV-025).
- Workspace: `work/sw4b` (isolated from `sw4a` and everyday storage).
- Status: Independent review completed on November 29, 2026. Partial pass for REQ-018 v1. The baseline layout and mouse navigation work at both target sizes. Missing collapse and keyboard controls, stale list badges, and overflow with valid long labels require a new pass before design sign-off. User review and approval for store integration remain pending.

See the [Phase 4B.1 review](../../outputs/Schoolwork-3-Phase-4B.1-Review.md) for the tested prototype hash, browser checks, and findings. The review did not change the prototype or the everyday store.

### Review Refinement (November 29, 2026)
- Review feedback from `outputs/Schoolwork-3-Phase-4B.1-Review.md` triaged and confirmed (EV-026, DD-041, DD-042).
- Applying required fixes: collapsible groups and sections with aria-expanded, layout containment for unbroken 100/160 character text, keyboard-focusable semantic controls with focus-visible styles, live list badge recalculation, paired iPhone list fixture and indicators, and an interactive synthetic Quick Add input.

- Refined prototype: `work/sw4b/prototype.html` (SHA-256: `3e7ceae5e08c7c4e6b7bf19a61d1fa9a364889b79b0476427e415b860bb66f47`).
- All 6 review findings resolved: collapsible groups and sections with aria-expanded, layout containment on unbroken long strings, keyboard-accessible semantic controls with focus-visible, reactive badges for lists and groups, paired iPhone indicator state, and interactive synthetic Quick Add.
- Ready for re-review.

### Second independent review (November 29, 2026)

The [second review](../../outputs/Schoolwork-3-Phase-4B.1-Second-Review.md) verified the submitted artifact hash and confirmed fixes for long-text containment, ordinary collapse, keyboard reachability, and reactive badges at both target sizes. REQ-018 v1 remains a partial pass. The paired view still permits Apple-owned changes, section toggling loses focus, and apostrophes in section names break toggling. Quick Add from Completed also saves out of view. The prototype and everyday store were left intact. Design sign-off and 4B.2 approval remain pending.

### Second Review Refinement (November 29, 2026)
- Triage and fixes for second review findings (`outputs/Schoolwork-3-Phase-4B.1-Second-Review.md`, EV-027, DD-043, DD-044, DD-045).
- Synced Apple completion buttons are disabled and read-only across all views; clicking does not mutate state.
- In paired iPhone lists, direct Quick Add is replaced with an informative notice directing creation to iPhone Apple Reminders or switching to a PC list; all locally added tasks strictly carry `source: 'pc'`.
- Section collapsing operates in-place via event delegation on `task-container` with `data-section-name`, retaining keyboard focus on the section toggle button and supporting apostrophes (e.g. `Lab's work`).
- Quick Add and header action are hidden when viewing the Completed list.
- Revised artifact: `work/sw4b/prototype.html` (SHA-256: `22de16774cdb3fc39d6c5f50da7286605483ddf74585b55cf047732d2dd20f5d`).
- All 4 checks verified passing.

### Follow-up independent review (November 29, 2026)

REQ-018 v1 passed on the revision with SHA-256 `22de16774cdb3fc39d6c5f50da7286605483ddf74585b55cf047732d2dd20f5d`. At 970 × 680 and 520 × 470, independent Chromium assertions verified Apple completion protection in the paired list and All, the redirect to General for PC creation, focus retention, apostrophe-safe collapse, and disabled creation in Completed. Long-text containment, counts, and independent scrolling passed again. The [review record](../../outputs/Schoolwork-3-Phase-4B.1-Second-Review.md) contains the evidence. Requester design sign-off and Phase 4B.2 authorization remain pending.

### Phase 4B.2 proposal review (November 29, 2026)

REQ-019 v1 and DD-046 through DD-048 were proposed in chat for feedback. The review identified a conflict between list-derived classes and To submit, an older-reader rollback issue if blank classes are written, unspecified Quick Add destinations and Smart List rules, and a sync refresh that can drop events during a read or write. The production mouse-wheel handler also needs to allow the approved compact-sidebar scrolling. Revise the plan to cover shared view predicates and stable list and section IDs, safe Quick Add defaults, native Windows and actual iPhone checks, and a rehearsal with compatible backup data. These observations do not confirm new design decisions or authorize 4B.2 implementation.

## Increment 4B.2 · Production Workspace Integration Implementation (In Progress)
- Implemented DD-047 in `core/src/lib.rs` and `core/src/sync.rs`:
  - `Draft::validate` now permits empty/blank class (`course.chars().count() <= 100`).
  - First-import paired Apple Reminders items default to blank class (`""`) while preserving existing class values and PC edits across repeat syncs.

### Independent Phase 4B.2 verification (November 29, 2026)

The [verification report](../../outputs/Schoolwork-3-Phase-4B.2-Verification.md) records a partial result. The locked core suite passed 26 tests, and three isolated acceptance tests verified optional class, backup rollback, class preservation on repeat sync, and selective store notice cancellation. TypeScript and Vite built successfully from a scratch copy. The production HTML, main TypeScript entry point and stylesheet are byte-identical to Phase 4A. The list-first workspace, Quick Add, and queued refresh still need implementation. Packaged Windows workspace and actual iPhone verification await the integrated build. No change was made to the app code or everyday data during review.

### Independent Verification Status (November 29, 2026)
- **Status: Incomplete (Core Passed, Workspace Integration Pending)**.
- Evidence recorded under EV-029:
  - `AC-019.1` (Store compatibility & rollback): **Pass** at Rust store boundary.
  - `AC-019.3` (To submit & import parity): **Pass** at Rust store boundary (new imports start with blank class, preserve PC edits).
  - `AC-019.6` (Selective notice cancellation): **Pass** at Rust store boundary (affected notices canceled on synced complete/delete, third notice preserved).
  - `AC-019.2`, `AC-019.4`, `AC-019.5`, and integrated parts of `AC-019.3` / `AC-019.6`: **Pending** production frontend integration in `index.html`, `src/styles.css`, and `src/main.ts`.

### Integrated workspace verification (November 29, 2026)

The new production workspace is present. The [native verification report](../../outputs/Schoolwork-3-Phase-4B.2-Native-Verification.md) supersedes the earlier frontend-pending status. A clean Windows build passed. Native checks verified the six Smart List controls, tested Quick Add defaults, long-string containment at both viewport sizes, and durable tray HTTPS sync. REQ-019 v2 remains a partial pass. The native event listener is denied by Tauri ACL, the organizer dialog omits existing lists, same-named sections merge and lack section-specific Quick Add, and completion drops keyboard focus. Actual iPhone review and technical sign-off are pending.

### Phase 4B.2 follow-up candidate (November 30, 2026)

The updated 3.2.0 build passed strict TypeScript, Vite, and locked Windows release packaging. The follow-up resolved stale lockfile versions, partial section-selector state, completion focus fallbacks, and IPC decoders rejecting the newly valid blank class. The packaged WebView passed organizer population, two identically named sections with distinct IDs, section-specific Quick Add, and focus after collapse or completion. Native HTTPS receipt delivery refreshed the open workspace with polling disabled. A simulated hidden WebView refreshed on visibility change, and a separate native tray-process HTTPS smoke test passed. Controlled read/write overlaps, native notification-window cancellation, and actual iPhone acceptance remain pending. Review the candidate on synthetic or copied data before everyday use.

### Phase 4C planning checkpoint (November 30, 2026)

The requester asked to keep 4B.2’s actual iPhone check open and generate the Phase 4C plan. The device check is carried into the next integrated review, alongside the pending read/write overlap and native alert cancellation checks. It does not block Phase 4C development on isolated data. The [4C integration plan](../../outputs/Schoolwork-3-Phase-4C-Integration-Plan.md) proposes REQ-020 v1, REQ-021 v1, DD-051 through DD-053, and regression checks for the already approved scheduler. Phase 4C implementation and everyday rollout have not been authorized by the planning request.

### Phase 4B.2 Native Verification Status (November 29, 2026)
- **Status: Partial Pass (Packaged build regressions identified)**.
- Evidence recorded under EV-030:
  - Verified: Clean offline Windows build succeeded, 26 core Rust + 5 transport tests passed, 6 Smart Lists loaded, To submit excluded Personal, layout contained with long labels at 970x680 and 520x470, sidebar wheel scrolling allowed, native tray HTTPS accepted ticket/snapshot and saved assignment.
  - Regressions triaged for immediate fix:
    1. **AC-019.6**: Configure Tauri capability/ACL for `core:event:allow-listen` on main window and surface errors.
    2. **DD-046**: Pass organizer snapshot to `updateOrganizer(snapshot.organizer)` in `update()` so list/group edit controls populate in `#organizer`.
    3. **AC-019.4 / AC-019.5**: Key sections by stable section ID instead of display name to avoid collisions with duplicate names like `Lab's work`, and expose active section selector to Quick Add.
    4. **AC-019.5**: Restore keyboard focus to adjacent task row or container when a focused task is completed.

## Increment 4C · Repeat (PC Recurrence) and Configurable Early Alerts (In Progress)
- **Status: Planning Confirmed (EV-032, DD-051, DD-052, DD-053)**.
- Established isolated development environment in `work/sw4c`.
- Core requirements:
  - **REQ-020 v1 (Repeat)**: Daily, weekly, monthly, yearly recurrence for dated PC-created reminders with intervals, optional end date, skipping missed cycles, clamping month-ends with anchor preservation, and atomic completion/undo.
  - **REQ-021 v1 (Early Alerts)**: Configurable offset (minutes, hours, days) from deadline (or 8 a.m. for date-only), early-only / combined / all-off states, PC-only preference on Apple-synced reminders, and selective alert cancellation.
  - **DD-053 (Time Zones & Catch-up)**: Preserves existing 7 p.m. day-before, 8 a.m. due-day, overdue launch alerts, and quiet-creation rules.

### Phase 4C Implementation Baseline
- Workspace: `work/sw4c` (isolated from `sw4b` and production data).
- Planning confirmed and frozen per EV-032, DD-051, DD-052, DD-053.
- Next step: 4C.2 core store schema & scheduler update, followed by 4C.3 frontend editor and IPC bridge.
