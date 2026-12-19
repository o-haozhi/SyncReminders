use super::*;

fn at(date: &str, time: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y-%m-%d %H:%M").unwrap()
}

fn draft(title: &str, date: &str, time: Option<NaiveTime>) -> Draft {
    Draft {
        title: title.into(),
        course: "History".into(),
        due_date: Some(date.parse().unwrap()),
        due_time: time,
        reminders: ReminderChoice::Both,
    }
}

fn save_fixture(store: &mut Store, id: Option<Uuid>, details: Draft) -> Result<(), String> {
    store.save(id, details, at("2026-01-01", "00:00"))
}

#[test]
fn persists_assignments_in_deadline_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    save_fixture(&mut store, None, draft(" Untimed ", "2027-02-02", None)).unwrap();
    save_fixture(&mut store, None, draft("Morning", "2027-02-02", Some(clock(7, 30, 0)))).unwrap();
    save_fixture(&mut store, None, draft("Overdue", "2027-01-31", None)).unwrap();
    save_fixture(&mut store, None, draft("Due today", "2027-02-01", None)).unwrap();
    let snapshot = Store::open(path).unwrap().snapshot(at("2027-02-01", "10:30"));
    let row: Vec<_> = snapshot.assignments.iter().map(|item| (item.details.title.as_str(), item.status)).collect();
    assert_eq!(row, [
        ("Overdue", Status::Overdue),
        ("Due today", Status::Today),
        ("Morning", Status::Tomorrow),
        ("Untimed", Status::Tomorrow),
    ]);
}

#[test]
fn handles_reminder_boundaries_and_persistent_dismissals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    save_fixture(&mut store, None, draft("Early", "2027-02-02", Some(clock(7, 30, 0)))).unwrap();
    save_fixture(&mut store, None, draft("Untimed", "2027-02-02", None)).unwrap();
    assert!(!store.has_due(at("2027-02-01", "18:59")));
    let notices = store.snapshot(at("2027-02-01", "19:00")).notices;
    assert_eq!(notices.len(), 2);
    assert!(notices.iter().all(|notice| notice.token.slots == [Slot::DayBefore]));
    let tokens: Vec<_> = notices.into_iter().map(|notice| notice.token).collect();
    store.dismiss(&tokens, at("2027-02-01", "19:00")).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    assert!(!store.has_due(at("2027-02-02", "07:29")));
    let early = store.snapshot(at("2027-02-02", "07:30")).notices;
    assert_eq!(early.len(), 1);
    assert_eq!(early[0].token.slots, [Slot::DueDay]);
    assert_eq!(store.snapshot(at("2027-02-02", "08:00")).notices.len(), 2);
    store.set_submitted(early[0].token.id, true).unwrap();
    let later = store.snapshot(at("2027-02-02", "08:01"));
    assert_eq!(later.assignments[0].status, Status::Submitted);
    assert_eq!(later.notices.len(), 1);
    store.set_submitted(early[0].token.id, false).unwrap();
    assert_eq!(store.snapshot(at("2027-02-02", "08:01")).notices.len(), 2);
}

#[test]
fn moving_deadlines_rearms_reminders_and_ignores_stale_dismissal() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("assignments.json")).unwrap();
    save_fixture(&mut store, None, draft("Paper", "2027-02-01", None)).unwrap();
    let old_time = at("2027-02-01", "10:00");
    let old = store.snapshot(old_time).notices.remove(0).token;
    assert_eq!(old.slots, [Slot::DayBefore, Slot::DueDay]);
    store.dismiss(std::slice::from_ref(&old), old_time).unwrap();
    save_fixture(&mut store, Some(old.id), draft("Final paper", "2027-02-01", None)).unwrap();
    assert!(!store.has_due(old_time));
    save_fixture(&mut store, Some(old.id), draft("Final paper", "2027-02-02", None)).unwrap();
    let new_time = at("2027-02-03", "16:00");
    store.dismiss(&[old], new_time).unwrap();
    assert_eq!(store.snapshot(new_time).notices[0].token.slots, [Slot::DayBefore, Slot::DueDay]);
}

#[test]
fn invalid_input_or_failed_writes_preserve_current_state() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    assert!(save_fixture(&mut store, None, draft("", "2027-02-02", None)).is_err());
    fs::create_dir(&path).unwrap();
    assert!(save_fixture(&mut store, None, draft("Paper", "2027-02-02", None)).is_err());
    assert!(store.snapshot(at("2027-02-01", "18:00")).assignments.is_empty());
}

