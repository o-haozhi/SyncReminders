use super::*;
use crate::{clock, fs, Slot, Status};
use serde_json::json;

fn now() -> NaiveDateTime {
    NaiveDateTime::parse_from_str("2026-11-28 18:00", "%Y-%m-%d %H:%M").unwrap()
}

fn item(title: &str, seconds: i64) -> SyncItem {
    SyncItem {
        external_id: None,
        created_at: DateTime::from_timestamp(1_800_000_000 + seconds, 0),
        title: title.into(), due_date: Some(now().date()), due_time: None,
        completed: false, notes: "test note".into(), flagged: true, priority: "low".into(),
        tags: vec!["class".into()], subtasks: vec!["Scope".into()],
        recurring: false,
    }
}

fn batch(source_id: Uuid, list_name: &str, sequence: u64, items: Vec<SyncItem>) -> SyncBatch {
    SyncBatch {
        action_capable: false, action_versions: Default::default(), action_results: Default::default(),
        field_capable: false, create_capable: false, create_results: Default::default(),
        writeback: false,
        outcomes: None,
        source_id, list_name: list_name.into(),
        calendar_id: None,
        two_way: false,
        delivery_id: format!("delivery-{sequence}"),
        sequence, digest: format!("{sequence:064x}"), items,
    }
}

#[test]
fn commits_edits_and_deletions_with_scoped_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let other = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();
    let entry = item("Read article", 0);
    let local = entry.draft("Local class", ReminderChoice::None);
    store.save(None, local, now()).unwrap();
    let first = batch(source, "Biology", 1, vec![entry.clone(), item("Quiz", 1)]);
    assert_eq!(store.apply_sync(first, now()).unwrap().added, 2);
    assert_eq!(store.apply_sync(batch(other, "Physics", 1, vec![item("Other", 0)]), now()).unwrap().added, 1);
    let synced = store.data.assignments.iter().find(|item| {
        item.apple.as_ref().is_some_and(|apple| apple.source_id == source && apple.created_at == entry.created_at)
    }).unwrap();
    let id = synced.id;
    let mut pc_change = synced.details.clone();
    pc_change.course = "Physiology".into();
    pc_change.reminders = ReminderChoice::DueDay;
    store.save(Some(id), pc_change.clone(), now()).unwrap();
    pc_change.title = "Illegal desktop title edit".into();
    assert!(store.save(Some(id), pc_change, now()).is_err());
    assert!(store.set_submitted(id, true).is_err());

    let revised = SyncItem { title: "Read article revised".into(), completed: true, ..entry };
    let receipt = store.apply_sync(batch(source, "Biology", 2, vec![revised.clone()]), now()).unwrap();
    assert_eq!((receipt.updated, receipt.deleted), (1, 1));
    let mut store = Store::open(path).unwrap();
    let synced = store.data.assignments.iter().find(|item| item.id == id).unwrap();
    assert_eq!(synced.details.title, "Read article revised");
    assert_eq!(synced.details.course, "Physiology");
    assert_eq!(synced.details.reminders, ReminderChoice::DueDay);
    assert!(synced.submitted);
    assert_eq!(store.data.assignments.len(), 3);
    assert!(store.data.assignments.iter().any(|item| item.apple.is_none()));
    store.delete(id).unwrap();
    assert_eq!(store.apply_sync(batch(source, "Biology", 3, vec![revised]), now()).unwrap().added, 1);
    assert_eq!(store.apply_sync(batch(source, "Biology", 4, vec![]), now()).unwrap_err(), "empty_list_unverified");
    assert_eq!(store.data.assignments.len(), 3);
}

#[test]
fn handles_delivery_replay_order_and_validation_before_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let first = batch(source, "Test", 2, vec![item("Old", 0)]);
    let receipt = Store::open(path.clone()).unwrap().apply_sync(first.clone(), now()).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    let original_bytes = fs::read(&path).unwrap();
    assert_eq!(store.apply_sync(first.clone(), now()).unwrap(), receipt);
    let mut conflict = first;
    conflict.digest = "f".repeat(64);
    assert_eq!(store.apply_sync(conflict, now()).unwrap_err(), "delivery_conflict");
    assert_eq!(store.apply_sync(batch(source, "Test", 1, vec![item("Old", 0)]), now()).unwrap_err(), "stale_delivery");
    let duplicate = batch(source, "Test", 3, vec![item("First", 0), item("Second", 0)]);
    assert_eq!(store.apply_sync(duplicate, now()).unwrap_err(), "ambiguous_identity");
    let invalid = SyncItem { due_date: None, due_time: Some(clock(8, 0, 0)), ..item("Invalid", 0) };
    assert_eq!(store.apply_sync(batch(source, "Test", 3, vec![invalid]), now()).unwrap_err(), "invalid_snapshot");
    assert_eq!(fs::read(&path).unwrap(), original_bytes);
    assert_eq!(store.sync_sequence(source), 2);
}

#[test]
fn migrates_copy_and_requires_review_of_legacy_links() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("assignments.json");
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let legacy_id = Uuid::new_v4();
    let old = SyncItem { completed: true, ..item("Apple revision", 0) };
    let legacy = json!({
        "version": 1, "assignments": [{
            "id": legacy_id, "details": { "title": "Old title", "course": "Local course",
                "dueDate": "2026-11-28", "dueTime": null, "reminders": "dayBefore" },
            "submitted": false, "dismissed": ["dayBefore"],
            "reminder_source": {"list": "test", "created_at": old.created_at}
        }]
    });
    let bytes = serde_json::to_vec(&legacy).unwrap();
    fs::write(&original, &bytes).unwrap();
    let mut store = Store::open_or_migrate(path.clone(), Some(&original)).unwrap();
    assert_eq!(fs::read(&original).unwrap(), bytes);
    let delivery = batch(source, "Test", 1, vec![old]);
    assert_eq!(store.apply_sync(delivery.clone(), now()).unwrap_err(), "link_review_required");
    let preview = store.preview_sync_links(&delivery).unwrap();
    assert_eq!(preview.links[0].id, legacy_id);
    let mut edited = store.data.assignments[0].details.clone();
    edited.course = "Edited".into();
    store.save(Some(legacy_id), edited.clone(), now()).unwrap();
    assert_eq!(store.approve_sync_links(&delivery, preview.revision, now()).unwrap_err(), "link_preview_stale");
    edited.course = "Local course".into();
    store.save(Some(legacy_id), edited, now()).unwrap();
    let preview = store.preview_sync_links(&delivery).unwrap();
    assert_eq!(store.approve_sync_links(&delivery, Uuid::new_v4(), now()).unwrap_err(), "link_preview_stale");
    let committed = store.approve_sync_links(&delivery, preview.revision, now()).unwrap();
    assert_eq!(committed.updated, 1);
    let reopened = Store::open(path).unwrap();
    let row = &reopened.data.assignments[0];
    assert_eq!(row.id, legacy_id);
    assert_eq!(row.details.course, "Local course");
    assert!(row.dismissed.contains(&Slot::DayBefore));
    assert!(row.reminder_source.is_none());
    assert!(row.submitted);
    assert_eq!(fs::read(&original).unwrap(), bytes);
}

#[test]
fn syncs_undated_reminders_without_alarms_and_quietly_imports_overdue() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("assignments-v3.json")).unwrap();
    let source = Uuid::new_v4();
    let old = SyncItem { due_date: now().date().pred_opt(), ..item("Late", 0) };
    let undated = SyncItem { due_date: None, ..item("Undated", 1) };
    store.apply_sync(batch(source, "Test", 1, vec![old.clone(), undated]), now()).unwrap();
    let snapshot = store.snapshot(now());
    assert!(snapshot.notices.is_empty());
    assert_eq!(snapshot.assignments[1].status, Status::Undated);
    store.check_on_launch(now());
    assert_eq!(store.snapshot(now()).notices.len(), 1);
    store.apply_sync(batch(source, "Test", 2, vec![SyncItem { completed: true, ..old }]), now()).unwrap();
    assert!(!store.has_due(now()));
}

#[test]
fn evicting_receipts_does_not_allow_an_old_delivery_to_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let old = batch(source, "Test", 1, vec![item("Old value", 0)]);
    store.apply_sync(old.clone(), now()).unwrap();
    for sequence in 2..=RECEIPTS_PER_LIST as u64 + 1 {
        store.apply_sync(batch(source, "Test", sequence, vec![item("New value", 0)]), now()).unwrap();
    }
    let mut store = Store::open(path).unwrap();
    assert_eq!(store.data.sync_sources[0].deliveries.len(), RECEIPTS_PER_LIST);
    assert_eq!(store.apply_sync(old, now()).unwrap_err(), "stale_delivery");
    assert_eq!(store.data.assignments[0].details.title, "New value");
}

#[test]
fn migration_leaves_legacy_bytes_intact_if_a_source_or_destination_is_invalid() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("assignments.json");
    let v3 = dir.path().join("assignments-v3.json");
    let original = br#"{"version":1,"assignments":[]}"#;
    fs::write(&legacy, original).unwrap();
    assert!(Store::open_or_migrate(legacy.clone(), Some(&legacy)).is_err());
    assert_eq!(fs::read(&legacy).unwrap(), original);
    let bad_copy = dir.path().join("corrupt-copy.json");
    fs::write(&bad_copy, br#"{"version":1,"assignments":null}"#).unwrap();
    assert!(Store::open_or_migrate(v3.clone(), Some(&bad_copy)).is_err());
    assert!(!v3.exists());
    assert_eq!(fs::read(&legacy).unwrap(), original);
}

#[test]
fn changed_eventkit_id_with_matching_timestamp_requires_link_review() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();

    let mut first_item = item("Linked task", 0);
    first_item.external_id = Some("ek-id-original".into());
    let first_batch = batch(source, "Biology", 1, vec![first_item.clone()]);
    assert_eq!(store.apply_sync(first_batch, now()).unwrap().added, 1);

    // Verify item has original external_id
    assert_eq!(store.data.assignments[0].apple.as_ref().unwrap().external_id.as_deref(), Some("ek-id-original"));

    // Phone sends new EventKit ID for same timestamp (ID reassignment / replaced reminder)
    let mut replaced_item = first_item.clone();
    replaced_item.external_id = Some("ek-id-replacement".into());
    replaced_item.title = "Replaced task title".into();
    let second_batch = batch(source, "Biology", 2, vec![replaced_item.clone()]);

    // Must NOT silently rebind or overwrite: requires explicit link review
    let err = store.apply_sync(second_batch.clone(), now()).unwrap_err();
    assert_eq!(err, "link_review_required");

    // Preview shows proposed link without deleting or re-binding silently
    let preview = store.preview_sync_links(&second_batch).unwrap();
    assert_eq!(preview.links.len(), 1);
    assert_eq!(preview.links[0].id, store.data.assignments[0].id);

    // Sync All can commit another list (including an unchanged refresh) before approval.
    let other = Uuid::new_v4();
    for sequence in 1..=2 {
        store.apply_sync(batch(other, "Physics", sequence, vec![item("Quiz", 0)]), now()).unwrap();
    }

    // Approving the link review cleanly updates the external_id
    let receipt = store.approve_sync_links(&second_batch, preview.revision, now()).unwrap();
    assert_eq!(receipt.updated, 1);
    assert_eq!(store.data.assignments[0].apple.as_ref().unwrap().external_id.as_deref(), Some("ek-id-replacement"));
    assert_eq!(store.data.assignments[0].details.title, "Replaced task title");
}

#[test]
fn calendar_id_binding_rejects_mismatched_calendar() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();

    let mut first_batch = batch(source, "Biology", 1, vec![item("Task", 0)]);
    first_batch.calendar_id = Some("cal-uuid-1".into());
    assert_eq!(store.apply_sync(first_batch, now()).unwrap().added, 1);

    let mut mismatch_batch = batch(source, "Biology", 2, vec![item("Task", 0)]);
    mismatch_batch.calendar_id = Some("cal-uuid-2".into());
    assert_eq!(store.apply_sync(mismatch_batch, now()).unwrap_err(), "calendar_mismatch");
}

#[test]
fn bound_source_rejects_name_only_snapshot_and_preserves_windows_records() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();

    // 1. Explicitly enroll source with bound calendar ID
    let mut first_batch = batch(source, "Biology", 1, vec![item("Task A", 0), item("Task B", 1)]);
    first_batch.calendar_id = Some("cal-bound".into());
    assert_eq!(store.apply_sync(first_batch, now()).unwrap().added, 2);
    assert_eq!(store.data.assignments.len(), 2);

    // 2. An older client or legacy snapshot arrives without calendar_id (name-only) and missing Task B
    let name_only_batch = batch(source, "Biology", 2, vec![item("Task A", 0)]);
    // Must be rejected with calendar_mismatch
    assert_eq!(store.apply_sync(name_only_batch, now()).unwrap_err(), "calendar_mismatch");

    // 3. Verify Windows records were NOT deleted
    assert_eq!(store.data.assignments.len(), 2);
    assert!(store.data.assignments.iter().any(|item| item.details.title == "Task B"));
}

#[test]
fn one_way_source_without_calendar_id_retains_legacy_behavior() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();

    // One-way source sync without calendar_id
    let first_batch = batch(source, "Biology", 1, vec![item("Task A", 0), item("Task B", 1)]);
    assert_eq!(store.apply_sync(first_batch, now()).unwrap().added, 2);
    assert_eq!(store.data.assignments.len(), 2);

    assert!(!store.sync_status()[0].calendar_bound);
    store.prepare_shortcut_replacement(source).unwrap();

    // One-way source missing Task B: deletes Task B per existing complete-snapshot rules
    let second_batch = batch(source, "Biology", 2, vec![item("Task A", 0)]);
    let receipt = store.apply_sync(second_batch, now()).unwrap();
    assert_eq!(receipt.deleted, 1);
    assert_eq!(store.data.assignments.len(), 1);
    assert_eq!(store.data.assignments[0].details.title, "Task A");
}


