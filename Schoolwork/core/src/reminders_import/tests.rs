use super::*;
use crate::{clock, Slot};

const SAMPLE: &str = "---
title: Read chapter 3
due: 28 Nov 2026 at 12:00\u{202f}AM
completed: No
identifier_or_created:27/11/26, 1:18:31\u{202f}PM GMT+9
tag:
---
title: Submit lab report
due: 29 Nov 2026 at 4:30\u{202f}PM
completed: No
identifier_or_created:27/11/26, 1:18:44\u{202f}PM GMT+9
tag:
---
title: Finish practice quiz
due: 26 Nov 2026 at 12:00\u{202f}AM
completed: Yes
identifier_or_created:27/11/26, 1:19:04\u{202f}PM GMT+9
tag:
---
title: Fourth Test
due: 30 Nov 2026 at 12:00\u{202f}AM
completed: No
identifier_or_created:27/11/26, 1:30:53\u{202f}PM GMT+9
tag: Schoolwork-midnight";

fn at(value: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M").unwrap()
}

fn use_preview(store: &mut Store, content: &str, now: NaiveDateTime) {
    let preview = store.preview_reminders("Schoolwork Test", content).unwrap();
    store.import_reminders("Schoolwork Test", content, preview.revision, Vec::new(), now).unwrap();
}

#[test]
fn actual_export_preserves_midnight_dates_and_completion() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(temp.path().join("assignments.json")).unwrap();
    let preview = store.preview_reminders("Schoolwork Test", SAMPLE).unwrap();
    assert!(preview.rows.iter().all(|row| row.status == ImportStatus::Add));
    assert!(store.data.assignments.is_empty());
    let details: Vec<_> = preview.rows.iter().map(|row| row.details.as_ref().unwrap()).collect();
    assert_eq!(details[0].due_time, None);
    assert_eq!(details[1].due_time, Some(clock(16, 30, 0)));
    assert_eq!(details[3].due_time, Some(clock(0, 0, 0)));
    assert_eq!(preview.rows[2].submitted, Some(true));
    let now = at("2026-11-28 09:00");
    use_preview(&mut store, SAMPLE, now);
    assert_eq!(store.data.assignments.len(), 4);
    assert_eq!(store.data.assignments[0].details.course, "Schoolwork Test");
    assert!(store.data.assignments[2].submitted);
    assert!(!store.has_due(now));
    assert_eq!(store.data.assignments[0].dismissed, [Slot::DayBefore, Slot::DueDay].into_iter().collect());
    assert!(store.has_due(at("2026-11-28 19:00")));
}

#[test]
fn deleted_reminder_can_be_imported_again() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    let now = at("2026-11-28 09:00");
    use_preview(&mut store, SAMPLE, now);
    let active = store.data.assignments[0].id;
    let submitted = store.data.assignments[2].id;
    store.check_on_launch(now);
    assert!(store.startup_pending.contains(&active));
    store.delete(active).unwrap();
    store.delete(submitted).unwrap();
    assert!(!store.has_due(now));
    assert!(store.delete(active).is_err());
    let mut store = Store::open(path).unwrap();
    assert_eq!(store.data.assignments.len(), 2);
    let preview = store.preview_reminders("Schoolwork Test", SAMPLE).unwrap();
    assert_eq!(preview.rows[0].status, ImportStatus::Add);
    assert_eq!(preview.rows[2].status, ImportStatus::Add);
    use_preview(&mut store, SAMPLE, now);
    assert_eq!(store.data.assignments.len(), 4);
    assert!(store.data.assignments.iter().all(|item| item.id != active && item.id != submitted));
}

#[test]
fn repeat_import_matches_renamed_items_by_creation_time_without_removing_absent_items() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    let first = at("2026-11-27 13:40");
    use_preview(&mut store, SAMPLE, first);
    let mut reopened = Store::open(path).unwrap();
    let before = reopened.preview_reminders("schoolwork test", SAMPLE).unwrap();
    assert!(before.rows.iter().all(|row| row.status == ImportStatus::Unchanged));
    use_preview(&mut reopened, SAMPLE, first);
    assert_eq!(reopened.data.assignments.len(), 4);
    let original = reopened.data.assignments[0].clone();
    let mut local_details = original.details;
    local_details.course = "Physics".into();
    local_details.reminders = ReminderChoice::DueDay;
    reopened.save(Some(original.id), local_details, first).unwrap();
    let updated = "---