#[test]
fn rejects_invalid_saved_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    fs::write(&path, r#"{"version":8,"assignments":[]}"#).unwrap();
    assert!(Store::open(path.clone()).is_err());
    fs::write(&path, r#"{"version":1,"assignments":"invalid"}"#).unwrap();
    assert!(Store::open(path).is_err());
}

#[test]
fn snapshot_matches_the_frontend_contract() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("assignments.json")).unwrap();
    let mut paper = draft("Paper", "2027-02-02", Some(clock(7, 30, 0)));
    paper.reminders = ReminderChoice::DueDay;
    save_fixture(&mut store, None, paper).unwrap();
    assert!(!store.has_due(at("2027-02-01", "23:00")));
    let snapshot = store.snapshot(at("2027-02-02", "07:30"));
    let json = serde_json::to_value(snapshot).unwrap();
    assert_eq!(json["assignments"][0]["details"]["dueTime"], "07:30:00");
    assert_eq!(json["assignments"][0]["status"], "today");
    assert_eq!(json["notices"][0]["startup"], false);
    assert_eq!(json["notices"][0]["token"]["slots"][0], "dueDay");
    let token: ReminderToken = serde_json::from_value(json["notices"][0]["token"].clone()).unwrap();
    store.dismiss(&[token], at("2027-02-02", "07:30")).unwrap();
    assert!(!store.has_due(at("2027-02-03", "09:00")));
}

#[test]
fn startup_periods_follow_enabled_reminders_and_deadline_minutes() {
    let mut item = Assignment {
        id: Uuid::new_v4(),
        details: draft("Paper", "2027-02-02", Some(clock(10, 30, 0))),
        submitted: false,
        dismissed: [Slot::DayBefore, Slot::DueDay].into_iter().collect(),
        reminder_source: None,
        apple: None,
        extra: AssignmentExtra::default(),
        repeat: Default::default(),
    };
    assert!(!item.in_reminder_period(at("2027-02-01", "18:59")));
    assert!(item.in_reminder_period(at("2027-02-01", "19:00")));
    assert!(item.in_reminder_period(at("2027-02-01", "23:59")));
    assert!(!item.in_reminder_period(at("2027-02-02", "00:00")));
    assert!(!item.in_reminder_period(at("2027-02-02", "07:59")));
    assert!(item.in_reminder_period(at("2027-02-02", "08:00")));
    assert!(item.in_reminder_period(at("2027-02-02", "10:30") + chrono::Duration::seconds(59)));
    assert!(!item.in_reminder_period(at("2027-02-02", "10:31")));
    item.details.reminders = ReminderChoice::DayBefore;
    assert!(item.in_reminder_period(at("2027-02-01", "19:00")));
    assert!(!item.in_reminder_period(at("2027-02-02", "08:00")));
    item.details.reminders = ReminderChoice::DueDay;
    item.details.due_time = Some(clock(7, 30, 0));
    assert!(!item.in_reminder_period(at("2027-02-01", "19:00")));
    assert!(!item.in_reminder_period(at("2027-02-02", "07:29")));
    assert!(item.in_reminder_period(at("2027-02-02", "07:30") + chrono::Duration::seconds(30)));
    assert!(!item.in_reminder_period(at("2027-02-02", "07:31")));
    item.details.due_time = None;
    assert!(item.in_reminder_period(at("2027-02-02", "23:59")));
    assert!(!item.in_reminder_period(at("2027-02-03", "00:00")));
    item.submitted = true;
    assert!(!item.in_reminder_period(at("2027-02-02", "08:00")));
    item.submitted = false;
    item.details.reminders = ReminderChoice::None;
    assert!(!item.in_reminder_period(at("2027-02-02", "08:00")));
}