#[test]
fn persists_pc_edits_for_eligible_two_way_reminders_and_preserves_agreed_baseline() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();

    let mut first_item = item("Original title", 0);
    first_item.external_id = Some("ek-uuid-1".into());
    let mut batch1 = batch(source, "Biology", 1, vec![first_item.clone()]);
    batch1.calendar_id = Some("cal-uuid-1".into());
    batch1.two_way = true;
    assert_eq!(store.apply_sync(batch1, now()).unwrap().added, 1);

    let id = store.data.assignments[0].id;

    // 1. Title edit on Windows
    let mut draft1 = store.data.assignments[0].details.clone();
    draft1.title = "Pending title on PC".into();
    store.save(Some(id), draft1.clone(), now()).unwrap();

    let snap1 = store.snapshot(now());
    let apple_snap1 = snap1.assignments[0].apple.as_ref().unwrap();
    assert!(apple_snap1.editable);
    assert_eq!(apple_snap1.pending_fields, ["title"]);
    assert_eq!(snap1.assignments[0].details.title, "Pending title on PC");

    // 2. Completion edit on Windows
    store.set_submitted(id, true).unwrap();
    let snap2 = store.snapshot(now());
    let apple_snap2 = snap2.assignments[0].apple.as_ref().unwrap();
    assert_eq!(apple_snap2.pending_fields, ["title", "completed"]);
    assert_eq!(snap2.assignments[0].status, Status::Submitted);

    // 3. Deadline edit on Windows (undated -> timed)
    let mut draft2 = store.data.assignments[0].details.clone();
    draft2.due_date = Some(now().date().succ_opt().unwrap());
    draft2.due_time = Some(clock(14, 30, 0));
    store.save(Some(id), draft2, now()).unwrap();
    let snap3 = store.snapshot(now());
    let apple_snap3 = snap3.assignments[0].apple.as_ref().unwrap();
    assert_eq!(apple_snap3.pending_fields, ["title", "deadline", "completed"]);

    // 4. Persistence through restart
    drop(store);
    let mut store = Store::open(path.clone()).unwrap();
    let snap_reopen = store.snapshot(now());
    let apple_reopen = snap_reopen.assignments[0].apple.as_ref().unwrap();
    assert_eq!(apple_reopen.pending_fields, ["title", "deadline", "completed"]);
    assert_eq!(snap_reopen.assignments[0].details.title, "Pending title on PC");
    assert_eq!(snap_reopen.assignments[0].details.due_time, Some(clock(14, 30, 0)));

    let op_id_before = store.data.assignments[0].apple.as_ref().unwrap().pending.as_ref().unwrap().title.as_ref().unwrap().op_id;
    // 5. Repeat sync with unchanged phone state does NOT clobber pending PC edits and preserves op_id
    let mut batch2 = batch(source, "Biology", 2, vec![first_item.clone()]);
    batch2.calendar_id = Some("cal-uuid-1".into());
    batch2.two_way = true;
    let receipt = store.apply_sync(batch2, now()).unwrap();
    assert_eq!(receipt.unchanged, 1);
    let op_id_after = store.data.assignments[0].apple.as_ref().unwrap().pending.as_ref().unwrap().title.as_ref().unwrap().op_id;
    assert_eq!(op_id_before, op_id_after);
    let snap_after_sync = store.snapshot(now());
    assert_eq!(snap_after_sync.assignments[0].details.title, "Pending title on PC");
    assert_eq!(snap_after_sync.assignments[0].status, Status::Submitted);

    // 6. Editing title back to agreed baseline clears pending.title
    let mut draft_revert = store.data.assignments[0].details.clone();
    draft_revert.title = "Original title".into();
    store.save(Some(id), draft_revert, now()).unwrap();
    let snap_revert = store.snapshot(now());
    let apple_revert = snap_revert.assignments[0].apple.as_ref().unwrap();
    assert_eq!(apple_revert.pending_fields, ["deadline", "completed"]);

    // 7. Recurring Apple reminder is rejected
    let mut rec_item = item("Recurring assignment", 10);
    rec_item.external_id = Some("ek-rec-1".into());
    rec_item.recurring = true;
    let mut batch3 = batch(source, "Biology", 3, vec![first_item.clone(), rec_item]);
    batch3.calendar_id = Some("cal-uuid-1".into());
    batch3.two_way = true;
    assert_eq!(store.apply_sync(batch3, now()).unwrap().added, 1);
    let rec_id = store.data.assignments.iter().find(|a| a.apple.as_ref().unwrap().external_id.as_deref() == Some("ek-rec-1")).unwrap().id;
    let mut rec_draft = store.data.assignments.iter().find(|a| a.id == rec_id).unwrap().details.clone();
    rec_draft.title = "New recurring title".into();
    assert_eq!(store.save(Some(rec_id), rec_draft, now()).unwrap_err(), "Recurring Apple reminders are read-only on Windows.");
    assert_eq!(store.set_submitted(rec_id, true).unwrap_err(), "Recurring Apple reminders are read-only on Windows.");
}

#[test]
fn two_way_opt_in_enables_edits_and_opt_out_disables_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path).unwrap();

    let mut first_item = item("Task A", 0);
    first_item.external_id = Some("ek-uuid-a".into());
    // Start with two_way = false (one-way)
    let mut batch1 = batch(source, "TestList", 1, vec![first_item.clone()]);
    batch1.calendar_id = Some("cal-id".into());
    batch1.two_way = false;
    assert_eq!(store.apply_sync(batch1, now()).unwrap().added, 1);

    let id = store.data.assignments[0].id;
    let mut draft = store.data.assignments[0].details.clone();
    draft.title = "Attempted edit".into();
    // One-way: edits and completion rejected
    assert_eq!(store.save(Some(id), draft.clone(), now()).unwrap_err(), "Change this reminder's title or deadline on your iPhone.");
    assert_eq!(store.set_submitted(id, true).unwrap_err(), "Change this reminder's completion on your iPhone.");

    // Companion opts in to two-way
    let mut batch2 = batch(source, "TestList", 2, vec![first_item.clone()]);
    batch2.calendar_id = Some("cal-id".into());
    batch2.two_way = true;
    assert_eq!(store.apply_sync(batch2, now()).unwrap().unchanged, 1);

    // Two-way: edits and completion allowed
    assert!(store.save(Some(id), draft.clone(), now()).is_ok());
    assert!(store.set_submitted(id, true).is_ok());

    // Companion opts out of two-way
    let mut batch3 = batch(source, "TestList", 3, vec![first_item.clone()]);
    batch3.calendar_id = Some("cal-id".into());
    batch3.two_way = false;
    assert_eq!(store.apply_sync(batch3, now()).unwrap().unchanged, 1);

    // One-way again: further edits and completion rejected
    draft.title = "Another edit attempt".into();
    assert_eq!(store.save(Some(id), draft, now()).unwrap_err(), "Change this reminder's title or deadline on your iPhone.");
    assert_eq!(store.set_submitted(id, false).unwrap_err(), "Change this reminder's completion on your iPhone.");
}

#[test]
fn omitted_reminder_with_pending_edits_is_preserved_on_phone_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path).unwrap();

    let mut item_a = item("Task A", 0);
    item_a.external_id = Some("ek-a".into());
    let mut item_b = item("Task B", 1);
    item_b.external_id = Some("ek-b".into());

    let mut batch1 = batch(source, "TestList", 1, vec![item_a.clone(), item_b.clone()]);
    batch1.calendar_id = Some("cal-id".into());
    batch1.two_way = true;
    assert_eq!(store.apply_sync(batch1, now()).unwrap().added, 2);

    let id_a = store.data.assignments.iter().find(|a| a.details.title == "Task A").unwrap().id;
    let id_b = store.data.assignments.iter().find(|a| a.details.title == "Task B").unwrap().id;

    // Task A has a pending edit on Windows
    let mut draft_a = store.data.assignments.iter().find(|a| a.id == id_a).unwrap().details.clone();
    draft_a.title = "Task A edited on PC".into();
    store.save(Some(id_a), draft_a, now()).unwrap();
    let op_id_a = store.data.assignments.iter().find(|a| a.id == id_a).unwrap().apple.as_ref().unwrap().pending.as_ref().unwrap().title.as_ref().unwrap().op_id;

    // Next snapshot from phone has deleted Task A and Task B, but contains Task C
    let mut item_c = item("Task C", 2);
    item_c.external_id = Some("ek-c".into());
    let mut batch2 = batch(source, "TestList", 2, vec![item_c]);
    batch2.calendar_id = Some("cal-id".into());
    batch2.two_way = true;

    let receipt = store.apply_sync(batch2, now()).unwrap();
    // Task B has no pending edits: ordinary deletion
    assert_eq!(receipt.deleted, 1);
    assert_eq!(receipt.added, 1);

    // Task A had pending edits: must be preserved with its pending edits and operation ID!
    let preserved_a = store.data.assignments.iter().find(|a| a.id == id_a);
    assert!(preserved_a.is_some());
    let a_rec = preserved_a.unwrap();
    assert_eq!(a_rec.details.title, "Task A edited on PC");
    assert_eq!(a_rec.apple.as_ref().unwrap().pending.as_ref().unwrap().title.as_ref().unwrap().op_id, op_id_a);

    // Task B is deleted
    assert!(store.data.assignments.iter().find(|a| a.id == id_b).is_none());
}

#[test]
fn preserves_agreed_baseline_during_field_conflict() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments-v3.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path).unwrap();

    let mut item_a = item("Title A", 0);
    item_a.external_id = Some("ek-a".into());
    let mut batch1 = batch(source, "TestList", 1, vec![item_a.clone()]);
    batch1.calendar_id = Some("cal-id".into());
    batch1.two_way = true;
    assert_eq!(store.apply_sync(batch1, now()).unwrap().added, 1);

    let id_a = store.data.assignments[0].id;

    // Windows changes title A -> B
    let mut draft_b = store.data.assignments[0].details.clone();
    draft_b.title = "Title B".into();
    store.save(Some(id_a), draft_b, now()).unwrap();

    // Phone independently changes title A -> C and deadline to tomorrow
    let mut item_c = item_a.clone();
    item_c.title = "Title C".into();
    item_c.due_date = Some(now().date().succ_opt().unwrap());
    let mut batch2 = batch(source, "TestList", 2, vec![item_c]);
    batch2.calendar_id = Some("cal-id".into());
    batch2.two_way = true;

    store.apply_sync(batch2, now()).unwrap();

    let row = &store.data.assignments[0];
    let apple = row.apple.as_ref().unwrap();
    // Desired PC title B is preserved
    assert_eq!(row.details.title, "Title B");
    assert_eq!(apple.pending.as_ref().unwrap().title.as_ref().unwrap().value, "Title B");
    // The agreed baseline for title MUST still be A (not overwritten by C), so conflict can be recognized
    assert_eq!(apple.agreed.as_ref().unwrap().title, "Title A");
    // Unrelated field (deadline) had no pending edit, so it advances independently
    assert_eq!(row.details.due_date, Some(now().date().succ_opt().unwrap()));
    assert_eq!(apple.agreed.as_ref().unwrap().due_date, Some(now().date().succ_opt().unwrap()));
}

#[test]
fn writeback_confirms_only_current_operations_with_observed_saved_values() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Draft", 0);
    phone.external_id = Some("ek-id".into());
    let snapshot = |seq, entry: &SyncItem| {
        let mut batch = batch(source, "Schoolwork", seq, vec![entry.clone()]);
        batch.writeback = true;
        batch.calendar_id = Some("calendar".into());
        batch.two_way = true;
        batch
    };
    store.apply_sync(snapshot(1, &phone), now()).unwrap();
    let row = &store.data.assignments[0];
    let id = row.id;
    let mut desired = row.details.clone();
    desired.title = "Edited draft".into();
    store.save(Some(id), desired.clone(), now()).unwrap();
    store.set_submitted(id, true).unwrap();
    let delivery = snapshot(2, &phone);
    let first = store.apply_sync(delivery.clone(), now()).unwrap();
    let edit = &first.edits[0];
    assert_eq!(edit.external_id, "ek-id");
    assert_eq!(edit.calendar_id, "calendar");
    assert_eq!(edit.agreed.title, "Draft");
    let title_op = edit.pending.title.as_ref().unwrap().op_id;
    let completion_op = edit.pending.completed.as_ref().unwrap().op_id;
    assert!(store.apply_sync(delivery, now()).unwrap().edits.is_empty());

    phone.title = desired.title.clone();
    let mut partial = snapshot(3, &phone);
    partial.outcomes = Some([(title_op, OperationOutcome::Applied),
        (completion_op, OperationOutcome::AlreadyApplied)].into_iter().collect());
    // Phone completion changed back before the verification read.
    let receipt = store.apply_sync(partial.clone(), now()).unwrap();
    assert_eq!(receipt.confirmed, [title_op]);
    assert!(receipt.edits.is_empty());
    drop(store);
    let mut store = Store::open(path).unwrap();
    assert_eq!(store.apply_sync(partial, now()).unwrap().confirmed, [title_op]);
    let remaining = store.apply_sync(snapshot(4, &phone), now()).unwrap().edits;
    assert_eq!(remaining.len(), 1);
    assert!(remaining[0].pending.title.is_none());
    assert_eq!(remaining[0].pending.completed.as_ref().unwrap().op_id, completion_op);

    store.set_submitted(id, false).unwrap();
    store.set_submitted(id, true).unwrap();
    phone.completed = true;
    let mut stale = snapshot(5, &phone);
    stale.outcomes = Some([(completion_op, OperationOutcome::Applied)].into_iter().collect());
    assert!(store.apply_sync(stale, now()).unwrap().confirmed.is_empty());
    let pending = store.data.assignments[0].apple.as_ref().unwrap().pending.as_ref().unwrap();
    assert_ne!(pending.completed.as_ref().unwrap().op_id, completion_op);

    let mut opted_out = snapshot(6, &phone);
    opted_out.two_way = false;
    assert!(store.apply_sync(opted_out, now()).unwrap().edits.is_empty());
}

fn writeback_snapshot(source: Uuid, seq: u64, items: Vec<SyncItem>) -> SyncBatch {
    let mut delivery = batch(source, "Schoolwork", seq, items);
    delivery.two_way = true;
    delivery.writeback = true;
    delivery.calendar_id = Some("calendar".into());
    delivery
}

