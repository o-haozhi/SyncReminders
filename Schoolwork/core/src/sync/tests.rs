use super::*;
use crate::{clock, fs, Slot, Status};
use serde_json::json;

fn now() -> NaiveDateTime {
    NaiveDateTime::parse_from_str("2026-11-28 18:00", "%Y-%m-%d %H:%M").unwrap()
}

fn item(title: &str, seconds: i64) -> SyncItem {
    SyncItem {
        external_id: None,
        created_at: DateTime::from_timestamp(1_800_000_000 + seconds, 0).unwrap(),
        title: title.into(), due_date: Some(now().date()), due_time: None,
        completed: false, notes: "test note".into(), flagged: true, priority: "low".into(),
        tags: vec!["class".into()], subtasks: vec!["Scope".into()],
        recurring: false,
    }
}

fn batch(source_id: Uuid, list_name: &str, sequence: u64, items: Vec<SyncItem>) -> SyncBatch {
    SyncBatch {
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
    assert_eq!(store.apply_sync(batch(source, "Biology", 4, vec![]), now()).unwrap().deleted, 1);
    assert_eq!(store.data.assignments.len(), 2);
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
    assert_eq!(store.apply_sync(batch(source, "Test", 1, vec![]), now()).unwrap_err(), "stale_delivery");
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
    assert_eq!(partial.edits.len(), 1);
    assert_eq!(partial.edits[0].pending.title, None);
    assert_eq!(partial.edits[0].pending.deadline, None);
    assert!(partial.edits[0].pending.completed.is_some());
    let get_conflicts = |s: &Store| s.snapshot(now()).assignments.into_iter()
        .find(|a| a.id == id).unwrap().apple.unwrap().conflicts;
    let visible = get_conflicts(&store);
    let old_choice = visible.title.unwrap().id;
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