#[test]
fn launch_merges_each_assignment_once_and_preserves_future_reminders() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    save_fixture(&mut store, None, draft("Paper", "2027-02-02", None)).unwrap();
    let evening = at("2027-02-01", "19:00");
    store.check_on_launch(evening);
    let notices = store.snapshot(evening).notices;
    assert_eq!(notices.len(), 1);
    assert!(notices[0].startup);
    assert_eq!(notices[0].token.slots, [Slot::DayBefore]);
    store.dismiss(&[notices[0].token.clone()], evening).unwrap();
    assert!(!store.has_due(evening));

    let mut relaunched = Store::open(path).unwrap();
    relaunched.check_on_launch(evening);
    let notices = relaunched.snapshot(evening).notices;
    assert_eq!(notices.len(), 1);
    assert!(notices[0].startup);
    assert!(notices[0].token.slots.is_empty());
    relaunched.dismiss(&[notices[0].token.clone()], evening).unwrap();
    assert!(!relaunched.has_due(evening));
    let next_day = relaunched.snapshot(at("2027-02-02", "08:00")).notices;
    assert_eq!(next_day.len(), 1);
    assert!(!next_day[0].startup);
    assert_eq!(next_day[0].token.slots, [Slot::DueDay]);
}

#[test]
fn startup_notice_and_missed_catch_up_share_deadline_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("assignments.json")).unwrap();
    save_fixture(&mut store, None, draft("Current", "2027-02-02", None)).unwrap();
    save_fixture(&mut store, None, draft("Missed", "2027-02-01", None)).unwrap();
    let launch = at("2027-02-02", "09:00");
    store.check_on_launch(launch);
    let notices = store.snapshot(launch).notices;
    assert_eq!(notices.iter().map(|notice| notice.title.as_str()).collect::<Vec<_>>(), ["Missed", "Current"]);
    assert!(notices[0].startup);
    assert_eq!(notices[0].token.slots, [Slot::DayBefore, Slot::DueDay]);
    assert!(notices[1].startup);
    let id = notices[1].token.id;
    store.set_submitted(id, true).unwrap();
    assert_eq!(store.snapshot(launch).notices.len(), 1);
    store.set_submitted(id, false).unwrap();
    assert!(!store.snapshot(launch).notices[1].startup);
}

#[test]
fn overdue_launch_alerts_return_after_dismissal_and_respect_reminder_settings() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    for (title, reminders) in [
        ("Paper", ReminderChoice::DayBefore),
        ("Submitted", ReminderChoice::Both),
        ("No reminders", ReminderChoice::None),
    ] {
        let mut details = draft(title, "2027-02-01", None);
        details.reminders = reminders;
        save_fixture(&mut store, None, details).unwrap();
    }
    let submitted_id = store.data.assignments[1].id;
    store.set_submitted(submitted_id, true).unwrap();
    let launch = at("2027-02-03", "09:00");
    store.check_on_launch(launch);
    let first = store.snapshot(launch).notices;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].title, "Paper");
    assert_eq!(first[0].status, Status::Overdue);
    store.dismiss(&[first[0].token.clone()], launch).unwrap();
    assert!(!store.has_due(launch));

    let mut relaunched = Store::open(path).unwrap();
    relaunched.check_on_launch(launch);
    let second = relaunched.snapshot(launch).notices;
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].title, "Paper");
    assert!(second[0].startup);
    assert!(second[0].token.slots.is_empty());
}

#[test]
fn adding_a_task_skips_elapsed_reminders_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("assignments.json");
    let mut store = Store::open(path.clone()).unwrap();
    let evening = at("2027-02-01", "19:00");
    store.check_on_launch(evening);
    store.save(None, draft("Tomorrow's paper", "2027-02-02", None), evening).unwrap();
    assert!(!store.has_due(evening));
    assert!(!store.has_due(at("2027-02-02", "07:59")));

    let morning = at("2027-02-02", "08:00");
    let scheduled = store.snapshot(morning).notices;
    assert_eq!(scheduled.len(), 1);
    assert_eq!(scheduled[0].token.slots, [Slot::DueDay]);
    assert!(!scheduled[0].startup);
    store.dismiss(&[scheduled[0].token.clone()], morning).unwrap();

    store.save(None, draft("Today's paper", "2027-02-02", None), morning).unwrap();
    assert!(!store.has_due(at("2027-02-02", "08:01")));
    let mut reopened = Store::open(path).unwrap();
    assert!(!reopened.has_due(morning));
    reopened.check_on_launch(morning);
    let launch_notices = reopened.snapshot(morning).notices;
    assert_eq!(launch_notices.len(), 2);
    assert!(launch_notices.iter().all(|notice| notice.startup && notice.token.slots.is_empty()));
}