// P6-11: a held snapshot is approved in the desktop dialog, after the phone
// request has ended. Undoing an unsent change must leave the phone free to
// adopt that same value independently, even across a Windows restart.
fn check_desktop_approval_undo(change: impl FnOnce(&mut SyncItem)) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut lab = item("Lab", 0);
    lab.external_id = Some("lab".into());
    let mut other = item("Needs review", 1);
    other.external_id = Some("old-id".into());
    let mut control = item("Control", 2);
    control.external_id = Some("control".into());
    let snapshot = |seq, lab: &SyncItem, other: &SyncItem| {
        writeback_snapshot(source, seq, vec![lab.clone(), other.clone(), control.clone()])
    };
    store.apply_sync(snapshot(1, &lab, &other), now()).unwrap();
    let id = store.data.assignments[0].id;
    let original = store.data.assignments[0].details.clone();
    let control_id = store.data.assignments[2].id;
    store.set_submitted(control_id, true).unwrap();

    let mut revised = lab.clone();
    change(&mut revised);
    if revised.completed != lab.completed {
        store.set_submitted(id, revised.completed).unwrap();
    } else {
        let mut draft = original.clone();
        draft.title = revised.title.clone();
        draft.due_date = revised.due_date;
        draft.due_time = revised.due_time;
        store.save(Some(id), draft, now()).unwrap();
    }

    other.external_id = Some("replacement-id".into());
    let held = snapshot(2, &lab, &other);
    assert_eq!(store.apply_sync(held.clone(), now()).unwrap_err(), "link_review_required");
    let review = store.preview_sync_links(&held).unwrap();
    let approved = store.approve_sync_links(&held, review.revision, now()).unwrap();

    // Only the control should still have a pending edit after the undo.
    if revised.completed != lab.completed {
        store.set_submitted(id, lab.completed).unwrap();
    } else {
        store.save(Some(id), original, now()).unwrap();
    }
    drop(store);
    let mut store = Store::open(path).unwrap();
    let live = store.apply_sync(snapshot(3, &revised, &other), now()).unwrap();
    assert_eq!(live.edits.len(), 1, "an undone edit would overwrite the phone");
    assert_eq!(live.edits[0].external_id, "control");
    assert!(live.edits[0].pending.completed.as_ref().unwrap().value);
    assert_eq!(live.conflicts, 0);
    let row = store.data.assignments.iter().find(|row| row.id == id).unwrap();
    assert_eq!(row.details.title, revised.title);
    assert_eq!(row.details.due_date, revised.due_date);
    assert_eq!(row.details.due_time, revised.due_time);
    assert_eq!(row.submitted, revised.completed);
    assert!(row.apple.as_ref().unwrap().pending.is_none());
    assert!(approved.edits.is_empty());
}

#[test]
fn desktop_approval_preserves_phone_title_after_pc_undo() {
    check_desktop_approval_undo(|item| item.title = "Lab revised".into());
}

#[test]
fn desktop_approval_preserves_phone_deadline_after_pc_undo() {
    check_desktop_approval_undo(|item| item.due_time = Some(clock(17, 30, 0)));
}

#[test]
fn desktop_approval_preserves_phone_completion_after_pc_undo() {
    check_desktop_approval_undo(|item| item.completed = true);
}

#[test]
fn missing_review_survives_restart_and_keeps_an_independent_pc_copy() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Outline", 0);
    phone.external_id = Some("outline".into());
    phone.tags.push("x".repeat(512));
    phone.subtasks.push("y".repeat(2048));
    let mut other = item("Deadline", 1);
    other.external_id = Some("deadline".into());
    store.apply_sync(writeback_snapshot(source, 1, vec![phone.clone(), other.clone()]), now()).unwrap();
    let row = &store.data.assignments[0];
    let id = row.id;
    let mut draft = row.details.clone();
    draft.title = "My revised outline".into();
    draft.course = "Art".into();
    draft.reminders = ReminderChoice::DueDay;
    draft.due_time = Some(clock(0, 0, 0));
    store.save(Some(id), draft.clone(), now()).unwrap();
    store.set_submitted(id, true).unwrap();
    let extra = store.snapshot(now()).assignments.into_iter().find(|row| row.id == id).unwrap().extra;
    let early = crate::EarlyAlert { amount: 2, unit: crate::EarlyUnit::Hours };
    store.save_with_extra(Some(id), draft.clone(), crate::AssignmentExtra {
        early_alert: Some(early), ..extra
    }, now()).unwrap();

    let last_good = fs::read(&path).unwrap();
    let mut wrong_calendar = writeback_snapshot(source, 2, vec![other.clone()]);
    wrong_calendar.calendar_id = Some("wrong".into());
    assert!(store.apply_sync(wrong_calendar, now()).is_err());
    assert!(store.apply_sync(writeback_snapshot(source, 2, vec![]), now()).is_err());
    assert_eq!(fs::read(&path).unwrap(), last_good);

    other.title = "Other phone change".into();
    let missing = writeback_snapshot(source, 2, vec![other.clone()]);
    let receipt = store.apply_sync(missing.clone(), now()).unwrap();
    assert!(receipt.edits.is_empty());
    assert_eq!((receipt.updated, receipt.deleted), (2, 0));
    assert_eq!(store.apply_sync(missing, now()).unwrap(), receipt);
    let mut store = Store::open(path.clone()).unwrap();
    let apple = store.snapshot(now()).assignments.into_iter().find(|r| r.id == id).unwrap().apple.unwrap();
    let review = apple.missing_review.unwrap();
    assert!(!apple.editable);
    assert!(store.save(Some(id), draft.clone(), now()).is_err());
    assert!(store.set_submitted(id, false).is_err());
    assert!(store.delete(id).is_err());
    store.apply_sync(writeback_snapshot(source, 3, vec![other.clone()]), now()).unwrap();
    store.resolve_missing_reminder(id, review, MissingChoice::KeepCopy).unwrap();

    let mut store = Store::open(path).unwrap();
    let copy = store.data.assignments.iter().find(|r| r.id == id).unwrap();
    assert!(copy.apple.is_none() && copy.submitted);
    assert_eq!(copy.details, draft);
    assert_eq!(copy.extra.early_alert, Some(early));
    assert_eq!(copy.extra.list_id, None);
    assert_eq!(copy.extra.notes, phone.notes);
    assert_eq!(copy.extra.tags, phone.tags);
    assert!(copy.extra.flagged);
    assert_eq!(copy.extra.priority, crate::Priority::Low);
    assert_eq!(copy.extra.subtasks.iter().map(|s| &s.title).collect::<Vec<_>>(),
        phone.subtasks.iter().collect::<Vec<_>>());
    let mut edited = copy.extra.clone();
    edited.notes = "Now local".into();
    store.save_with_extra(Some(id), draft, edited, now()).unwrap();
    assert!(store.resolve_missing_reminder(id, review, MissingChoice::Discard).is_err());
    let back = store.apply_sync(writeback_snapshot(source, 4, vec![phone.clone(), other]), now()).unwrap();
    assert_eq!(back.added, 1);
    assert!(back.edits.is_empty());
    assert_eq!(store.data.assignments.len(), 3);
    assert!(store.data.assignments.iter().any(|r| r.id != id && r.details.title == phone.title));
}

#[test]
fn moving_between_paired_lists_cannot_apply_the_old_lists_pending_changes() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(folder.path().join("store.json")).unwrap();
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let mut phone = item("Book", 0);
    phone.external_id = Some("same-phone-id".into());
    let mut control = item("Control", 1);
    control.external_id = Some("control".into());
    store.apply_sync(writeback_snapshot(first, 1, vec![phone.clone(), control.clone()]), now()).unwrap();
    let id = store.data.assignments[0].id;
    store.set_submitted(id, true).unwrap();
    let other_list = |seq| {
        let mut delivery = writeback_snapshot(second, seq, vec![phone.clone()]);
        delivery.list_name = "Personal".into();
        delivery.calendar_id = Some("personal-calendar".into());
        delivery
    };
    let arrived = store.apply_sync(other_list(1), now()).unwrap();
    assert_eq!(arrived.added, 1);
    assert!(arrived.edits.is_empty());
    let departed = store.apply_sync(writeback_snapshot(first, 2, vec![control]), now()).unwrap();
    assert!(departed.edits.is_empty());
    let missing = store.data.assignments.iter().find(|r| r.id == id).unwrap();
    let review = missing.apple.as_ref().unwrap().details.missing_review.unwrap();
    store.resolve_missing_reminder(id, review, MissingChoice::Discard).unwrap();
    let repeat = store.apply_sync(other_list(2), now()).unwrap();
    assert_eq!(repeat.unchanged, 1);
    assert!(repeat.edits.is_empty());
    assert!(store.data.assignments.iter().any(|r| !r.submitted && r.details.title == "Book"
        && r.apple.as_ref().is_some_and(|a| a.source_id == second)));
}

#[test]
fn missing_identifier_cannot_match_by_time_or_create_a_duplicate_of_a_pending_reminder() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(folder.path().join("store.json")).unwrap();
    let source = Uuid::new_v4();
    let mut reminder = item("Quiz", 0);
    reminder.external_id = Some("quiz".into());
    store.apply_sync(writeback_snapshot(source, 1, vec![reminder.clone()]), now()).unwrap();
    let id = store.data.assignments[0].id;
    store.set_submitted(id, true).unwrap();
    let anonymous = SyncItem { external_id: None, ..reminder.clone() };
    let delivery = store.apply_sync(writeback_snapshot(source, 2, vec![anonymous]), now()).unwrap();
    assert_eq!(delivery.added, 0);
    assert!(delivery.edits.is_empty());
    let review = store.data.assignments[0].apple.as_ref().unwrap().details.missing_review.unwrap();
    let returned = store.apply_sync(writeback_snapshot(source, 3, vec![reminder]), now()).unwrap();
    assert_eq!(returned.edits.len(), 1);
    assert_eq!(returned.edits[0].external_id, "quiz");
    assert!(store.resolve_missing_reminder(id, review, MissingChoice::KeepCopy).is_err());
    assert_eq!(store.data.assignments.len(), 1);
}

#[test]
fn changed_identity_never_inherits_edits_and_returning_original_invalidates_the_old_choice() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut original = item("Outline", 0);
    original.external_id = Some("original".into());
    let mut other = item("Other", 1);
    other.external_id = Some("other".into());
    let snap = |seq, current: &SyncItem, other: &SyncItem| {
        writeback_snapshot(source, seq, vec![current.clone(), other.clone()])
    };
    store.apply_sync(snap(1, &original, &other), now()).unwrap();
    let id = store.data.assignments[0].id;
    let other_id = store.data.assignments[1].id;
    store.set_submitted(id, true).unwrap();
    store.set_submitted(other_id, true).unwrap();
    let replacement = SyncItem { external_id: Some("replacement".into()), title: "New phone reminder".into(), ..original.clone() };
    let receipt = store.apply_sync(snap(2, &replacement, &other), now()).unwrap();
    assert_eq!((receipt.added, receipt.deleted), (1, 0));
    assert_eq!(receipt.edits.len(), 1);
    assert_eq!(receipt.edits[0].external_id, "other");
    let review_for = |s: &Store| s.data.assignments.iter().find(|r| r.id == id).unwrap()
        .apple.as_ref().unwrap().details.missing_review;
    let review = review_for(&store).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    let repeated = store.apply_sync(snap(3, &replacement, &other), now()).unwrap();
    assert_eq!((repeated.added, repeated.updated, repeated.deleted), (0, 0, 0));
    assert_eq!(review_for(&store), Some(review));

    // The original stable ID returns. The replacement disappears under normal ownership.
    original.completed = true;
    other.completed = true;
    let restored = store.apply_sync(snap(4, &original, &other), now()).unwrap();
    assert_eq!(restored.deleted, 1);
    assert!(restored.edits.is_empty());
    assert_eq!(review_for(&store), None);
    assert!(store.resolve_missing_reminder(id, review, MissingChoice::Discard).is_err());
    store.set_submitted(id, false).unwrap();
    store.apply_sync(snap(5, &replacement, &other), now()).unwrap();
    let new_review = review_for(&store).unwrap();
    assert_ne!(new_review, review);
    store.resolve_missing_reminder(id, new_review, MissingChoice::Discard).unwrap();
    let mut store = Store::open(path).unwrap();
    let repeated = store.apply_sync(snap(6, &replacement, &other), now()).unwrap();
    assert_eq!((repeated.added, repeated.deleted, repeated.unchanged), (0, 0, 2));
    assert!(repeated.edits.is_empty());
    assert!(store.data.assignments.iter().all(|r| r.id != id));
}

#[test]
fn field_choices_survive_restart_and_send_only_reviewed_or_independent_changes() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Outline", 0);
    phone.external_id = Some("outline".into());
    let mut other = item("Other", 1);
    other.external_id = Some("other".into());
    let snap = |seq, current: &SyncItem, other: &SyncItem| {
        writeback_snapshot(source, seq, vec![current.clone(), other.clone()])
    };
    store.apply_sync(snap(1, &phone, &other), now()).unwrap();
    let row = &store.data.assignments[0];
    let id = row.id;
    let mut edit = row.details.clone();
    edit.title = "PC title".into();
    edit.course = "Physics".into();
    edit.due_date = None;
    store.save(Some(id), edit, now()).unwrap();
    store.set_submitted(id, true).unwrap();
    let issued = store.apply_sync(snap(2, &phone, &other), now()).unwrap().edits;
    let old_op = issued[0].pending.title.as_ref().unwrap().op_id;
    phone.title = "Phone title".into();
    phone.due_time = Some(clock(0, 0, 0));
    other.title = "Other updated".into();
    let partial = store.apply_sync(snap(3, &phone, &other), now()).unwrap();
    assert_eq!(partial.updated, 2);
    assert_eq!(partial.conflicts, 1);
    let status = &store.sync_status()[0];
    assert_eq!((status.pending_count, status.conflict_count, status.missing_count), (1, 1, 0));
    assert_eq!(partial.edits.len(), 1);
    assert_eq!(partial.edits[0].pending.title, None);
    assert_eq!(partial.edits[0].pending.deadline, None);
    assert!(partial.edits[0].pending.completed.is_some());
    let get_conflicts = |s: &Store| s.snapshot(now()).assignments.into_iter()
        .find(|a| a.id == id).unwrap().apple.unwrap().conflicts;
    let visible = get_conflicts(&store);
    let old_choice = visible.title.unwrap().id;
    let mut suspended = Store::open(path.clone()).unwrap();
    suspended.initialize_pairings(Err("Unreadable registry".into())).unwrap();
    assert!(suspended.resolve_sync_conflict(id, old_choice, ConflictChoice::UsePhone, now()).is_err());
    let deadline = visible.deadline.unwrap();
    assert_eq!(deadline.phone, (phone.due_date, phone.due_time));
    drop(store);
    let mut store = Store::open(path).unwrap();
    assert_eq!(get_conflicts(&store).title.unwrap().id, old_choice);
    phone.completed = true;
    phone.title = "Later phone title".into();
    assert!(store.apply_sync(snap(4, &phone, &other), now()).unwrap().edits.is_empty());
    assert!(store.resolve_sync_conflict(id, old_choice, ConflictChoice::UsePhone, now()).is_err());
    let new_choice = get_conflicts(&store).title.unwrap().id;
    store.resolve_sync_conflict(id, new_choice, ConflictChoice::KeepPc, now()).unwrap();
    store.resolve_sync_conflict(id, deadline.id, ConflictChoice::UsePhone, now()).unwrap();
    assert!(get_conflicts(&store).is_empty());
    let row = &store.data.assignments[0];
    assert_eq!(row.details.title, "PC title");
    assert_eq!(row.details.course, "Physics");
    assert_eq!((row.details.due_date, row.details.due_time), (phone.due_date, phone.due_time));
    let edits = store.apply_sync(snap(5, &phone, &other), now()).unwrap().edits;
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0].agreed.title, "Later phone title");
    assert_ne!(edits[0].pending.title.as_ref().unwrap().op_id, old_op);
    assert_eq!(edits[0].pending.deadline, None);
    assert_eq!(edits[0].pending.completed, None);
    phone.title = "PC title".into();
    assert!(store.apply_sync(snap(6, &phone, &other), now()).unwrap().edits.is_empty());
    assert!(store.data.assignments[0].apple.as_ref().unwrap().pending.is_none());
}

