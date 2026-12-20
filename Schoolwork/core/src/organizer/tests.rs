use super::*;
use crate::{Draft, ReminderChoice, SyncBatch, SyncItem, STORE_VERSION};
use chrono::{DateTime, NaiveDateTime};
use std::fs;

fn now() -> NaiveDateTime {
    NaiveDateTime::parse_from_str("2026-11-28 18:00", "%Y-%m-%d %H:%M").unwrap()
}

fn draft() -> Draft {
    Draft {
        title: "Read chapter".into(), course: "Research".into(), due_date: Some(now().date()),
        due_time: None, reminders: ReminderChoice::DayBefore,
    }
}

fn add_list(store: &mut Store, name: &str, group_id: Option<Uuid>) -> Uuid {
    store.organize(OrganizeAction::AddList { name: name.into(), group_id }).unwrap();
    store.data.organizer.lists.last().unwrap().id
}

fn add_section(store: &mut Store, list_id: Uuid, name: &str) -> Uuid {
    store.organize(OrganizeAction::AddSection { list_id, name: name.into() }).unwrap();
    store.data.organizer.lists.iter().find(|list| list.id == list_id).unwrap().sections.last().unwrap().id
}

fn add_group(store: &mut Store, name: &str) -> Uuid {
    store.organize(OrganizeAction::AddGroup { name: name.into() }).unwrap();
    store.data.organizer.groups.last().unwrap().id
}

fn batch(source_id: Uuid, sequence: u64) -> SyncBatch {
    SyncBatch {
        action_capable: false, action_versions: Default::default(), action_results: Default::default(),
        field_capable: false, create_capable: false, create_results: Default::default(),
        writeback: false,
        outcomes: None,
        source_id, list_name: "iPhone list".into(),
        calendar_id: None,
        two_way: false,
        delivery_id: format!("delivery-{sequence}"),
        sequence, digest: format!("{sequence:064x}"),
        items: vec![SyncItem {
            external_id: None,
            created_at: DateTime::from_timestamp(1_800_000_000, 0),
            title: "Source reminder".into(), due_date: None, due_time: None,
            completed: false, notes: "Apple notes".into(), flagged: true, priority: "high".into(),
            tags: vec!["Apple tag".into()], subtasks: vec!["Apple subtask".into()],
            recurring: false,
        }],
    }
}

#[test]
fn preserves_local_placement_and_metadata_when_reopening_or_editing_details() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("assignments-v3.json");
    let mut store = Store::open(path.clone()).unwrap();
    let group = add_group(&mut store, "Core classes");
    let first = add_list(&mut store, "Reading", Some(group));
    let second = add_list(&mut store, "Writing", Some(group));
    let first_section = add_section(&mut store, first, "Part I");
    let second_section = add_section(&mut store, second, "Part II");
    let local = AssignmentExtra {
        list_id: Some(first), section_id: Some(first_section), notes: "Reference notes\nNext line".into(),
        tags: vec![" exam ".into()], flagged: true, priority: Priority::High,
        links: vec!["https://example.org/sources?q=a%20b".into()],
        subtasks: vec![Subtask { title: "Highlight sources".into(), completed: true }],
        ..AssignmentExtra::default()
    };
    store.save_with_extra(None, draft(), local, now()).unwrap();
    let id = store.data.assignments[0].id;
    let mut store = Store::open(path.clone()).unwrap();
    let mut moved = store.data.assignments[0].extra.clone();
    moved.list_id = Some(second);
    moved.section_id = Some(second_section);
    store.save_with_extra(Some(id), draft(), moved.clone(), now()).unwrap();
    let mut details = draft();
    details.title = "Read the next chapter".into();
    store.save(Some(id), details.clone(), now()).unwrap();
    let store = Store::open(path).unwrap();
    let saved = &store.data.assignments[0];
    assert_eq!(saved.id, id);
    assert_eq!(saved.details, details);
    assert_eq!(saved.extra, moved);
    assert_eq!(saved.extra.tags, ["exam"]);
    assert_eq!(store.data.organizer.lists[1].sections[0].id, second_section);
}