fn daily_series(store: &mut Store, first: &str) -> Uuid {
    let rule = RecurrenceRule { frequency: RecurrenceFrequency::Daily, interval: 1, end_date: None };
    let extra = AssignmentExtra { recurrence: Some(rule), ..Default::default() };
    store.save_with_extra(None, draft("Series", first, None), extra, local_now()).unwrap();
    store.data.assignments.last().unwrap().id
}

#[test]
fn undo_only_removes_an_untouched_direct_successor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let first = daily_series(&mut store, "2090-01-01");
    store.set_submitted(first, true).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    store.set_submitted(first, false).unwrap();
    assert_eq!(store.data.assignments.len(), 1);
    store.set_submitted(first, true).unwrap();
    let second = store.data.assignments[1].clone();
    let mut edited = second.extra.clone();
    edited.notes = "New work".into();
    store.save_with_extra(Some(second.id), second.details.clone(), edited, local_now()).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    assert!(store.set_submitted(first, false).is_err());
    assert_eq!(store.data.assignments[1].extra.notes, "New work");
    store.set_submitted(second.id, true).unwrap();
    assert!(store.set_submitted(first, false).is_err());
    let when = at("2090-01-03", "12:00");
    let token = store.snapshot(when).notices[0].token.clone();
    store.dismiss(&[token], when).unwrap();
    let mut store = Store::open(path).unwrap();
    assert!(store.set_submitted(second.id, false).is_err());
    assert_eq!(store.data.assignments.len(), 3);
}

#[test]
fn old_completion_never_removes_a_later_successor() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("store.json")).unwrap();
    let first = daily_series(&mut store, "2090-01-01");
    store.set_submitted(first, true).unwrap();
    let second = store.data.assignments[1].id;
    store.set_submitted(second, true).unwrap();
    assert!(store.set_submitted(first, false).is_err());
    assert_eq!(store.data.assignments.len(), 3);
    store.set_submitted(second, false).unwrap();
    assert_eq!(store.data.assignments.len(), 2);
    assert!(!store.data.assignments[1].submitted);
}

#[test]
fn early_alert_edits_merge_against_the_value_at_open() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = Store::open(dir.path().join("store.json")).unwrap();
    let now = local_now();
    let details = draft("Lab", "2090-01-01", None);
    let hours = |amount| Some(EarlyAlert { amount, unit: EarlyUnit::Hours });
    let extra = |early_alert| AssignmentExtra { early_alert, ..Default::default() };
    store.save_with_extra(None, details.clone(), extra(hours(1)), now).unwrap();
    let id = Some(store.data.assignments[0].id);
    let context = |original: Option<EarlyAlert>| Some(serde_json::from_value(serde_json::json!({
        "original": details, "originalEarlyAlert": original, "scope": "thisAndFuture"
    })).unwrap());

    store.save_edit(id, details.clone(), Some(extra(hours(2))), context(hours(1)), now).unwrap();
    assert_eq!(store.data.assignments[0].extra.early_alert, hours(2));
    store.save_edit(id, details.clone(), Some(extra(hours(1))), context(hours(1)), now).unwrap();
    assert_eq!(store.data.assignments[0].extra.early_alert, hours(2));
    let error = store.save_edit(id, details.clone(), Some(extra(None)), context(hours(1)), now).unwrap_err();
    assert!(error.contains("changed while you were editing"));
    assert_eq!(store.data.assignments[0].extra.early_alert, hours(2));
    store.save_edit(id, details.clone(), Some(extra(None)), context(hours(2)), now).unwrap();
    assert_eq!(store.data.assignments[0].extra.early_alert, None);

    let legacy: EditContext = serde_json::from_value(serde_json::json!({
        "original": details, "scope": "thisAndFuture"
    })).unwrap();
    assert_eq!(legacy.original_early_alert, None);
    store.save_edit(id, details, Some(extra(hours(3))), Some(legacy), now).unwrap();
    assert_eq!(store.data.assignments[0].extra.early_alert, hours(3));
}