#[test]
fn explicit_completion_conflict_at_baseline_requires_a_choice_across_syncs() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(folder.path().join("store.json")).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Outline", 0);
    phone.external_id = Some("outline".into());
    let snap = |seq| writeback_snapshot(source, seq, vec![phone.clone()]);
    store.apply_sync(snap(1), now()).unwrap();
    let id = store.data.assignments[0].id;
    store.set_submitted(id, true).unwrap();
    let offer = store.apply_sync(snap(2), now()).unwrap().edits;
    let op_id = offer[0].pending.completed.as_ref().unwrap().op_id;
    let mut response = snap(3);
    response.outcomes = Some([(op_id, OperationOutcome::Conflict)].into_iter().collect());
    store.apply_sync(response, now()).unwrap();
    let review = store.snapshot(now()).assignments[0].apple.as_ref().unwrap()
        .conflicts.completed.clone().unwrap();
    assert!(!review.phone);
    assert!(store.set_submitted(id, false).is_err());
    assert!(store.apply_sync(snap(4), now()).unwrap().edits.is_empty());
    store.resolve_sync_conflict(id, review.id, ConflictChoice::UsePhone, now()).unwrap();
    assert!(!store.data.assignments[0].submitted);
    assert!(store.apply_sync(snap(5), now()).unwrap().edits.is_empty());
}

#[test]
fn undo_while_phone_is_saving_survives_the_old_acknowledgment() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();
    let sync = |seq, title| {
        let mut phone = item(title, 0);
        phone.external_id = Some("ek-draft".into());
        let mut batch = batch(source, "Test", seq, vec![phone]);
        batch.two_way = true;
        batch.writeback = true;
        batch.calendar_id = Some("cal".into());
        batch
    };
    store.apply_sync(sync(1, "Original"), now()).unwrap();
    let id = store.data.assignments[0].id;
    let original = store.data.assignments[0].details.clone();
    let mut draft = original.clone();
    draft.title = "Changed".into();
    store.save(Some(id), draft, now()).unwrap();
    let offered = store.apply_sync(sync(2, "Original"), now()).unwrap().edits;
    let old_op = offered[0].pending.title.as_ref().unwrap().op_id;

    drop(store);
    let mut store = Store::open(path).unwrap();
    store.save(Some(id), original, now()).unwrap();
    let mut ack = sync(3, "Changed");
    ack.outcomes = Some([(old_op, OperationOutcome::Applied)].into_iter().collect());
    store.apply_sync(ack, now()).unwrap();
    let next = store.apply_sync(sync(4, "Changed"), now()).unwrap().edits;
    let undo = next[0].pending.title.as_ref().unwrap();
    assert_eq!(next[0].agreed.title, "Changed");
    assert_eq!(undo.value, "Original");
    assert_ne!(undo.op_id, old_op);
}

#[test]
fn stale_editor_merges_untouched_fields_and_rejects_competing_writes() {
    use crate::{EditContext, EditScope};
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("store.json")).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Before", 0);
    phone.external_id = Some("id".into());
    store.apply_sync(writeback_snapshot(source, 1, vec![phone.clone()]), now()).unwrap();
    let row = &store.data.assignments[0];
    let original = row.details.clone();
    let id = row.id;
    let extra = row.visible_extra();
    let context = || Some(EditContext { field_edits: None, original: original.clone(), original_early_alert: None, scope: EditScope::ThisAndFuture });
    phone.title = "From phone".into();
    phone.due_time = Some(clock(0, 0, 0));
    store.apply_sync(writeback_snapshot(source, 2, vec![phone.clone()]), now()).unwrap();
    let mut local = original.clone();
    local.course = "Biology".into();
    store.save_edit(Some(id), local.clone(), Some(extra.clone()), context(), now()).unwrap();
    assert_eq!(store.data.assignments[0].details.title, phone.title);
    assert_eq!(store.data.assignments[0].details.due_time, phone.due_time);
    assert_eq!(store.data.assignments[0].details.course, "Biology");
    let mut clash = local.clone();
    clash.title = "From PC".into();
    assert!(store.save_edit(Some(id), clash, Some(extra.clone()), context(), now()).is_err());
    // Changing just the date still conflicts with a simultaneous change to the time.
    local.due_date = now().date().succ_opt();
    assert!(store.save_edit(Some(id), local, Some(extra), context(), now()).is_err());
    assert!(store.apply_sync(writeback_snapshot(source, 3, vec![phone]), now()).unwrap().edits.is_empty());
}

#[test]
fn same_second_ids_survive_reorder_restart_updates_and_scoped_deletion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let source = Uuid::new_v4();
    let mut store = Store::open(path.clone()).unwrap();
    let mut a = item("A", 1);
    let mut b = item("B", 1);
    a.external_id = Some("a".into());
    b.external_id = Some("b".into());
    let snapshot = |seq, rows| writeback_snapshot(source, seq, rows);
    assert_eq!(store.apply_sync(snapshot(1, vec![a.clone(), b.clone()]), now()).unwrap().added, 2);
    let id = store.data.assignments[0].id;
    store.set_submitted(id, true).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    b.title = "Updated B".into();
    let changes = store.apply_sync(snapshot(2, vec![b.clone(), a.clone()]), now()).unwrap();
    assert_eq!(changes.edits.len(), 1);
    assert_eq!(changes.edits[0].external_id, "a");
    assert_eq!(changes.updated, 1);
    let duplicate = snapshot(3, vec![a.clone(), a.clone()]);
    assert_eq!(store.apply_sync(duplicate, now()).unwrap_err(), "ambiguous_identity");
    let mixed = snapshot(3, vec![item("Anonymous", 1), b]);
    assert_eq!(store.apply_sync(mixed, now()).unwrap_err(), "ambiguous_identity");
    a.completed = true;
    let removed = store.apply_sync(snapshot(4, vec![a]), now()).unwrap();
    assert_eq!(removed.deleted, 1);
    let reopened = Store::open(path).unwrap();
    assert_eq!(reopened.data.assignments.len(), 1);
    assert_eq!(reopened.data.assignments[0].id, id);
    assert!(reopened.data.assignments[0].apple.as_ref().unwrap().pending.is_none());
}

#[test]
fn ambiguous_enrollment_cannot_claim_legacy_identity() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("store.json")).unwrap();
    let source = Uuid::new_v4();
    store.apply_sync(batch(source, "Schoolwork", 1, vec![item("Legacy", 0)]), now()).unwrap();
    let a = SyncItem { external_id: Some("a".into()), ..item("A", 0) };
    let b = SyncItem { external_id: Some("b".into()), ..item("B", 0) };
    let incoming = writeback_snapshot(source, 2, vec![a, b]);
    let preview = store.preview_sync_links(&incoming).unwrap();
    assert_eq!(preview.ambiguous.len(), 1);
    assert!(store.approve_sync_links(&incoming, preview.revision, now()).is_err());
    assert_eq!(store.data.assignments[0].details.title, "Legacy");
}

#[test]
fn revoking_one_source_locks_edits_and_preserves_pending_work_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let other = Uuid::new_v4();
    let phone = SyncItem { external_id: Some("a".into()), ..item("A", 0) };
    let original = writeback_snapshot(source, 1, vec![phone.clone()]);
    store.apply_sync(original.clone(), now()).unwrap();
    let mut second = writeback_snapshot(other, 1, vec![phone.clone()]);
    second.list_name = "Other".into();
    store.apply_sync(second, now()).unwrap();
    let id = store.data.assignments[0].id;
    store.set_submitted(id, true).unwrap();
    store.revoke_pairing(source).unwrap();
    let mut store = Store::open(path).unwrap();
    store.apply_sync(original, now()).unwrap();
    let snapshot = store.snapshot(now());
    for row in &snapshot.assignments {
        assert_eq!(row.apple.as_ref().unwrap().editable, row.id != id);
    }
    assert!(store.set_submitted(id, false).is_err());
    let mut draft = store.data.assignments[0].details.clone();
    draft.title = "Stale edit".into();
    assert!(store.save(Some(id), draft, now()).is_err());
    let mut enrolled = writeback_snapshot(source, 2, vec![phone.clone()]);
    enrolled.two_way = false;
    assert!(store.apply_sync(enrolled, now()).unwrap().edits.is_empty());
    let fresh = store.apply_sync(writeback_snapshot(source, 3, vec![phone]), now()).unwrap();
    assert_eq!(fresh.edits.len(), 1);
    assert!(fresh.edits[0].pending.completed.as_ref().unwrap().value);
    // Startup repairs a registry revocation that preceded a crash.
    store.restrict_pairings(&HashSet::from([other])).unwrap();
    for row in &store.snapshot(now()).assignments {
        assert_eq!(row.apple.as_ref().unwrap().editable, row.id != id);
    }
}

mod move_tests {
    use super::*;
    use crate::{EarlyAlert, EarlyUnit};

    const EARLY: EarlyAlert = EarlyAlert { amount: 2, unit: EarlyUnit::Hours };

    fn reminder() -> SyncItem {
        SyncItem { external_id: Some("event".into()), ..item("Private title", 0) }
    }

    #[test]
    fn link_review_rechecks_delivery_rows_and_pairing() {
        for case in ["pc", "same source", "replacement", "rejected", "revoke", "reset", "batch", "deleted", "move", "revoked move"] {
            let folder = tempfile::tempdir().unwrap();
            let mut store = Store::open(folder.path().join("store.json")).unwrap();
            let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
            if matches!(case, "move" | "revoked move") {
                store.apply_sync(delivery(b, 1, Some(reminder())), now()).unwrap();
                customize(&mut store, b, "Moved", ReminderChoice::None, None);
            }
            store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
            let replacement = SyncItem { external_id: Some("replacement".into()), ..reminder() };
            let mut packet = delivery(a, 3, Some(replacement));
            let preview = store.preview_sync_links(&packet).unwrap();
            assert_eq!(preview.links.len(), 1);
            match case {
                "pc" => customize(&mut store, a, "Edited", ReminderChoice::None, None),
                "same source" => { store.apply_sync(delivery(a, 2, Some(reminder())), now()).unwrap(); }
                "replacement" => { store.preview_sync_links(&packet).unwrap(); }
                "rejected" => assert_eq!(store.apply_sync(packet.clone(), now()).unwrap_err(), "link_review_required"),
                "revoked move" => store.revoke_pairing(b).unwrap(),
                "revoke" => store.revoke_pairing(a).unwrap(),
                "reset" => store.reset_pairing_consent(a).unwrap(),
                "batch" => packet.items[0].external_id = Some("different".into()),
                "deleted" => store.delete(preview.links[0].id).unwrap(),
                "move" => {
                    store.apply_sync(delivery(b, 2, None), now()).unwrap();
                    assert_eq!(event_row(&store, a).details.course, "Moved");
                }
                _ => unreachable!(),
            }
            let revision = store.revision;
            assert_eq!(store.approve_sync_links(&packet, preview.revision, now()).unwrap_err(),
                "link_preview_stale", "{case}");
            assert_eq!(store.revision, revision);
        }
    }

    fn delivery(source: Uuid, sequence: u64, event: Option<SyncItem>) -> SyncBatch {
        let mut items: Vec<_> = event.into_iter().collect();
        items.push(SyncItem { external_id: Some(format!("keep-{source}")), due_date: None, ..item("Keep", 1) });
        let mut packet = batch(source, &source.to_string(), sequence, items);
        packet.calendar_id = Some(format!("calendar-{source}"));
        packet.two_way = true;
        packet.writeback = true;
        packet
    }

    fn event_row(store: &Store, id: Uuid) -> &Assignment {
        store.data.assignments.iter().find(|row| row.apple.as_ref().is_some_and(|a|
            a.source_id == id && a.external_id.as_deref() == Some("event"))).unwrap()
    }

    fn customize(store: &mut Store, source: Uuid, class: &str, choice: ReminderChoice, early: Option<EarlyAlert>) {
        let row = event_row(store, source);
        let mut details = row.details.clone();
        details.course = class.into();
        details.reminders = choice;
        let mut extra = row.visible_extra();
        extra.early_alert = early;
        store.save_with_extra(Some(row.id), details, extra, now()).unwrap();
    }

    #[test]
    fn unknown_creation_never_transfers_or_pauses_in_either_order() {
        for (unknown_a, unknown_b) in [(true, false), (false, true), (true, true)] {
            for destination_first in [false, true] {
                let folder = tempfile::tempdir().unwrap();
                let mut store = Store::open(folder.path().join("store.json")).unwrap();
                let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
                let mut origin = reminder();
                let mut destination = reminder();
                if unknown_a { origin.created_at = None; }
                if unknown_b { destination.created_at = None; }
                store.apply_sync(delivery(a, 1, Some(origin)), now()).unwrap();
                store.apply_sync(delivery(b, 1, None), now()).unwrap();
                customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
                if !destination_first {
                    store.apply_sync(delivery(a, 2, None), now()).unwrap();
                    if unknown_a { assert!(store.data.sync_sources.iter().all(|s| s.departures.is_empty())); }
                }
                store.apply_sync(delivery(b, 2, Some(destination)), now()).unwrap();
                assert!(!event_row(&store, b).alerts_paused());
                if destination_first { store.apply_sync(delivery(a, 2, None), now()).unwrap(); }
                let row = event_row(&store, b);
                assert!(!row.alerts_paused());
                assert_eq!((row.details.course.as_str(), row.details.reminders, row.extra.early_alert),
                    ("", ReminderChoice::Both, None));
            }
        }
    }