title: Read chapter 3 revised
due: 1 Dec 2026 at 2:15 PM
completed: Yes
identifier_or_created: 27/11/26, 4:18:31 AM GMT+0
tag:";
    let preview = reopened.preview_reminders("Schoolwork Test", updated).unwrap();
    assert_eq!(preview.rows[0].status, ImportStatus::Update);
    assert_eq!(preview.rows[0].previous.as_ref().unwrap().details.title, "Read chapter 3");
    use_preview(&mut reopened, updated, first);
    let saved = &reopened.data.assignments[0];
    assert_eq!(reopened.data.assignments.len(), 4);
    assert_eq!(saved.id, original.id);
    assert_eq!(saved.details.title, "Read chapter 3 revised");
    assert_eq!(saved.details.due_date.unwrap().to_string(), "2026-12-01");
    assert_eq!(saved.details.due_time, Some(clock(14, 15, 0)));
    assert!(saved.submitted);
    assert_eq!(saved.details.course, "Physics");
    assert_eq!(saved.details.reminders, ReminderChoice::DueDay);
    assert_eq!(reopened.preview_reminders("Different list", updated).unwrap().rows[0].status, ImportStatus::Add);
}

#[test]
fn invalid_rows_are_reviewable_and_ambiguous_rows_require_a_choice() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(temp.path().join("assignments.json")).unwrap();
    let content = "﻿---
title: Undated
due:
completed: No
identifier_or_created: 27/11/26, 1:19:04 PM GMT+9
---
title: Ambiguous
due: 28 Nov 2026 at 2:30 PM
completed: No
identifier_or_created: 27/11/26, 1:19:04 PM GMT+9
---
title: Invalid date
due: 32 Nov 2026 at 2:30 PM
completed: No
identifier_or_created: 27/11/26, 1:20:04 PM GMT+9";
    let preview = store.preview_reminders("Schoolwork Test", content).unwrap();
    assert_eq!(preview.rows.iter().map(|row| row.status).collect::<Vec<_>>(),
        [ImportStatus::Skip, ImportStatus::Review, ImportStatus::Skip]);
    let now = at("2026-11-27 13:40");
    assert!(store.import_reminders("Schoolwork Test", content, preview.revision, Vec::new(), now).is_err());
    assert!(store.data.assignments.is_empty());
    store.import_reminders("Schoolwork Test", content, preview.revision,
        vec![ImportChoice { row: 2, action: ImportAction::Add }], now).unwrap();
    assert_eq!(store.data.assignments.len(), 1);
    assert!(store.import_reminders("Schoolwork Test", content, preview.revision, Vec::new(), now).is_err());
}

#[test]
fn ambiguous_updates_cannot_target_the_same_assignment_twice() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(temp.path().join("assignments.json")).unwrap();
    let now = at("2026-11-27 13:40");
    use_preview(&mut store, SAMPLE, now);
    let first = SAMPLE.split("\n---").next().unwrap();
    let collision = format!("{first}\n{}", first.replace("Read chapter 3", "A separate reminder"));
    let preview = store.preview_reminders("Schoolwork Test", &collision).unwrap();
    let target = preview.rows[0].matches[0].id;
    let update = || ImportAction::Update { id: target };
    let choices = vec![ImportChoice { row: 1, action: update() }, ImportChoice { row: 2, action: update() }];
    assert!(store.import_reminders("Schoolwork Test", &collision, preview.revision, choices, now).is_err());
    assert_eq!(store.data.assignments[0].details.title, "Read chapter 3");
    let choices = serde_json::from_value(serde_json::json!([
        { "row": 1, "action": { "kind": "skip" } },
        { "row": 2, "action": { "kind": "update", "id": target } },
    ])).unwrap();
    store.import_reminders("Schoolwork Test", &collision, preview.revision, choices, now).unwrap();
    assert_eq!(store.data.assignments[0].details.title, "A separate reminder");
}