#[test]
fn occurrence_override_restores_schedule_and_defaults_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let rule = RecurrenceRule { frequency: RecurrenceFrequency::Weekly, interval: 1, end_date: None };
    let extra = AssignmentExtra { recurrence: Some(rule), notes: "Regular".into(), ..Default::default() };
    let original = draft("Weekly", "2090-01-01", Some(clock(10, 0, 0)));
    store.save_with_extra(None, original.clone(), extra.clone(), local_now()).unwrap();
    let first = store.data.assignments[0].id;
    let mut single = extra;
    single.notes = "This week".into();
    let changed = draft("Just once", "2090-01-03", Some(clock(9, 0, 0)));
    let context = EditContext { field_edits: None, original, original_early_alert: Some(None), scope: EditScope::ThisOccurrence };
    store.save_edit(Some(first), changed, Some(single), Some(context), local_now()).unwrap();
    let mut store = Store::open(path).unwrap();
    store.set_submitted(first, true).unwrap();
    let successor = &store.data.assignments[1];
    assert_eq!(successor.details, draft("Weekly", "2090-01-08", Some(clock(10, 0, 0))));
    assert_eq!(successor.extra.notes, "Regular");
    let second = successor.id;
    let context = EditContext { field_edits: None, original: successor.details.clone(), original_early_alert: Some(None), scope: EditScope::ThisAndFuture };
    let changed = draft("New schedule", "2090-01-09", None);
    store.save_edit(Some(second), changed, None, Some(context), local_now()).unwrap();
    store.set_submitted(second, true).unwrap();
    assert_eq!(store.data.assignments[2].details, draft("New schedule", "2090-01-16", None));
    assert_eq!(store.data.assignments[0].details.title, "Just once");
}

#[test]
fn maximum_date_ends_series_without_breaking_reload_or_undo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    save_fixture(&mut store, None, draft("Control", "2090-06-21", None)).unwrap();
    let id = daily_series(&mut store, "9999-12-31");
    store.set_submitted(id, true).unwrap();
    let mut store = Store::open(path).unwrap();
    assert_eq!(store.data.assignments.len(), 2);
    store.set_submitted(id, false).unwrap();
    assert!(!store.data.assignments[1].submitted);
}

#[test]
fn early_offset_changes_rearm_without_replaying_elapsed_alerts_or_stale_dismissals() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let mut task = draft("Lab", "2030-06-21", Some(clock(13, 0, 0)));
    task.reminders = ReminderChoice::None;
    let early = |amount| AssignmentExtra {
        early_alert: Some(EarlyAlert { amount, unit: EarlyUnit::Hours }),
        ..Default::default()
    };
    let morning = at("2030-06-21", "10:00");
    let noon = at("2030-06-21", "12:00");
    store.save_with_extra(None, task.clone(), early(4), at("2030-06-20", "10:00")).unwrap();
    let token = store.snapshot(morning).notices.remove(0).token;
    let id = token.id;
    store.dismiss(std::slice::from_ref(&token), morning).unwrap();
    store.save_with_extra(Some(id), task.clone(), early(1), morning).unwrap();
    let mut store = Store::open(path).unwrap();
    assert!(!store.has_due(morning));
    store.dismiss(&[token], noon).unwrap();
    assert_eq!(store.snapshot(noon).notices[0].token.slots, [Slot::Early]);
    store.save_with_extra(Some(id), task.clone(), early(5), noon).unwrap();
    assert!(!store.has_due(noon));
    store.save(None, task.clone(), morning).unwrap();
    let second = store.data.assignments[1].id;
    store.save_with_extra(Some(second), task, early(4), morning).unwrap();
    assert!(!store.has_due(morning));
    store.check_on_launch(noon);
    assert!(!store.has_due(noon));
}

#[test]
fn coincident_alerts_keep_separate_acknowledgments_after_an_offset_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let mut store = Store::open(path.clone()).unwrap();
    let mut task = draft("Coincident", "2030-06-21", Some(clock(13, 0, 0)));
    task.reminders = ReminderChoice::DueDay;
    let early = |amount| AssignmentExtra {
        early_alert: Some(EarlyAlert { amount, unit: EarlyUnit::Hours }),
        ..Default::default()
    };
    let eight = at("2030-06-21", "08:00");
    let noon = at("2030-06-21", "12:00");
    store.save_with_extra(None, task.clone(), early(5), at("2030-06-20", "10:00")).unwrap();
    let token = store.snapshot(eight).notices.remove(0).token;
    assert_eq!(token.slots, [Slot::DueDay, Slot::Early]);
    store.save_with_extra(Some(token.id), task, early(1), eight).unwrap();
    store.dismiss(&[token], noon).unwrap();
    let mut store = Store::open(path).unwrap();
    let remaining = store.snapshot(noon).notices.remove(0).token;
    assert_eq!(remaining.slots, [Slot::Early]);
    store.dismiss(&[remaining], noon).unwrap();
    assert!(!store.has_due(noon));
}