    #[test]
    fn unknown_creation_resyncs_by_exact_id_only_across_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let mut store = Store::open(path.clone()).unwrap();
        let source = Uuid::new_v4();
        let mut event = reminder();
        event.created_at = None;
        store.apply_sync(delivery(source, 1, Some(event.clone())), now()).unwrap();
        let id = event_row(&store, source).id;
        let mut store = Store::open(path).unwrap();
        event.title = "Edited".into();
        store.apply_sync(delivery(source, 2, Some(event.clone())), now()).unwrap();
        assert_eq!(event_row(&store, source).id, id);
        assert_eq!(event_row(&store, source).details.title, "Edited");
        event.external_id = None;
        assert!(delivery(source, 3, Some(event.clone())).validate().is_err());
        event.external_id = Some("different".into());
        let changed = delivery(source, 3, Some(event));
        let preview = store.preview_sync_links(&changed).unwrap();
        assert!(preview.links.is_empty() && preview.ambiguous.is_empty());
        assert_eq!(store.apply_sync(changed, now()).unwrap().added, 1);
    }

    #[test]
    fn losing_creation_on_resync_cancels_provisional_arrival() {
        for loses_origin in [true, false] {
            let folder = tempfile::tempdir().unwrap();
            let mut store = Store::open(folder.path().join("store.json")).unwrap();
            let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
            store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
            store.apply_sync(delivery(b, 1, Some(reminder())), now()).unwrap();
            assert!(event_row(&store, b).alerts_paused());
            let event = SyncItem { created_at: None, ..reminder() };
            store.apply_sync(delivery(if loses_origin { a } else { b }, 2, Some(event)), now()).unwrap();
            assert!(!event_row(&store, b).alerts_paused());
        }
    }

    #[test]
    fn legacy_destination_must_bind_on_its_next_accepted_snapshot_to_receive_settings() {
        for case in ["re-paired", "upgrade", "same calendar", "revoked", "unbound", "changed creation"] {
            let folder = tempfile::tempdir().unwrap();
            let mut store = Store::open(folder.path().join("store.json")).unwrap();
            let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
            let active = HashSet::from([a, b]);
            store.restrict_pairings(&active).unwrap();
            store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
            let mut legacy = delivery(b, 1, None);
            legacy.calendar_id = None;
            legacy.two_way = false;
            legacy.writeback = false;
            store.apply_sync(legacy.clone(), now()).unwrap();
            if case != "upgrade" {
                store.revoke_pairing(b).unwrap();
                store.reset_pairing_consent(b).unwrap();
                store.restrict_pairings(&active).unwrap();
            }
            customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
            store.apply_sync(delivery(a, 2, None), now()).unwrap();
            if case == "revoked" { store.revoke_pairing(b).unwrap(); }
            if case == "unbound" {
                let packet = batch(b, &b.to_string(), 2, legacy.items);
                store.apply_sync(packet, now()).unwrap();
                assert!(store.data.sync_sources.iter().all(|s| s.departures.is_empty()));
            }
            let mut target = delivery(b, 3, Some(reminder()));
            target.two_way = false;
            if case == "same calendar" { target.calendar_id = delivery(a, 1, None).calendar_id; }
            if case == "changed creation" { target.items[0].created_at = item("different", 10).created_at; }
            assert!(store.apply_sync(target, now()).unwrap().edits.is_empty());
            let row = event_row(&store, b);
            let expected = if matches!(case, "re-paired" | "upgrade") {
                ("Math", ReminderChoice::None, Some(EARLY))
            } else {
                ("", ReminderChoice::Both, None)
            };
            assert_eq!((row.details.course.as_str(), row.details.reminders, row.extra.early_alert), expected, "{case}");
            assert!(store.set_submitted(row.id, true).is_err());
        }
    }

    #[test]
    fn repaired_destination_waits_for_its_first_valid_snapshot() {
        for case in ["match", "changed creation", "revoked again", "same calendar"] {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("store.json");
            let mut store = Store::open(path.clone()).unwrap();
            let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
            let active = HashSet::from([a, b]);
            store.restrict_pairings(&active).unwrap();
            store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
            let mut initial = delivery(b, 1, None);
            if case == "same calendar" { initial.calendar_id = delivery(a, 1, None).calendar_id; }
            store.apply_sync(initial.clone(), now()).unwrap();
            store.revoke_pairing(b).unwrap();
            store.reset_pairing_consent(b).unwrap();
            store.restrict_pairings(&active).unwrap();
            customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
            store.set_submitted(event_row(&store, a).id, true).unwrap();
            store.apply_sync(delivery(a, 2, None), now()).unwrap();
            if case == "revoked again" { store.restrict_pairings(&HashSet::from([a])).unwrap(); }

            let mut store = Store::open(path).unwrap();
            store.restrict_pairings(&active).unwrap();
            let mut target = delivery(b, 2, Some(reminder()));
            target.calendar_id = Some("wrong calendar".into());
            assert!(store.apply_sync(target.clone(), now()).is_err());
            let source = store.data.sync_sources.iter().find(|s| s.status.source_id == b).unwrap();
            assert!(source.revoked && !source.two_way);
            target.calendar_id = initial.calendar_id;
            if case == "changed creation" { target.items[0].created_at = item("different", 10).created_at; }
            assert!(store.apply_sync(target, now()).unwrap().edits.is_empty());
            let row = event_row(&store, b);
            assert!(row.apple.as_ref().unwrap().pending.is_none());
            let expected = if case == "match" {
                ("Math", ReminderChoice::None, Some(EARLY))
            } else {
                ("", ReminderChoice::Both, None)
            };
            assert_eq!((row.details.course.as_str(), row.details.reminders, row.extra.early_alert), expected, "{case}");
        }
    }

    #[test]
    fn failed_registry_read_preserves_move_and_consent_through_pc_save() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut store = Store::open(path.clone()).unwrap();
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        store.apply_sync(delivery(b, 1, None), now()).unwrap();
        customize(&mut store, a, "Math", ReminderChoice::DueDay, Some(EARLY));
        let id = event_row(&store, a).id;
        store.set_submitted(id, true).unwrap();
        store.apply_sync(delivery(a, 2, None), now()).unwrap();
        let review = event_row(&store, a).apple.as_ref().unwrap().details.missing_review.unwrap();
        let before = std::fs::read(&path).unwrap();

        let mut store = Store::open(path.clone()).unwrap();
        store.initialize_pairings(Err("Unreadable registry".into())).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        assert!(store.resolve_missing_reminder(id, review, MissingChoice::Discard).is_err());
        let target = delivery(b, 2, Some(reminder()));
        assert!(store.apply_sync(target.clone(), now()).is_err());
        let row = store.data.assignments.iter().find(|r| r.id != id).unwrap().clone();
        let mut draft = row.details.clone();
        draft.title = "Edited".into();
        assert!(store.set_submitted(row.id, true).is_err());
        assert!(store.save(Some(row.id), draft.clone(), now()).is_err());
        assert!(store.delete(row.id).is_err());
        assert!(store.snapshot(now()).assignments.iter().all(|r| {
            let apple = r.apple.as_ref().unwrap();
            apple.suspended && !apple.revoked && !apple.editable
        }));
        store.save(None, draft, now()).unwrap();

        let mut store = Store::open(path).unwrap();
        store.initialize_pairings(Ok(HashSet::from([a, b]))).unwrap();
        assert!(store.sync_status().iter().all(|s| s.two_way));
        assert!(store.data.assignments.iter().any(|r| r.apple.is_none() && r.details.title == "Edited"));
        store.apply_sync(target, now()).unwrap();
        let row = event_row(&store, b);
        assert_eq!((row.details.course.as_str(), row.details.reminders, row.extra.early_alert),
            ("Math", ReminderChoice::DueDay, Some(EARLY)));
    }

    #[test]
    fn successful_empty_registry_revokes_on_disk() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let a = Uuid::new_v4();
        let mut store = Store::open(path.clone()).unwrap();
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        store.initialize_pairings(Ok(HashSet::new())).unwrap();
        let store = Store::open(path).unwrap();
        assert!(store.data.sync_sources[0].revoked);
        assert!(!store.sync_status()[0].two_way);
    }

    #[test]
    fn replacement_resets_only_that_lists_consent_before_first_upload() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let mut store = Store::open(path.clone()).unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        store.apply_sync(delivery(b, 1, None), now()).unwrap();
        customize(&mut store, a, "Math", ReminderChoice::DueDay, Some(EARLY));
        let id = event_row(&store, a).id;
        store.set_submitted(id, true).unwrap();
        let before = store.sync_status().into_iter().find(|s| s.source_id == a).unwrap();
        store.reset_pairing_consent(a).unwrap();
        let mut store = Store::open(path).unwrap();
        let statuses = store.sync_status();
        let replaced = statuses.iter().find(|s| s.source_id == a).unwrap();
        assert!(!replaced.two_way);
        assert!(statuses.iter().find(|s| s.source_id == b).unwrap().two_way);
        assert_eq!(replaced.pending_count, 1);
        assert_eq!(replaced.receipt.delivery_id, before.receipt.delivery_id);
        assert!(store.set_submitted(id, false).is_err());
        assert_eq!(event_row(&store, a).details.course, "Math");
        assert_eq!(store.apply_sync(delivery(a, 2, Some(reminder())), now()).unwrap().edits.len(), 1);
    }

    #[test]
    fn both_orders_preserve_settings_and_clear_them_on_return_even_with_missing_review() {
        for destination_first in [false, true] {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("store.json");
            let mut store = Store::open(path.clone()).unwrap();
            let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
            store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
            store.apply_sync(delivery(b, 1, None), now()).unwrap();
            customize(&mut store, a, "Math", ReminderChoice::DueDay, Some(EARLY));
            let original = event_row(&store, a);
            let original_id = original.id;
            let mut details = original.details.clone();
            details.title = "PC edit".into();
            store.save(Some(original_id), details, now()).unwrap();
            let status = serde_json::to_value(&store.sync_status()[0]).unwrap();
            assert_eq!(status["twoWay"], true);
            assert_eq!(status["pendingCount"], 1);
            let mut pair = [delivery(a, 2, None), delivery(b, 2, Some(reminder()))];
            if destination_first { pair.reverse(); }
            for packet in pair {
                let receipt = store.apply_sync(packet.clone(), now()).unwrap();
                assert!(receipt.edits.is_empty());
                assert_eq!(receipt.conflicts, usize::from(packet.source_id == a));
                store = Store::open(path.clone()).unwrap();
                assert_eq!(store.apply_sync(packet, now()).unwrap(), receipt);
                store.check_on_launch(now());
                assert!(store.snapshot(now()).notices.len() <= 1);
            }
            let status = &store.sync_status()[0];
            assert_eq!((status.pending_count, status.missing_count, status.conflict_count), (1, 1, 0));
            let dest = event_row(&store, b);
            assert_ne!(dest.id, original_id);
            assert_eq!(dest.details.title, "Private title");
            assert_eq!(dest.details.course, "Math");
            assert_eq!(dest.details.reminders, ReminderChoice::DueDay);
            assert_eq!(dest.extra.early_alert, Some(EARLY));
            assert!(dest.dismissed.contains(&Slot::DueDay));
            assert_eq!(store.snapshot(now()).notices.len(), 1);
            customize(&mut store, b, "", ReminderChoice::Both, None);
            let mut back = [delivery(b, 3, None), delivery(a, 3, Some(reminder()))];
            if destination_first { back.reverse(); }
            for packet in back {
                store.apply_sync(packet, now()).unwrap();
                store = Store::open(path.clone()).unwrap();
            }
            let returned = event_row(&store, a);
            assert_eq!(returned.id, original_id);
            assert_eq!(returned.details.title, "PC edit");
            assert_eq!(returned.details.course, "");
            assert_eq!(returned.details.reminders, ReminderChoice::Both);
            assert_eq!(returned.extra.early_alert, None);
            let repeat = store.apply_sync(delivery(a, 4, Some(reminder())), now()).unwrap();
            assert_eq!((repeat.updated, repeat.added, repeat.unchanged), (0, 0, 2));
        }
    }

    #[test]
    fn title_only_save_preserves_alert_transferred_while_destination_editor_was_open() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let mut store = Store::open(path.clone()).unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        store.apply_sync(delivery(b, 1, None), now()).unwrap();
        customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
        store.apply_sync(delivery(b, 2, Some(reminder())), now()).unwrap();

        let dest = event_row(&store, b);
        let (id, mut draft, extra) = (dest.id, dest.details.clone(), dest.visible_extra());
        assert_eq!(extra.early_alert, None);
        let context = serde_json::from_value(serde_json::json!({
            "original": draft, "originalEarlyAlert": extra.early_alert, "scope": "thisAndFuture"
        })).unwrap();
        store.apply_sync(delivery(a, 2, None), now()).unwrap();
        assert_eq!(event_row(&store, b).extra.early_alert, Some(EARLY));
        draft.title = "New title".into();
        store.save_edit(Some(id), draft, Some(extra), Some(context), now()).unwrap();

        let store = Store::open(path).unwrap();
        let saved = event_row(&store, b);
        assert_eq!(saved.details.title, "New title");
        assert_eq!(saved.details.course, "Math");
        assert_eq!(saved.details.reminders, ReminderChoice::None);
        assert_eq!(saved.extra.early_alert, Some(EARLY));
    }

    #[test]
    fn origin_empty_rejection_and_intervening_destination_edits_are_safe() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let mut store = Store::open(path.clone()).unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
        store.apply_sync(delivery(b, 1, Some(reminder())), now()).unwrap();
        let before = fs::read(&path).unwrap();
        let mut empty = delivery(a, 2, None);
        empty.items.clear();
        assert_eq!(store.apply_sync(empty, now()).unwrap_err(), "empty_list_unverified");
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(event_row(&store, b).details.course, "");
        customize(&mut store, b, "New", ReminderChoice::DayBefore, None);
        customize(&mut store, b, "New", ReminderChoice::Both, None);
        store = Store::open(path).unwrap();
        store.apply_sync(delivery(b, 2, Some(reminder())), now()).unwrap();
        store.apply_sync(delivery(a, 2, None), now()).unwrap();
        let dest = event_row(&store, b);
        assert_eq!(dest.details.course, "New");
        assert_eq!(dest.details.reminders, ReminderChoice::Both);
        assert_eq!(dest.extra.early_alert, Some(EARLY));
    }

    #[test]
    fn fresh_pairing_survives_failed_sync_and_unrelated_delivery_without_retaining_apple_content() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let mut store = Store::open(path.clone()).unwrap();
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        store.apply_sync(delivery(c, 1, None), now()).unwrap();
        store.restrict_pairings(&HashSet::from([a, b, c])).unwrap();
        customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
        store.apply_sync(delivery(a, 2, None), now()).unwrap();
        store.apply_sync(delivery(c, 2, None), now()).unwrap();
        let mut empty = delivery(b, 1, None);
        empty.items.clear();
        assert!(store.apply_sync(empty, now()).is_err());
        assert!(!fs::read_to_string(&path).unwrap().contains("Private title"));
        store = Store::open(path).unwrap();
        let future = SyncItem { due_date: now().date().succ_opt(), ..reminder() };
        store.apply_sync(delivery(b, 1, Some(future)), now()).unwrap();
        let moved = event_row(&store, b);
        assert_eq!(moved.details.course, "Math");
        assert_eq!(moved.details.reminders, ReminderChoice::None);
        assert!(moved.dismissed.is_empty());
        assert!(store.data.sync_sources[0].departures.is_empty());
    }

    #[test]
    fn a_confirmed_overlap_cancels_the_move_and_keeps_independent_settings() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path().join("store.json")).unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        customize(&mut store, a, "Math", ReminderChoice::DueDay, Some(EARLY));
        store.apply_sync(delivery(b, 1, Some(reminder())), now()).unwrap();
        store.check_on_launch(now());
        assert_eq!(store.snapshot(now()).notices.len(), 1);
        store.apply_sync(delivery(a, 2, Some(reminder())), now()).unwrap();
        store.check_on_launch(now());
        assert_eq!(store.snapshot(now()).notices.len(), 2);
        store.apply_sync(delivery(a, 3, None), now()).unwrap();
        assert_eq!(event_row(&store, b).details.course, "");
        assert_eq!(event_row(&store, b).extra.early_alert, None);
    }

    #[test]
    fn old_receipts_open_with_live_status_and_no_stale_conflict_count() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("store.json");
        let mut store = Store::open(path.clone()).unwrap();
        let a = Uuid::new_v4();
        store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
        store.set_submitted(event_row(&store, a).id, true).unwrap();
        let mut file: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let source = &mut file["sync_sources"][0];
        for field in ["twoWay", "pendingCount", "conflictCount", "missingCount"] {
            source["status"].as_object_mut().unwrap().remove(field);
        }
        source["status"]["receipt"].as_object_mut().unwrap().remove("conflicts");
        source["deliveries"][0]["receipt"].as_object_mut().unwrap().remove("conflicts");
        fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let mut store = Store::open(path).unwrap();
        let status = &store.sync_status()[0];
        assert!(status.two_way);
        assert_eq!(status.pending_count, 1);
        assert_eq!(status.receipt.conflicts, 0);
        store.revoke_pairing(a).unwrap();
        assert!(!store.sync_status()[0].two_way);
        assert_eq!(store.sync_status()[0].pending_count, 1);
    }

    #[test]
    fn unproven_moves_never_transfer_private_settings() {
        for case in ["changed", "time", "ambiguous", "same calendar", "revoked", "expired", "unbound", "single"] {
            let folder = tempfile::tempdir().unwrap();
            let mut store = Store::open(folder.path().join("store.json")).unwrap();
            let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
            store.apply_sync(delivery(a, 1, Some(reminder())), now()).unwrap();
            customize(&mut store, a, "Math", ReminderChoice::None, Some(EARLY));
            let mut target = delivery(b, 1, Some(reminder()));
            if case == "same calendar" { target.calendar_id = delivery(a, 1, None).calendar_id; }
            if case == "unbound" { target.calendar_id = None; }
            if case == "time" { target.items[0].created_at = item("different", 10).created_at; }
            if case == "changed" { target.items[0].external_id = Some("new".into()); }
            if case == "expired" || case == "single" {
                if case == "expired" { store.restrict_pairings(&HashSet::from([a, b])).unwrap(); }
                store.apply_sync(delivery(a, 2, None), now()).unwrap();
                if case == "expired" { store.apply_sync(delivery(b, 1, None), now()).unwrap(); }
                assert!(store.data.sync_sources[0].departures.is_empty());
                store.apply_sync(delivery(b, 2, Some(reminder())), now()).unwrap();
            } else {
                store.apply_sync(target, now()).unwrap();
                if case == "ambiguous" { store.apply_sync(delivery(c, 1, Some(reminder())), now()).unwrap(); }
                if case == "revoked" { store.revoke_pairing(b).unwrap(); }
                store.apply_sync(delivery(a, 2, None), now()).unwrap();
            }
            for row in &store.data.assignments {
                assert_eq!(row.details.course, "", "{case}");
                assert_eq!(row.extra.early_alert, None);
                assert_eq!(row.details.reminders, ReminderChoice::Both);
            }
        }
    }
}