#[test]
fn rejects_unsafe_links_and_invalid_placement_without_writing() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("assignments-v3.json");
    let mut store = Store::open(path.clone()).unwrap();
    let first = add_list(&mut store, "Reading", None);
    let second = add_list(&mut store, "Writing", None);
    let section = add_section(&mut store, second, "Introduction");
    let baseline = fs::read(&path).unwrap();
    let wrong_placement = AssignmentExtra {
        list_id: Some(first), section_id: Some(section), ..AssignmentExtra::default()
    };
    assert!(store.save_with_extra(None, draft(), wrong_placement, now()).is_err());
    for value in ["javascript:alert(1)", "file:///a", "http://", "https:///fake",
        "https://with spaces.org", "https://exa\\mple.org", "https://[broken"]
    {
        let invalid = AssignmentExtra { links: vec![value.into()], ..AssignmentExtra::default() };
        assert!(store.save_with_extra(None, draft(), invalid, now()).is_err(), "{value}");
    }
    assert_eq!(fs::read(&path).unwrap(), baseline);
    assert!(store.data.assignments.is_empty());
}

#[test]
fn group_pinning_and_reorder_follow_sidebar_buckets() {
    let temp = tempfile::tempdir().unwrap();
    let mut store = Store::open(temp.path().join("assignments-v3.json")).unwrap();
    let group = add_group(&mut store, "Group");
    let one = add_list(&mut store, "One", Some(group));
    let two = add_list(&mut store, "Two", None);
    let three = add_list(&mut store, "Three", Some(group));
    store.organize(OrganizeAction::MoveList { id: three, up: true }).unwrap();
    let order = |store: &Store| store.data.organizer.lists.iter().map(|list| list.id).collect::<Vec<_>>();
    assert_eq!(order(&store), [three, two, one]);
    store.organize(OrganizeAction::SetPinned { id: two, pinned: true }).unwrap();
    store.organize(OrganizeAction::SetPinned { id: one, pinned: true }).unwrap();
    store.organize(OrganizeAction::MoveList { id: one, up: true }).unwrap();
    assert_eq!(order(&store), [three, one, two]);
    store.organize(OrganizeAction::MoveList { id: three, up: false }).unwrap();
    assert_eq!(order(&store), [three, one, two]);
}

#[test]
fn upgrades_phase_three_data_and_preserves_paired_list_placement_on_sync() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("assignments-v3.json");
    let mut store = Store::open(path.clone()).unwrap();
    let source = Uuid::new_v4();
    let receipt = store.apply_sync(batch(source, 1), now()).unwrap();
    let assignment_id = store.data.assignments[0].id;
    let mut legacy = serde_json::to_value(&store.data).unwrap();
    legacy["version"] = 2.into();
    legacy.as_object_mut().unwrap().remove("organizer");
    legacy["assignments"][0].as_object_mut().unwrap().remove("extra");
    let before = serde_json::to_vec(&legacy).unwrap();
    fs::write(&path, &before).unwrap();
    let mut store = Store::open(path.clone()).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    let view = serde_json::to_value(store.snapshot(now())).unwrap();
    assert_eq!(view["organizer"]["lists"][0]["id"], source.to_string());
    assert_eq!(view["assignments"][0]["extra"]["listId"], source.to_string());
    assert_eq!(store.sync_status()[0].receipt, receipt);
    let group = add_group(&mut store, "Study");
    store.organize(OrganizeAction::SetListGroup { id: source, group_id: Some(group) }).unwrap();
    store.organize(OrganizeAction::SetPinned { id: source, pinned: true }).unwrap();
    assert!(store.organize(OrganizeAction::RenameList { id: source, name: "Local rename".into() }).is_err());
    let into_apple = AssignmentExtra { list_id: Some(source), ..AssignmentExtra::default() };
    assert!(store.save_with_extra(None, draft(), into_apple, now()).is_err());
    let mut next = batch(source, 2);
    next.list_name = "Apple rename".into();
    assert_eq!(store.apply_sync(next, now()).unwrap().updated, 1);
    let store = Store::open(path).unwrap();
    assert_eq!(store.data.version, STORE_VERSION);
    assert_eq!(store.data.assignments[0].id, assignment_id);
    assert_eq!(store.sync_sequence(source), 2);
    let list = &store.data.organizer.lists[0];
    assert!(list.apple && list.pinned);
    assert_eq!(list.group_id, Some(group));
    assert_eq!(list.name, "Apple rename");
}