#[test]
fn missing_review_suppresses_tray_and_startup_alerts_until_recovery() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let tomorrow = now().date().succ_opt();
    let phone = SyncItem {
        external_id: Some("draft".into()), due_date: tomorrow, ..item("Draft", 0)
    };
    let control = SyncItem {
        external_id: Some("control".into()), due_date: None, ..item("Undated", 1)
    };
    let full = |seq| writeback_snapshot(source, seq, vec![phone.clone(), control.clone()]);
    store.apply_sync(full(1), now()).unwrap();
    let original = &store.data.assignments[0];
    let id = original.id;
    let mut draft = original.details.clone();
    draft.title = "My pending title".into();
    store.save(Some(id), draft, now()).unwrap();
    let later = now() + chrono::Duration::hours(2);
    store.check_on_launch(later);
    assert!(store.has_due(later));
    assert!(store.snapshot(later).notices[0].startup);

    store.apply_sync(writeback_snapshot(source, 2, vec![control.clone()]), later).unwrap();
    assert!(store.snapshot(later).notices.is_empty());
    assert!(!store.has_due(later));
    let mut store = Store::open(path).unwrap();
    store.check_on_launch(later);
    assert!(!store.has_due(later));
    assert!(store.snapshot(later).notices.is_empty());
    let next_day = later + chrono::Duration::hours(14);
    assert!(!store.has_due(next_day));

    let receipt = store.apply_sync(full(3), later).unwrap();
    assert_eq!(receipt.edits[0].pending.title.as_ref().unwrap().value, "My pending title");
    assert!(store.snapshot(next_day).notices.iter().any(|notice|
        notice.token.id == id && notice.token.slots.contains(&Slot::DueDay)
    ));
}

#[test]
fn missing_review_keeps_other_alerts_and_cancels_custom_early_alert() {
    let folder = tempfile::tempdir().unwrap();
    let mut store = Store::open(folder.path().join("store.json")).unwrap();
    let source = Uuid::new_v4();
    let phone = SyncItem {
        external_id: Some("early".into()), due_time: Some(clock(22, 0, 0)), ..item("Lab", 0)
    };
    let other = SyncItem {
        external_id: Some("other".into()), due_date: now().date().succ_opt(), ..item("Other", 1)
    };
    store.apply_sync(writeback_snapshot(source, 1, vec![phone, other.clone()]), now()).unwrap();
    let original = &store.data.assignments[0];
    let mut draft = original.details.clone();
    draft.reminders = ReminderChoice::None;
    draft.title = "Lab revision".into();
    let mut extra = original.visible_extra();
    extra.early_alert = Some(crate::EarlyAlert { amount: 2, unit: crate::EarlyUnit::Hours });
    store.save_with_extra(Some(original.id), draft, extra, now()).unwrap();
    store.apply_sync(writeback_snapshot(source, 2, vec![other]), now()).unwrap();

    let later = now() + chrono::Duration::hours(2);
    store.check_on_launch(later);
    let snapshot = store.snapshot(later);
    assert_eq!(snapshot.notices.len(), 1);
    assert_eq!(snapshot.notices[0].title, "Other");
    assert!(snapshot.notices[0].startup);
    store.dismiss(&[snapshot.notices[0].token.clone()], later).unwrap();
    assert!(!store.has_due(later));
}

#[test]
fn replacement_resets_only_the_affected_consent_and_keeps_pending_work() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let other = Uuid::new_v4();
    let phone = SyncItem { external_id: Some("ek-test".into()), ..item("Draft", 0) };
    let packet = |seq| writeback_snapshot(source, seq, vec![phone.clone()]);
    store.apply_sync(packet(1), now()).unwrap();
    let mut second = writeback_snapshot(other, 1, vec![item("Personal", 1)]);
    second.list_name = "Personal".into();
    second.calendar_id = Some("other-calendar".into());
    second.items[0].external_id = Some("other-id".into());
    store.apply_sync(second, now()).unwrap();

    let id = store.data.assignments[0].id;
    let mut details = store.data.assignments[0].details.clone();
    details.course = "Art".into();
    details.reminders = ReminderChoice::DueDay;
    store.save(Some(id), details.clone(), now()).unwrap();
    store.set_submitted(id, true).unwrap();
    let revision = store.revision;
    let saved = std::fs::read(&path).unwrap();
    assert!(store.prepare_shortcut_replacement(source).unwrap_err().contains("QR"));
    assert_eq!(store.revision, revision);
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    assert_eq!(store.sync_sequence(source), 1);
    let mut before = store.sync_status();
    let affected = before.iter_mut().find(|s| s.source_id == source).unwrap();
    assert!(affected.calendar_bound && affected.two_way);
    affected.two_way = false;
    store.reset_pairing_consent(source).unwrap();

    let mut store = Store::open(path).unwrap();
    assert_eq!(json!(store.sync_status()), json!(before));
    for row in store.snapshot(now()).assignments {
        assert_eq!(row.apple.unwrap().editable, row.id != id);
    }
    assert!(store.set_submitted(id, false).is_err());
    let mut blocked = details.clone();
    blocked.title = "Blocked".into();
    assert!(store.save(Some(id), blocked, now()).is_err());
    let mut wrong = packet(2);
    wrong.calendar_id = Some("replacement-calendar".into());
    assert_eq!(store.apply_sync(wrong, now()).unwrap_err(), "calendar_mismatch");
    let mut one_way = packet(2);
    one_way.two_way = false;
    one_way.writeback = false;
    assert!(store.apply_sync(one_way, now()).unwrap().edits.is_empty());
    let row = store.data.assignments.iter().find(|row| row.id == id).unwrap();
    assert_eq!(row.details, details);
    assert!(store.prepare_shortcut_replacement(source).is_err());
    let resumed = store.apply_sync(packet(3), now()).unwrap();
    assert_eq!(resumed.edits.len(), 1);
    assert!(resumed.edits[0].pending.completed.as_ref().unwrap().value);
}

#[test]
fn revoked_reviews_survive_until_a_fresh_authenticated_snapshot() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Original", 0);
    phone.external_id = Some("first".into());
    let mut missing = item("Removed", 1);
    missing.external_id = Some("second".into());
    store.apply_sync(writeback_snapshot(source, 1, vec![phone.clone(), missing]), now()).unwrap();
    for row in store.data.assignments.clone() {
        let mut draft = row.details;
        draft.title.push_str(" edited");
        store.save(Some(row.id), draft, now()).unwrap();
    }
    phone.title = "Changed".into();
    let second = writeback_snapshot(source, 2, vec![phone.clone()]);
    store.apply_sync(second.clone(), now()).unwrap();
    store.revoke_pairing(source).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    let snapshot = store.snapshot(now());
    assert!(snapshot.assignments.iter().all(|row| {
        let apple = row.apple.as_ref().unwrap();
        apple.revoked && !apple.editable && apple.pending_fields == ["title"]
    }));
    let conflict = snapshot.assignments.iter().find_map(|row| {
        Some((row.id, row.apple.as_ref()?.conflicts.title.as_ref()?.id))
    }).unwrap();
    let review = snapshot.assignments.iter().find_map(|row| {
        Some((row.id, row.apple.as_ref()?.missing_review?))
    }).unwrap();
    let before = fs::read(&path).unwrap();
    let revision = store.revision;
    for choice in [ConflictChoice::KeepPc, ConflictChoice::UsePhone] {
        assert!(store.resolve_sync_conflict(conflict.0, conflict.1, choice, now()).is_err());
    }
    for choice in [MissingChoice::KeepCopy, MissingChoice::Discard] {
        assert!(store.resolve_missing_reminder(review.0, review.1, choice).is_err());
    }
    let mut draft = snapshot.assignments.iter().find(|r| r.id == conflict.0).unwrap().details.clone();
    draft.course = "Art".into();
    assert!(store.save(Some(conflict.0), draft.clone(), now()).is_err());
    assert!(store.delete(conflict.0).is_err());
    assert!(store.set_submitted(conflict.0, true).is_err());
    let mut next = writeback_snapshot(source, 3, vec![phone]);
    store.restrict_pairings(&HashSet::from([source])).unwrap();
    let mut wrong = next.clone();
    wrong.calendar_id = Some("wrong calendar".into());
    assert!(store.apply_sync(wrong, now()).is_err());
    store.apply_sync(second, now()).unwrap();
    assert!(store.delete(conflict.0).is_err());
    assert_eq!(store.revision, revision);
    assert_eq!(fs::read(&path).unwrap(), before);

    next.two_way = false;
    store.apply_sync(next, now()).unwrap();
    assert!(store.snapshot(now()).assignments.iter().all(|row| {
        let apple = row.apple.as_ref().unwrap();
        !apple.revoked && !apple.editable
    }));
    store.save(Some(conflict.0), draft, now()).unwrap();
    store.resolve_sync_conflict(conflict.0, conflict.1, ConflictChoice::KeepPc, now()).unwrap();
    store.resolve_missing_reminder(review.0, review.1, MissingChoice::KeepCopy).unwrap();
}

mod creation_tests {
    use super::*;
    use crate::AssignmentExtra;

    fn delivery(source: Uuid, sequence: u64) -> SyncBatch {
        let mut b = writeback_snapshot(source, sequence, vec![item("Anchor", 1)]);
        b.create_capable = true;
        b
    }

    fn enqueue(store: &mut Store, source: Uuid) -> Uuid {
        let details = item("Draft", 2).draft("Physics", ReminderChoice::Both);
        let extra = AssignmentExtra { list_id: Some(source), ..Default::default() };
        store.queue_creation(details, extra, now()).unwrap();
        store.data.assignments.last().unwrap().id
    }

    fn proof(source: Uuid, sequence: u64, op: Uuid) -> SyncBatch {
        let mut b = delivery(source, sequence);
        let mut phone = item("Phone revision", 2);
        phone.external_id = Some("apple-id".into());
        phone.completed = true;
        phone.due_date = None;
        b.items.push(phone);
        b.create_results.insert(op, "apple-id".into());
        b
    }

    #[test]
    fn desktop_approval_waits_for_a_live_phone_request_before_dispatch() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path().join("store")).unwrap();
        let source = Uuid::new_v4();
        let mut initial = delivery(source, 1);
        initial.items[0].external_id = Some("old".into());
        store.apply_sync(initial, now()).unwrap();
        let draft = enqueue(&mut store, source);
        let mut changed = delivery(source, 2);
        changed.items[0].external_id = Some("replacement".into());
        assert_eq!(store.apply_sync(changed.clone(), now()).unwrap_err(), "link_review_required");
        let review = store.preview_sync_links(&changed).unwrap();
        let approved = store.approve_sync_links(&changed, review.revision, now()).unwrap();
        assert!(approved.creates.is_empty());
        let mut next = delivery(source, 3);
        next.items = changed.items;
        let commands = store.apply_sync(next, now()).unwrap().creates;
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].origin_id, draft);
    }

    #[test]
    fn explicit_creation_proof_takes_precedence_over_a_reused_timestamp() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path().join("store")).unwrap();
        let source = Uuid::new_v4();
        let mut first = delivery(source, 1);
        let mut removed = item("Older unrelated task", 2);
        removed.external_id = Some("retired".into());
        first.items.push(removed);
        store.apply_sync(first.clone(), now()).unwrap();
        let id = enqueue(&mut store, source);
        let mut next = delivery(source, 2);
        next.items = first.items;
        let command = store.apply_sync(next, now()).unwrap().creates.remove(0);
        let receipt = store.apply_sync(proof(source, 3, command.op_id), now()).unwrap();
        assert_eq!(receipt.created, vec![command.op_id]);
        assert_eq!(receipt.deleted, 1);
        let view = store.snapshot(now());
        let row = view.assignments.iter().find(|row| row.id == id).unwrap();
        assert!(row.created_on_pc && row.creation.is_none());
        assert_eq!(row.details.course, "Physics");
    }

    #[test]
    fn manual_link_cannot_discard_another_reminders_pc_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path().join("store")).unwrap();
        let source = Uuid::new_v4();
        store.apply_sync(delivery(source, 1), now()).unwrap();
        let draft = enqueue(&mut store, source);
        let command = store.apply_sync(delivery(source, 2), now()).unwrap().creates.remove(0);
        let mut unknown = proof(source, 3, command.op_id);
        unknown.create_results.clear();
        store.apply_sync(unknown, now()).unwrap();
        let target = store.data.assignments.last().unwrap();
        let id = target.id;
        let mut details = target.details.clone();
        details.course = "Geography".into();
        store.save(Some(id), details, now()).unwrap();
        let before = fs::read(&store.path).unwrap();
        assert!(store.resolve_creation(draft, command.op_id, "link", Some(id), now()).is_err());
        assert_eq!(fs::read(&store.path).unwrap(), before);
    }

    #[test]
    fn draft_restart_lost_reply_and_ack_replay_preserve_identity_and_clear_stale_alerts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("store");
        let mut store = Store::open(path.clone()).unwrap();
        let source = Uuid::new_v4();
        store.apply_sync(delivery(source, 1), now()).unwrap();
        let id = enqueue(&mut store, source);
        let cancelled = enqueue(&mut store, source);
        store.delete(cancelled).unwrap();
        let mut store = Store::open(path.clone()).unwrap();
        let view = store.snapshot(now());
        let r = view.assignments.iter().find(|r| r.id == id).unwrap();
        assert_eq!(r.extra.list_id, Some(source));
        let mut edit = r.details.clone();
        edit.due_time = Some(clock(0, 0, 0));
        store.save_with_extra(Some(id), edit, r.extra.clone(), now()).unwrap();
        let receipt = store.apply_sync(delivery(source, 2), now()).unwrap();
        assert_eq!(receipt.creates.len(), 1);
        let sent = &receipt.creates[0];
        assert_eq!(sent.due_time, Some(clock(0, 0, 0)));
        let mut store = Store::open(path.clone()).unwrap();
        assert!(store.apply_sync(delivery(source, 2), now()).unwrap().creates.is_empty());
        assert!(store.delete(id).is_err());
        store.check_on_launch(now());
        assert!(store.startup_pending.contains(&id));
        let result = store.apply_sync(proof(source, 3, sent.op_id), now()).unwrap();
        assert_eq!(result.created, vec![sent.op_id]);
        assert!(!store.startup_pending.contains(&id));
        let mut store = Store::open(path).unwrap();
        let replay = store.apply_sync(proof(source, 4, sent.op_id), now()).unwrap();
        assert_eq!(replay.created, result.created);
        assert_eq!((replay.updated, replay.added), (0, 0));
        assert_eq!(store.data.assignments.len(), 2);
        let r = store.data.assignments.iter().find(|r| r.id == id).unwrap();
        assert!(r.submitted);
        assert_eq!(r.details.title, "Phone revision");
        assert_eq!(r.details.course, "Physics");
        assert!(r.details.due_date.is_none());
    }

    #[test]
    fn later_pc_edits_conflict_with_independent_phone_changes() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path().join("store")).unwrap();
        let source = Uuid::new_v4();
        store.apply_sync(delivery(source, 1), now()).unwrap();
        let id = enqueue(&mut store, source);
        let op = store.apply_sync(delivery(source, 2), now()).unwrap().creates[0].op_id;
        let mut edit = store.data.assignments.last().unwrap().details.clone();
        edit.title = "PC revision".into();
        store.save(Some(id), edit, now()).unwrap();
        let mut b = proof(source, 3, op);
        b.outcomes = Some(Default::default());
        let receipt = store.apply_sync(b, now()).unwrap();
        assert_eq!(receipt.conflicts, 1);
        let row = store.data.assignments.last().unwrap();
        assert_eq!(row.details.title, "PC revision");
        assert_eq!(row.apple.as_ref().unwrap().agreed.as_ref().unwrap().title, "Draft");
        Store::open(store.path.clone()).unwrap();
    }

    #[test]
    fn missing_proof_requires_review_and_replacement_never_reissues() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path().join("store")).unwrap();
        let source = Uuid::new_v4();
        store.apply_sync(delivery(source, 1), now()).unwrap();
        let id = enqueue(&mut store, source);
        let second = enqueue(&mut store, source);
        let sent = store.apply_sync(delivery(source, 2), now()).unwrap().creates;
        let mut b = proof(source, 3, sent[0].op_id);
        b.create_results.clear();
        let result = store.apply_sync(b, now()).unwrap();
        assert_eq!(result.create_reviews, 2);
        assert!(result.creates.is_empty());
        let target = store.data.assignments.last().unwrap().id;
        store.resolve_creation(id, sent[0].op_id, "link", Some(target), now()).unwrap();
        assert!(store.resolve_creation(second, sent[1].op_id, "link", Some(id), now()).is_err());
        store.resolve_creation(second, sent[1].op_id, "retry", None, now()).unwrap();
        assert_eq!(store.sync_status()[0].create_count, 1);
        store.reset_pairing_consent(source).unwrap();
        assert!(store.apply_sync(delivery(source, 4), now()).unwrap().creates.is_empty());
        let view = store.snapshot(now());
        let r = view.assignments.iter().find(|r| r.id == second).unwrap();
        let c = r.creation.as_ref().unwrap();
        assert!(c.paused);
        assert_ne!(c.op_id, sent[1].op_id);
        store.resolve_creation(second, c.op_id, "local", None, now()).unwrap();
        assert!(store.data.assignments.iter().find(|r| r.id == second).unwrap().extra.list_id.is_none());
    }
}

fn field_snapshot(source: Uuid, seq: u64, phone: &SyncItem) -> SyncBatch {
    let mut b = writeback_snapshot(source, seq, vec![phone.clone()]);
    b.field_capable = true;
    b
}

fn field_save(store: &mut Store, original: &Draft, fields: serde_json::Value) -> Result<(), String> {
    let context = serde_json::from_value(json!({
        "original": original, "scope": "thisAndFuture", "fieldEdits": fields,
    })).unwrap();
    store.save_edit(Some(store.data.assignments[0].id), original.clone(), None, Some(context), now())
}

#[test]
fn field_edits_merge_without_overwriting_unrelated_changes_and_validate_atomically() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("data.json")).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Old", 0);
    phone.external_id = Some("id".into());
    store.apply_sync(field_snapshot(source, 1, &phone), now()).unwrap();
    let original = store.data.assignments[0].details.clone();
    phone.title = "New".into();
    phone.priority = "medium".into();
    store.apply_sync(field_snapshot(source, 2, &phone), now()).unwrap();
    let edit = |value: &str| json!({"sourceId": source, "notes": {"original": "test note", "value": value}});
    let mut stale = edit("");
    stale["priority"] = json!({"original":"low","value":"none"});
    assert!(field_save(&mut store, &original, stale).is_err());
    for invalid in ["bad\0".into(), "é".repeat(16385)] {
        assert!(field_save(&mut store, &original, edit(&invalid)).is_err());
    }
    let mut wrong = edit("");
    wrong["sourceId"] = json!(Uuid::new_v4());
    assert!(field_save(&mut store, &original, wrong).is_err());
    field_save(&mut store, &original, edit("")).unwrap();
    assert!(field_save(&mut store, &original, edit("stale")).is_err());
    let row = &store.data.assignments[0];
    assert_eq!(row.details.title, "New");
    let apple = row.apple_view(&store.data.sync_sources).unwrap();
    assert_eq!(apple.notes, "");
    assert_eq!(apple.priority, "medium");
    assert_eq!(apple.source_id, Some(source));
    field_save(&mut store, &original, json!({"sourceId":source,"notes":{"original":"","value":"test note"}})).unwrap();
    assert!(store.data.assignments[0].apple.as_ref().unwrap().pending.is_none());
    store.disable_field_review();
    assert!(field_save(&mut store, &original, edit("")).is_err());
}

#[test]
fn filtered_field_dispatch_survives_restart_retry_and_independent_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Old", 0);
    phone.external_id = Some("id".into());
    store.apply_sync(field_snapshot(source, 1, &phone), now()).unwrap();
    let id = store.data.assignments[0].id;
    let mut draft = store.data.assignments[0].details.clone();
    let note = "  line one\r\n line two \n";
    field_save(&mut store, &draft, json!({"sourceId":source,
        "notes":{"original":"test note","value":note},
        "priority":{"original":"low","value":"high"}})).unwrap();
    let first = store.apply_sync(field_snapshot(source, 2, &phone), now()).unwrap().edits.remove(0);
    assert_eq!(first.pending.notes.as_ref().unwrap().value, note);
    draft.title = "PC".into();
    store.save(Some(id), draft, now()).unwrap();
    let mut legacy = writeback_snapshot(source, 3, vec![phone.clone()]);
    legacy.items[0].notes = note.into();
    let filtered = store.apply_sync(legacy, now()).unwrap().edits.remove(0);
    assert!(filtered.pending.title.is_some());
    assert!(filtered.pending.notes.is_none() && filtered.pending.priority.is_none());
    assert!(filtered.agreed.notes.is_none() && filtered.agreed.priority.is_none());
    drop(store);
    let mut store = Store::open(path).unwrap();
    let apple = store.data.assignments[0].apple.as_ref().unwrap();
    assert_eq!(apple.issued.as_ref().unwrap().notes, first.pending.notes);
    let retry = store.apply_sync(field_snapshot(source, 4, &phone), now()).unwrap().edits.remove(0);
    assert_eq!(retry.pending.notes, first.pending.notes);
    assert_eq!(retry.pending.priority, first.pending.priority);
    phone.notes = "iPhone".into();
    phone.priority = "medium".into();
    phone.title = "PC".into();
    assert!(store.apply_sync(field_snapshot(source, 5, &phone), now()).unwrap().edits.is_empty());
    let conflicts = store.data.assignments[0].apple.as_ref().unwrap().details.conflicts.clone();
    // A one-way/legacy snapshot can lack exact values. It cannot settle
    // a field decision, even if it happens to match the PC edit.
    let mut legacy = writeback_snapshot(source, 6, vec![phone.clone()]);
    legacy.items[0].notes = note.into();
    legacy.items[0].priority = "high".into();
    assert!(store.apply_sync(legacy, now()).unwrap().edits.is_empty());
    let note_id = conflicts.notes.as_ref().unwrap().id;
    assert_eq!(store.data.assignments[0].apple.as_ref().unwrap().details.conflicts, conflicts);
    assert!(store.resolve_sync_conflict(id, note_id, ConflictChoice::UsePhone, now()).is_err());
    store.apply_sync(field_snapshot(source, 7, &phone), now()).unwrap();
    store.resolve_sync_conflict(id, note_id, ConflictChoice::UsePhone, now()).unwrap();
    store.resolve_sync_conflict(id, conflicts.priority.unwrap().id, ConflictChoice::KeepPc, now()).unwrap();
    let next = store.apply_sync(field_snapshot(source, 8, &phone), now()).unwrap().edits.remove(0);
    assert!(next.pending.notes.is_none());
    assert_eq!(next.agreed.priority.as_deref(), Some("medium"));
    let op = next.pending.priority.unwrap().op_id;
    assert_ne!(op, first.pending.priority.unwrap().op_id);
    phone.priority = "high".into();
    let mut result = field_snapshot(source, 9, &phone);
    result.outcomes = Some(BTreeMap::from([(op, OperationOutcome::Applied)]));
    assert_eq!(store.apply_sync(result, now()).unwrap().confirmed, vec![op]);
    let apple = store.data.assignments[0].apple.as_ref().unwrap();
    assert_eq!(apple.details.notes, "iPhone");
    assert!(apple.pending.is_none() && apple.issued.is_none());
}

#[test]
fn pre_field_store_round_trips_without_optional_baselines() {
    let legacy = json!({"title":"Lab","dueDate":null,"dueTime":null,"completed":false});
    let agreed: AgreedState = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(serde_json::to_value(agreed).unwrap(), legacy);
}

#[test]
fn non_review_store_remains_legacy_shaped_and_reopens_for_an_opted_in_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.json");
    let source = Uuid::new_v4();
    let mut phone = item("Lab", 0);
    phone.external_id = Some("lab".into());
    let mut store = Store::open(path.clone()).unwrap();
    store.apply_sync(writeback_snapshot(source, 1, vec![phone.clone()]), now()).unwrap();
    drop(store);
    let on_disk: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let apple = &on_disk["assignments"][0]["apple"];
    assert_eq!(apple["details"]["notes"], "test note");
    for field in ["notes", "priority"] {
        assert!(apple["agreed"].get(field).is_none());
    }
    assert!(apple["details"].get("fieldEditable").is_none());
    assert!(apple["details"].get("sourceId").is_none());
    assert!(on_disk["sync_sources"][0].get("field_capable").is_none());
    let mut store = Store::open(path).unwrap();
    let draft = store.data.assignments[0].details.clone();
    let fields = json!({"sourceId":source,"notes":{"original":"test note","value":"PC"}});
    assert!(field_save(&mut store, &draft, fields.clone()).is_err());
    let receipt = store.apply_sync(field_snapshot(source, 2, &phone), now()).unwrap();
    assert_eq!(receipt.unchanged, 1);
    field_save(&mut store, &draft, fields).unwrap();
    phone.priority = "high".into();
    let edit = store.apply_sync(field_snapshot(source, 3, &phone), now()).unwrap().edits.remove(0);
    assert_eq!(edit.agreed.notes.as_deref(), Some("test note"));
    assert!(edit.pending.priority.is_none() && edit.agreed.priority.is_none());
    assert_eq!(store.data.assignments[0].apple.as_ref().unwrap().details.priority, "high");
}

#[test]
fn field_review_approval_and_missing_copy_never_issue_or_drop_a_local_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("test.json")).unwrap();
    let source = Uuid::new_v4();
    let mut phone = item("Lab", 0);
    phone.external_id = Some("lab".into());
    let mut other = item("Replacement", 1);
    other.external_id = Some("old".into());
    let mut first = field_snapshot(source, 1, &phone);
    first.items.push(other.clone());
    store.apply_sync(first, now()).unwrap();
    let draft = store.data.assignments[0].details.clone();
    let id = store.data.assignments[0].id;
    let edit = json!({"sourceId":source,"notes":{"original":"test note","value":"  PC note\n"},
        "priority":{"original":"low","value":"medium"}});
    field_save(&mut store, &draft, edit).unwrap();
    other.external_id = Some("new".into());
    let mut held = field_snapshot(source, 2, &phone);
    held.items.push(other.clone());
    assert_eq!(store.apply_sync(held.clone(), now()).unwrap_err(), "link_review_required");
    let revision = store.preview_sync_links(&held).unwrap().revision;
    assert!(store.approve_sync_links(&held, revision, now()).unwrap().edits.is_empty());
    assert!(store.data.assignments[0].apple.as_ref().unwrap().issued.is_none());
    let receipt = store.apply_sync(field_snapshot(source, 3, &other), now()).unwrap();
    assert!(receipt.edits.is_empty());
    let review = store.data.assignments[0].apple.as_ref().unwrap().details.missing_review.unwrap();
    store.resolve_missing_reminder(id, review, MissingChoice::KeepCopy).unwrap();
    let row = store.data.assignments.iter().find(|r| r.id == id).unwrap();
    assert!(row.apple.is_none());
    assert_eq!(row.extra.notes, "  PC note\n");
    assert_eq!(row.extra.priority, crate::Priority::Medium);
}

mod remote_actions {
    use super::*;

    fn snapshot(source: Uuid, sequence: u64, include: bool) -> SyncBatch {
        let mut anchor = item("Anchor", if source.as_u128() == 1 { 1 } else { 2 });
        anchor.external_id = Some(source.to_string());
        let mut items = vec![anchor];
        if include {
            let mut event = item("Test", 0);
            event.external_id = Some("test-id".into());
            items.push(event);
        }
        let mut b = writeback_snapshot(source, sequence, items);
        b.calendar_id = Some(source.to_string());
        b.field_capable = true;
        b.action_capable = true;
        if include {
            b.action_versions.insert("test-id".into(), "version".into());
        }
        b
    }

    fn setup() -> (tempfile::TempDir, Store, Uuid, Uuid, Uuid) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(dir.path().join("data")).unwrap();
        let (a, b) = (Uuid::from_u128(1), Uuid::from_u128(2));
        store.apply_sync(snapshot(a, 1, true), now()).unwrap();
        store.apply_sync(snapshot(b, 1, false), now()).unwrap();
        let mut draft = store.data.assignments[1].details.clone();
        let id = store.data.assignments[1].id;
        draft.course = "Physics".into();
        store.save(Some(id), draft, now()).unwrap();
        let view = serde_json::to_value(store.snapshot(now())).unwrap();
        assert_eq!(view["actionRevision"], json!(store.revision));
        assert_eq!(view["actionListIds"], json!([a, b]));
        (dir, store, a, b, id)
    }

    #[test]
    fn delete_once_and_require_explicit_proof_after_loss() {
        for keep in [false, true] {
            let (dir, mut s, a, _, id) = setup();
            s.queue_remote_action(id, s.revision, "delete", None, keep)
                .unwrap();
            assert_eq!(s.sync_status()[0].pending_count, 1);
            assert!(s.set_submitted(id, true).is_err());
            assert!(s.delete(id).is_err());
            let op = s
                .apply_sync(snapshot(a, 2, true), now())
                .unwrap()
                .action
                .unwrap();
            let mut s = Store::open(dir.path().join("data")).unwrap();
            assert!(s
                .apply_sync(snapshot(a, 2, true), now())
                .unwrap()
                .action
                .is_none());
            assert!(s
                .apply_sync(snapshot(a, 3, false), now())
                .unwrap()
                .action
                .is_none());
            assert!(s
                .data
                .assignments
                .iter()
                .any(|r| r.id == id && r.alerts_paused()));
            for seq in [4, 5] {
                let mut proof = snapshot(a, seq, false);
                proof.action_results.insert(op.op_id, "deleted".into());
                assert_eq!(
                    s.apply_sync(proof, now()).unwrap().action_confirmed,
                    vec![op.op_id]
                );
                assert_eq!(
                    s.data
                        .assignments
                        .iter()
                        .any(|r| r.id == id && r.apple.is_none()),
                    keep
                );
            }
        }
    }

    #[test]
    fn move_preserves_original_row_in_both_orders() {
        for destination_first in [false, true] {
            let (dir, mut s, a, b, id) = setup();
            s.queue_remote_action(id, s.revision, "move", Some(b), false)
                .unwrap();
            let op = s
                .apply_sync(snapshot(a, 2, true), now())
                .unwrap()
                .action
                .unwrap();
            let mut proof = snapshot(a, 3, false);
            proof.action_results.insert(op.op_id, "moved".into());
            let destination = snapshot(b, 2, true);
            let (first, last) = if destination_first {
                (destination, proof)
            } else {
                (proof, destination)
            };
            s.apply_sync(first, now()).unwrap();
            let mut s = Store::open(dir.path().join("data")).unwrap();
            s.apply_sync(last, now()).unwrap();
            assert_eq!(s.data.assignments.len(), 3);
            let row = s.data.assignments.iter().find(|r| r.id == id).unwrap();
            assert_eq!(row.details.course, "Physics");
            assert_eq!(row.apple.as_ref().unwrap().source_id, b);
            assert!(!row.alerts_paused());
        }
    }

    #[test]
    fn stale_cancel_and_review() {
        for case in 0..5 {
            let (_dir, mut s, a, b, id) = setup();
            assert!(s
                .queue_remote_action(id, Uuid::nil(), "delete", None, false)
                .is_err());
            s.queue_remote_action(id, s.revision, "move", Some(b), false)
                .unwrap();
            let op = s
                .snapshot(now())
                .assignments
                .iter()
                .find_map(|r| r.remote_action.clone())
                .unwrap();
            s.resolve_remote_action(id, op.op_id, "cancel").unwrap();
            s.queue_remote_action(id, s.revision, "move", Some(b), false)
                .unwrap();
            let mut change = snapshot(a, 2, true);
            match case {
                0 => change.items[1].title = "Changed".into(),
                1 => {
                    change.items[1].external_id = Some("new".into());
                    change.action_versions.clear();
                }
                2 => change.action_versions.clear(),
                3 => s.revoke_pairing(b).unwrap(),
                _ => s.reset_pairing_consent(a).unwrap(),
            }
            assert!(s.apply_sync(change, now()).unwrap().action.is_none());
            assert_eq!(s.sync_status()[0].conflict_count, 1);
            let review = s
                .snapshot(now())
                .assignments
                .iter()
                .find_map(|r| r.remote_action.clone())
                .unwrap();
            assert_eq!(review.state, "review");
            s.resolve_remote_action(id, review.op_id, "keepCopy")
                .unwrap();
            let extra = &s
                .data
                .assignments
                .iter()
                .find(|r| r.id == id)
                .unwrap()
                .extra;
            assert_eq!(extra.notes, "test note");
            assert_eq!(extra.subtasks[0].title, "Scope");
            assert!(extra.flagged);
        }
    }

    #[test]
    fn verify_only_and_last_item_never_dispatch() {
        let (_dir, mut s, a, _, id) = setup();
        s.queue_remote_action(id, s.revision, "delete", None, false)
            .unwrap();
        let mut verify = snapshot(a, 2, true);
        verify.outcomes = Some(Default::default());
        assert!(s.apply_sync(verify, now()).unwrap().action.is_none());
        let mut last = snapshot(a, 3, true);
        last.items.remove(0);
        let result = s.apply_sync(last, now()).unwrap();
        assert!(result.action.is_none());
        assert_eq!(result.conflicts, 1);
        let op = s
            .snapshot(now())
            .assignments
            .iter()
            .find_map(|r| r.remote_action.clone())
            .unwrap();
        s.resolve_remote_action(id, op.op_id, "discard").unwrap();
        assert!(!s.data.assignments.iter().any(|r| r.id == id));
    }

    #[test]
    fn corrupted_operation_is_not_loaded() {
        let (dir, mut s, _, _, id) = setup();
        s.queue_remote_action(id, s.revision, "delete", None, false)
            .unwrap();
        let path = dir.path().join("data");
        let mut data: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        data["assignments"][1]["apple"]["action"]["view"]["kind"] = json!("invalid");
        fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
        assert!(matches!(Store::open(path),Err(e) if e.contains("Invalid saved iPhone action")));
    }

    #[test]
    fn stale_move_proof_cannot_overrule_a_later_destination_departure() {
        let (dir, mut s, a, b, id) = setup();
        s.queue_remote_action(id, s.revision, "move", Some(b), false).unwrap();
        let op = s.apply_sync(snapshot(a, 2, true), now()).unwrap().action.unwrap();
        s.apply_sync(snapshot(b, 2, true), now()).unwrap();
        drop(s);
        let mut s = Store::open(dir.path().join("data")).unwrap();
        s.apply_sync(snapshot(b, 3, false), now()).unwrap();
        let mut proof = snapshot(a, 3, false);
        proof.action_results.insert(op.op_id, "moved".into());
        let result = s.apply_sync(proof, now()).unwrap();
        assert!(result.action_confirmed.is_empty() && result.action_unmatched.is_empty());
        assert_eq!(result.conflicts, 1);
        let row = s.data.assignments.iter().find(|r| r.id == id).unwrap();
        assert_eq!(row.apple.as_ref().unwrap().source_id, a);
        assert_eq!(row.details.course, "Physics");
        assert!(row.alerts_paused());
    }

    #[test]
    fn manual_recovery_after_an_empty_read_does_not_authorize_a_retry() {
        let (dir, mut s, a, b, id) = setup();
        s.queue_remote_action(id, s.revision, "move", Some(b), false).unwrap();
        let op = s.apply_sync(snapshot(a, 2, true), now()).unwrap().action.unwrap();
        let mut empty = snapshot(a, 3, false);
        empty.items.clear();
        assert_eq!(s.apply_sync(empty, now()).unwrap_err(), "empty_list_unverified");
        assert!(s.resolve_remote_action(id, op.op_id, "cancel").is_err());
        assert!(s.resolve_remote_action(id, op.op_id, "discard").is_err());
        s.resolve_remote_action(id, op.op_id, "review").unwrap();
        drop(s);
        let mut s = Store::open(dir.path().join("data")).unwrap();
        let mut late = snapshot(a, 4, false);
        late.action_results.insert(op.op_id, "moved".into());
        let ack = s.apply_sync(late, now()).unwrap();
        assert!(ack.action.is_none() && ack.action_confirmed.is_empty());
        assert_eq!(ack.conflicts, 1);
        s.resolve_remote_action(id, op.op_id, "keepCopy").unwrap();
        let row = s.data.assignments.iter().find(|r| r.id == id).unwrap();
        assert!(row.apple.is_none());
        assert_eq!(row.extra.notes, "test note");
        assert_eq!(s.snapshot(now()).action_list_ids.len(), 2);
    }

    #[test]
    fn unmatched_proofs_are_identified_for_local_review_without_retiring_live_operations() {
        let (_dir, mut s, a, b, id) = setup();
        let orphan = Uuid::new_v4();
        s.queue_remote_action(id, s.revision, "delete", None, false).unwrap();
        let mut restored = snapshot(a, 2, true);
        restored.action_results.insert(orphan, "deleted".into());
        let notice = s.apply_sync(restored.clone(), now()).unwrap();
        assert!(notice.action.is_none() && notice.action_confirmed.is_empty());
        assert_eq!(notice.action_unmatched, vec![orphan]);
        assert_eq!(s.apply_sync(restored, now()).unwrap().action_unmatched, vec![orphan]);
        let op = s.apply_sync(snapshot(a, 3, true), now()).unwrap().action.unwrap();
        let mut wrong = snapshot(b, 2, false);
        wrong.action_results.insert(op.op_id, "deleted".into());
        let notice = s.apply_sync(wrong, now()).unwrap();
        assert_eq!(notice.action_unmatched, vec![op.op_id]);
        assert!(notice.action_confirmed.is_empty());
        assert!(s.data.assignments.iter().any(|r| r.id == id));
    }

    #[test]
    fn conflicting_destination_cannot_steal_a_move() {
        let (dir, mut s, a, b, id) = setup();
        s.queue_remote_action(id, s.revision, "move", Some(b), false)
            .unwrap();
        let op = s
            .apply_sync(snapshot(a, 2, true), now())
            .unwrap()
            .action
            .unwrap();
        let mut conflicting = snapshot(b, 2, true);
        conflicting.items[1].notes = "Different".into();
        s.apply_sync(conflicting, now()).unwrap();
        let mut s = Store::open(dir.path().join("data")).unwrap();
        let mut proof = snapshot(a, 3, false);
        proof.action_results.insert(op.op_id, "moved".into());
        let result = s.apply_sync(proof, now()).unwrap();
        assert!(result.action_confirmed.is_empty());
        assert_eq!(result.conflicts, 1);
        assert_eq!(
            s.data
                .assignments
                .iter()
                .find(|r| r.id == id)
                .unwrap()
                .apple
                .as_ref()
                .unwrap()
                .source_id,
            a
        );
    }
}
