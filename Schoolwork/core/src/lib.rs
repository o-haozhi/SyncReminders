#![forbid(unsafe_code)]

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use uuid::Uuid;

mod recurrence;
use recurrence::RepeatState;
mod reminders_import;
pub use reminders_import::{ImportChoice, ImportPreview};
mod sync;
pub use sync::{RemoteAction, ReminderAction, ReminderCreate, CreationView, ConflictChoice, MissingChoice, OperationOutcome, AppleDetails, LinkCandidate, LinkPreview, SyncBatch, SyncItem, SyncReceipt, SyncStatus};
mod organizer;
pub use organizer::{
    AssignmentExtra, EarlyAlert, EarlyUnit, EditScope, OrganizationGroup, OrganizationList, OrganizationSection,
    OrganizeAction, OrganizerView, Priority, RecurrenceFrequency, RecurrenceRule, Subtask,
};

const STORE_VERSION: u8 = 3;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ReminderChoice {
    None,
    DayBefore,
    DueDay,
    Both,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Slot {
    DayBefore,
    DueDay,
    Early,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Draft {
    pub title: String,
    pub course: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<NaiveTime>,
    pub reminders: ReminderChoice,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditContext {
    #[serde(default, rename = "fieldEdits")]
    field_edits: Option<FieldEdits>,
    original: Draft,
    #[serde(default, rename = "originalEarlyAlert", deserialize_with = "original_early_alert")]
    original_early_alert: Option<Option<EarlyAlert>>,
    scope: EditScope,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FieldEdits {
    source_id: Uuid,
    notes: Option<StringEdit>,
    priority: Option<StringEdit>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StringEdit {
    original: String,
    value: String,
}

impl StringEdit {
    fn apply(
        &self, current: &mut String, baseline: &mut Option<String>,
        pending: &mut Option<sync::PendingField<String>>, issued: bool, conflict: bool,
    ) -> Result<(), String> {
        if conflict || self.original != *current {
            return Err("Review the latest iPhone field before editing it.".into());
        }
        if self.value != *current {
            let agreed = baseline.get_or_insert_with(|| current.clone());
            *pending = (issued || self.value != *agreed).then(|| sync::PendingField {
                op_id: Uuid::new_v4(), value: self.value.clone(),
            });
            if pending.is_none() { *baseline = None; }
            current.clone_from(&self.value);
        }
        Ok(())
    }
}

// Older editors omit the baseline. Explicit null means the editor opened with no alert.
fn original_early_alert<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Option<EarlyAlert>>, D::Error> {
    Option::<EarlyAlert>::deserialize(deserializer).map(Some)
}

// Preserve concurrent changes to untouched fields, treating date and time as one value.
fn merge_field<T: PartialEq + Clone>(original: &T, current: &T, edited: &mut T) -> Result<(), String> {
    if edited == original {
        edited.clone_from(current);
    } else if current != original && current != edited {
        return Err("This field changed while you were editing. Reopen the reminder to review the latest value.".into());
    }
    Ok(())
}

impl Draft {
    fn merge_edit(&mut self, original: &Self, current: &Self) -> Result<(), String> {
        merge_field(&original.title, &current.title, &mut self.title)?;
        merge_field(&original.course, &current.course, &mut self.course)?;
        merge_field(&original.reminders, &current.reminders, &mut self.reminders)?;
        let mut date = (self.due_date, self.due_time);
        merge_field(&(original.due_date, original.due_time), &(current.due_date, current.due_time), &mut date)?;
        (self.due_date, self.due_time) = date;
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.title.trim().is_empty() || self.title.chars().count() > 160 {
            return Err("Enter an assignment title of 1 to 160 characters.".into());
        }
        if self.course.chars().count() > 100 {
            return Err("Enter a class name of 0 to 100 characters.".into());
        }
        if self.due_date.is_some_and(|date| !(1900..=9999).contains(&date.year())) {
            return Err("Enter a due date from 1900 through 9999.".into());
        }
        if self.due_date.is_none() && self.due_time.is_some() {
            return Err("A due time needs a due date.".into());
        }
        if self.due_time.is_some_and(|time| time.second() != 0 || time.nanosecond() != 0) {
            return Err("Enter a due time in hours and minutes.".into());
        }
        Ok(())
    }

    fn deadline(&self) -> Option<NaiveDateTime> {
        self.due_date.map(|date| date.and_time(self.due_time.unwrap_or(clock(23, 59, 59))))
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Assignment {
    id: Uuid,
    details: Draft,
    submitted: bool,
    dismissed: HashSet<Slot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reminder_source: Option<reminders_import::ReminderSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    apple: Option<sync::AppleSource>,
    #[serde(default)]
    extra: AssignmentExtra,
    #[serde(default, skip_serializing_if = "RepeatState::is_empty")]
    repeat: RepeatState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Overdue,
    Today,
    Tomorrow,
    Upcoming,
    Undated,
    Submitted,
}

impl Assignment {
    fn ensure_not_revoked(&self, sources: &[sync::SyncSourceState]) -> Result<(), String> {
        if self.apple.as_ref().is_some_and(|a| a.action.is_some()) {
            return Err("Resolve the pending iPhone action first.".into());
        }
        if self.apple.as_ref().is_some_and(|apple| sources.iter()
            .any(|s| s.status.source_id == apple.source_id && s.revoked))
        {
            return Err("This iPhone list was revoked. Pair and sync it again before making changes.".into());
        }
        Ok(())
    }

    fn apple_view(&self, sources: &[sync::SyncSourceState]) -> Option<sync::AppleDetails> {
        let source = self.apple.as_ref()?;
        let mut details = source.details.clone();
        let list = sources.iter().find(|s| s.status.source_id == source.source_id);
        details.revoked = list.is_some_and(|s| s.revoked);
        details.suspended = list.is_none();
        let is_two_way = list.is_some_and(|s| !s.revoked && s.two_way && s.calendar_id.is_some());
        let editable = source.action.is_none() && is_two_way && source.external_id.is_some() && !details.recurring && details.missing_review.is_none();
        details.source_id = Some(source.source_id);
        details.editable = editable;
        details.field_editable = editable && list.is_some_and(|s| s.field_capable);
        let mut pending_fields = Vec::new();
        if let Some(ref p) = source.pending {
            if p.notes.is_some() { pending_fields.push("notes".to_owned()); }
            if p.priority.is_some() { pending_fields.push("priority".to_owned()); }
            if p.title.is_some() { pending_fields.push("title".to_owned()); }
            if p.deadline.is_some() { pending_fields.push("deadline".to_owned()); }
            if p.completed.is_some() { pending_fields.push("completed".to_owned()); }
        }
        details.pending_fields = pending_fields;
        Some(details)
    }

    fn status(&self, now: NaiveDateTime) -> Status {
        if self.submitted { return Status::Submitted; }
        let Some(deadline) = self.details.deadline() else { return Status::Undated; };
        if now.with_nanosecond(0).expect("valid precision") > deadline {
            Status::Overdue
        } else if deadline.date() == now.date() {
            Status::Today
        } else if now.date().succ_opt() == Some(deadline.date()) {
            Status::Tomorrow
        } else {
            Status::Upcoming
        }
    }

    fn schedule(&self) -> Vec<(Slot, NaiveDateTime)> {
        let Some(deadline) = self.details.deadline() else { return Vec::new(); };
        let date = deadline.date();
        let mut slots = Vec::new();
        if let Some(pred) = date.pred_opt() {
            slots.push((Slot::DayBefore, pred.and_time(clock(19, 0, 0))));
        }
        let due_day = deadline.min(date.and_time(clock(8, 0, 0)));
        slots.push((Slot::DueDay, due_day));
        if let Some(early) = self.extra.early_alert {
            if let Some(trigger) = early_trigger(date, self.details.due_time, early) {
                slots.push((Slot::Early, trigger));
            }
        }
        slots
    }

    fn enabled(&self, slot: Slot) -> bool {
        if self.submitted { return false; }
        match slot {
            Slot::DayBefore => matches!(self.details.reminders, ReminderChoice::Both | ReminderChoice::DayBefore),
            Slot::DueDay => matches!(self.details.reminders, ReminderChoice::Both | ReminderChoice::DueDay),
            Slot::Early => self.extra.early_alert.is_some(),
        }
    }

    fn due(&self, now: NaiveDateTime) -> Vec<Slot> {
        self.schedule().into_iter().filter_map(|(slot, scheduled)| {
            (self.enabled(slot) && !self.dismissed.contains(&slot) && now >= scheduled).then_some(slot)
        }).collect()
    }

    fn skip_elapsed_reminders(&mut self, now: NaiveDateTime) {
        let elapsed = self.due(now);
        self.dismissed.extend(elapsed);
    }

    fn reschedule_early(&mut self, now: NaiveDateTime) {
        self.dismissed.remove(&Slot::Early);
        if let (Some(date), Some(early)) = (self.details.due_date, self.extra.early_alert) {
            if early_trigger(date, self.details.due_time, early).is_some_and(|trigger| trigger <= now) {
                self.dismissed.insert(Slot::Early);
            }
        }
    }

    fn in_reminder_period(&self, now: NaiveDateTime) -> bool {
        let minute = now.date().and_time(clock(now.hour(), now.minute(), 0));
        let deadline = self.details.deadline();
        self.schedule().into_iter().any(|(slot, start)| {
            self.enabled(slot) && minute >= start && match slot {
                Slot::DayBefore => minute.date() == start.date(),
                Slot::DueDay => deadline.is_some_and(|dl| minute <= dl),
                // Early alerts use their unacknowledged slot for catch-up. A
                // restart must not replay a dismissed or quietly added offset.
                Slot::Early => false,
            }
        })
    }
}

fn early_trigger(date: NaiveDate, time: Option<NaiveTime>, early: EarlyAlert) -> Option<NaiveDateTime> {
    match time {
        Some(t) => {
            let deadline = date.and_time(t);
            match early.unit {
                EarlyUnit::Minutes => deadline.checked_sub_signed(chrono::Duration::minutes(early.amount as i64)),
                EarlyUnit::Hours => deadline.checked_sub_signed(chrono::Duration::hours(early.amount as i64)),
                EarlyUnit::Days => {
                    let prev = date.checked_sub_signed(chrono::Duration::days(early.amount as i64))?;
                    Some(prev.and_time(t))
                }
            }
        }
        None => {
            let reference = date.and_time(clock(8, 0, 0));
            match early.unit {
                EarlyUnit::Minutes => reference.checked_sub_signed(chrono::Duration::minutes(early.amount as i64)),
                EarlyUnit::Hours => reference.checked_sub_signed(chrono::Duration::hours(early.amount as i64)),
                EarlyUnit::Days => {
                    let prev = date.checked_sub_signed(chrono::Duration::days(early.amount as i64))?;
                    Some(prev.and_time(clock(8, 0, 0)))
                }
            }
        }
    }
}

fn clock(hours: u32, minutes: u32, seconds: u32) -> NaiveTime {
    NaiveTime::from_hms_opt(hours, minutes, seconds).expect("valid clock time")
}

pub fn local_now() -> NaiveDateTime {
    Local::now().naive_local()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignmentView {
    pub action_eligible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_action: Option<sync::RemoteAction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    creation: Option<CreationView>,
    created_on_pc: bool,
    id: Uuid,
    details: Draft,
    status: Status,
    apple: Option<AppleDetails>,
    extra: AssignmentExtra,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ReminderToken {
    id: Uuid,
    due_date: NaiveDate,
    due_time: Option<NaiveTime>,
    slots: Vec<Slot>,
    #[serde(default)]
    early_alert: Option<EarlyAlert>,
}

#[derive(Serialize)]
pub struct Notice {
    pub token: ReminderToken,
    startup: bool,
    title: String,
    course: String,
    status: Status,
}

#[derive(Serialize)]
pub struct Snapshot {
    #[serde(rename = "actionRevision")]
    pub action_revision: Uuid,
    #[serde(rename = "actionListIds")]
    pub action_list_ids: Vec<Uuid>,
    #[serde(rename = "createListIds")]
    pub create_list_ids: Vec<Uuid>,
    today: NaiveDate,
    assignments: Vec<AssignmentView>,
    pub notices: Vec<Notice>,
    pub organizer: OrganizerView,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Data {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    creations: Vec<sync::creation::Creation>,
    version: u8,
    assignments: Vec<Assignment>,
    #[serde(default)]
    sync_sources: Vec<sync::SyncSourceState>,
    #[serde(default)]
    organizer: OrganizerView,
}

pub struct Store {
    path: PathBuf,
    data: Data,
    active_pairings: HashSet<Uuid>,
    pairing_error: Option<String>,
    startup_pending: HashSet<Uuid>,
    link_reviews: std::collections::HashMap<Uuid, sync::LinkReview>,
    revision: Uuid,
}

impl Store {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let data: Data = match File::open(&path) {
            Ok(file) => serde_json::from_reader(io::BufReader::new(file)).map_err(|error| error.to_string())?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Data {
                creations: Vec::new(), version: STORE_VERSION, assignments: Vec::new(), sync_sources: Vec::new(),
                organizer: OrganizerView::default(),
            },
            Err(error) => return Err(error.to_string()),
        };
        Self::open_data(path, data)
    }

    pub fn open_or_migrate(path: PathBuf, legacy_path: Option<&Path>) -> Result<Self, String> {
        let Some(legacy_path) = legacy_path else { return Self::open(path); };
        match path.try_exists() {
            Ok(true) => return Self::open(path),
            Ok(false) => {}
            Err(error) => return Err(error.to_string()),
        }
        let file = File::open(legacy_path).map_err(|error| format!("Could not read the v2 data copy. {error}"))?;
        let mut data: Data = serde_json::from_reader(io::BufReader::new(file))
            .map_err(|error| format!("Could not read the v2 data copy. {error}"))?;
        if data.version != 1 || !data.sync_sources.is_empty()
            || data.organizer != OrganizerView::default()
            || data.assignments.iter().any(|item| {
                item.apple.is_some() || item.details.due_date.is_none()
                    || item.extra != AssignmentExtra::default()
            })
        {
            return Err("The selected file is not a Schoolwork 2 assignment store.".into());
        }
        data.version = STORE_VERSION;
        let store = Self::open_data(path, data)?;
        store.temp_data(&store.data)
            .and_then(|file| file.persist_noclobber(&store.path).map_err(Into::into))
            .map_err(|error| format!("Could not create the v3 assignment store. {error}"))?;
        Ok(store)
    }

    fn open_data(path: PathBuf, mut data: Data) -> Result<Self, String> {
        if data.version == 2 && data.organizer == OrganizerView::default()
            && data.assignments.iter().all(|item| item.extra == AssignmentExtra::default())
        {
            for source in &data.sync_sources {
                data.organizer.apply_apple_list(source.status.source_id, &source.status.list_name)?;
            }
            data.version = STORE_VERSION;
        }
        if data.version != STORE_VERSION {
            return Err("Unsupported assignment data version.".into());
        }
        sync::validate_store(&data)?;
        organizer::validate_store(&data)?;
        let mut ids = HashSet::new();
        for item in &data.assignments {
            item.details.validate()?;
            item.repeat.validate(&data.organizer)?;
            if !ids.insert(item.id) {
                return Err("Duplicate assignment ID in saved data.".into());
            }
        }
        Ok(Self { path, data, active_pairings: HashSet::new(), pairing_error: None, startup_pending: HashSet::new(),
            link_reviews: Default::default(), revision: Uuid::new_v4() })
    }

    pub fn check_on_launch(&mut self, now: NaiveDateTime) {
        self.startup_pending = self.data.assignments.iter()
            .filter(|item| !item.alerts_paused())
            .filter(|item| {
                item.in_reminder_period(now)
                    || (item.details.reminders != ReminderChoice::None && item.status(now) == Status::Overdue)
            })
            .map(|item| item.id)
            .collect();
    }

    pub fn snapshot(&self, now: NaiveDateTime) -> Snapshot {
        let mut ordered: Vec<_> = self.data.assignments.iter().collect();
        ordered.sort_by_key(|item| (item.details.due_date.is_none(), item.details.deadline(), item.details.title.to_lowercase(), item.id));
        let notices = ordered.iter().filter_map(|item| {
            if item.alerts_paused() { return None; }
            let slots = item.due(now);
            let startup = self.startup_pending.contains(&item.id);
            if slots.is_empty() && !startup {
                return None;
            }
            Some(Notice {
                token: ReminderToken { id: item.id, due_date: item.details.due_date?, due_time: item.details.due_time, slots, early_alert: item.extra.early_alert },
                startup,
                title: item.details.title.clone(),
                course: item.details.course.clone(),
                status: item.status(now),
            })
        }).collect();
        let actions = self.action_index();
        let creations = self.creation_index();
        let assignments = ordered.into_iter().map(|item| {
            let apple = item.apple_view(if self.pairing_error.is_none() { &self.data.sync_sources } else { &[] });
            let (creation, created_on_pc, extra) = self.creation_view(item, creations.get(&item.id).copied());
            AssignmentView {
                action_eligible: actions.eligible.contains(&item.id),
                remote_action: item.apple.as_ref().and_then(|a| a.action.as_ref().map(|op| op.view.clone())),
                creation, created_on_pc,
                id: item.id, details: item.details.clone(), status: item.status(now),
                apple,
                extra,
            }
        }).collect();
        Snapshot { action_revision: self.revision, action_list_ids: actions.lists, create_list_ids: self.create_list_ids(), today: now.date(), assignments, notices, organizer: self.data.organizer.clone() }
    }

    pub fn has_due(&self, now: NaiveDateTime) -> bool {
        !self.startup_pending.is_empty() || self.data.assignments.iter().any(|item| !item.alerts_paused() && !item.due(now).is_empty())
    }

    pub fn save(&mut self, id: Option<Uuid>, details: Draft, now: NaiveDateTime) -> Result<(), String> {
        self.save_edit(id, details, None, None, now)
    }

    pub fn save_with_extra(
        &mut self, id: Option<Uuid>, details: Draft, extra: AssignmentExtra, now: NaiveDateTime,
    ) -> Result<(), String> {
        self.save_edit(id, details, Some(extra), None, now)
    }

    pub fn save_edit(
        &mut self, id: Option<Uuid>, mut details: Draft, mut extra: Option<AssignmentExtra>,
        context: Option<EditContext>, now: NaiveDateTime,
    ) -> Result<(), String> {
        let fields = context.as_ref().and_then(|c| c.field_edits.as_ref());
        if fields.is_some() && id.is_none() { return Err("Choose an existing iPhone reminder.".into()); }
        if let Some(extra) = &mut extra { extra.trim_values(); }
        details.title = details.title.trim().to_owned();
        details.course = details.course.trim().to_owned();
        details.validate()?;
        let mut next = self.data.clone();
        if let Some(id) = id {
            if let Some(extra) = &mut extra { next.normalize_creation_extra(id, extra)?; }
            let item = next.assignments.iter_mut().find(|item| item.id == id)
                .ok_or("That assignment could not be found.")?;
            if item.apple.is_some() { self.require_pairings()?; }
            item.ensure_not_revoked(&next.sync_sources)?;
            if let Some(edits) = fields {
                if !item.apple_view(&next.sync_sources).is_some_and(|a| a.field_editable)
                    || !item.apple.as_ref().is_some_and(|a| a.source_id == edits.source_id)
                    || (edits.notes.is_none() && edits.priority.is_none())
                {
                    return Err("Reopen an eligible iPhone reminder to edit notes or priority.".into());
                }
                if edits.notes.as_ref().is_some_and(|e| e.value.len() > 32768 || e.value.contains('\0'))
                    || edits.priority.as_ref().is_some_and(|e| !sync::valid_priority(&e.value))
                {
                    return Err("Invalid reminder notes or priority.".into());
                }
            }
            let previous = item.clone();
            if let Some(context) = &context {
                details.merge_edit(&context.original, &item.details)?;
                if let (Some(original), Some(edited)) = (&context.original_early_alert, &mut extra) {
                    merge_field(original, &item.extra.early_alert, &mut edited.early_alert)?;
                }
            }
            if let Some(ref mut source) = item.apple {
                if source.details.missing_review.is_some() {
                    return Err("Review the missing iPhone reminder before editing.".into());
                }
                let title_changed = item.details.title != details.title;
                let deadline_changed = item.details.due_date != details.due_date || item.details.due_time != details.due_time;
                if (title_changed && source.details.conflicts.title.is_some())
                    || (deadline_changed && source.details.conflicts.deadline.is_some())
                {
                    return Err("Choose the PC or iPhone value on the reminder before editing this field.".into());
                }
                if title_changed || deadline_changed || fields.is_some() {
                    let is_two_way = next.sync_sources.iter().any(|s| s.status.source_id == source.source_id && s.two_way && s.calendar_id.is_some());
                    let has_ext_id = source.external_id.is_some();
                    let is_recurring = source.details.recurring;

                    if is_recurring {
                        return Err("Recurring Apple reminders are read-only on Windows.".into());
                    }
                    if !is_two_way || !has_ext_id {
                        return Err("Change this reminder's title or deadline on your iPhone.".into());
                    }

                    // Eligible: persist pending changes and track agreed baseline
                    let agreed = source.agreed.get_or_insert_with(|| sync::AgreedState {
                        notes: None, priority: None,
                        title: item.details.title.clone(),
                        due_date: item.details.due_date,
                        due_time: item.details.due_time,
                        completed: item.submitted,
                    });
                    let mut pending = source.pending.take().unwrap_or_default();

                    if let Some(edit) = fields.and_then(|e| e.notes.as_ref()) {
                        edit.apply(&mut source.details.notes, &mut agreed.notes, &mut pending.notes,
                            source.issued.as_ref().is_some_and(|p| p.notes.is_some()),
                            source.details.conflicts.notes.is_some())?;
                    }
                    if let Some(edit) = fields.and_then(|e| e.priority.as_ref()) {
                        edit.apply(&mut source.details.priority, &mut agreed.priority, &mut pending.priority,
                            source.issued.as_ref().is_some_and(|p| p.priority.is_some()),
                            source.details.conflicts.priority.is_some())?;
                    }
                    if title_changed {
                        if details.title == agreed.title
                        && source.issued.as_ref().is_none_or(|sent| sent.title.is_none()) {
                            pending.title = None;
                        } else {
                            pending.title = Some(sync::PendingField {
                                op_id: Uuid::new_v4(),
                                value: details.title.clone(),
                            });
                        }
                    }

                    if deadline_changed {
                        if (details.due_date, details.due_time) == (agreed.due_date, agreed.due_time)
                        && source.issued.as_ref().is_none_or(|sent| sent.deadline.is_none()) {
                            pending.deadline = None;
                        } else {
                            pending.deadline = Some(sync::PendingField {
                                op_id: Uuid::new_v4(),
                                value: (details.due_date, details.due_time),
                            });
                        }
                    }

                    source.pending = if pending == sync::PendingEdits::default() {
                        None
                    } else {
                        Some(pending)
                    };
                }
            }
            if let Some(extra) = extra {
                item.set_extra(extra, &next.organizer)?;
            }
            let deadline_changed = item.details.due_date != details.due_date || item.details.due_time != details.due_time;
            let reminder_changed = item.details.reminders != details.reminders;
            let early_changed = item.extra.early_alert != previous.extra.early_alert;
            if deadline_changed {
                item.dismissed.clear();
            }
            item.details = details;
            if early_changed || deadline_changed {
                item.reschedule_early(now);
            }
            item.track_arrival_edits(&previous);
            if item.apple.is_none() {
                let scope = context.map_or(EditScope::ThisAndFuture, |edit| edit.scope);
                item.update_series(&previous, scope)?;
                if previous.details != item.details || previous.extra != item.extra || previous.repeat != item.repeat {
                    next.protect_successor(id);
                }
            }
            self.commit(next)?;
            if deadline_changed || reminder_changed {
                self.startup_pending.remove(&id);
            }
        } else {
            let mut item = Assignment {
                id: Uuid::new_v4(), details, submitted: false, dismissed: HashSet::new(), reminder_source: None, apple: None,
                extra: AssignmentExtra::default(),
                repeat: Default::default(),
            };
            if let Some(extra) = extra {
                item.set_extra(extra, &next.organizer)?;
            }
            item.initialize_series()?;
            item.skip_elapsed_reminders(now);
            next.assignments.push(item);
            self.commit(next)?;
        }
        Ok(())
    }

    pub fn set_submitted(&mut self, id: Uuid, submitted: bool) -> Result<(), String> {
        let now = local_now();
        let mut next = self.data.clone();
        let item_idx = next.assignments.iter().position(|item| item.id == id)
            .ok_or("That assignment could not be found.")?;
        let item = &mut next.assignments[item_idx];
        item.ensure_not_revoked(&next.sync_sources)?;
        if item.submitted == submitted {
            return Ok(());
        }
        if let Some(ref mut source) = item.apple {
            if source.details.missing_review.is_some() {
                return Err("Review the missing iPhone reminder before changing completion.".into());
            }
            if source.details.conflicts.completed.is_some() {
                return Err("Resolve the completion conflict on the reminder first.".into());
            }
            self.require_pairings()?;
            let is_two_way = next.sync_sources.iter().any(|s| s.status.source_id == source.source_id && s.two_way && s.calendar_id.is_some());
            let has_ext_id = source.external_id.is_some();
            let is_recurring = source.details.recurring;

            if is_recurring {
                return Err("Recurring Apple reminders are read-only on Windows.".into());
            }
            if !is_two_way || !has_ext_id {
                return Err("Change this reminder's completion on your iPhone.".into());
            }

            let agreed = source.agreed.get_or_insert_with(|| sync::AgreedState {
                notes: None, priority: None,
                title: item.details.title.clone(),
                due_date: item.details.due_date,
                due_time: item.details.due_time,
                completed: item.submitted,
            });
            let mut pending = source.pending.take().unwrap_or_default();

            if submitted == agreed.completed
                && source.issued.as_ref().is_none_or(|sent| sent.completed.is_none())
            {
                pending.completed = None;
            } else {
                pending.completed = Some(sync::PendingField {
                    op_id: Uuid::new_v4(),
                    value: submitted,
                });
            }

            source.pending = if pending == sync::PendingEdits::default() {
                None
            } else {
                Some(pending)
            };
        }

        if submitted {
            item.submitted = true;
            let successor = item.advance_series(now);
            next.protect_successor(id);
            if let Some(successor) = successor {
                next.assignments.push(successor);
            }
            self.commit(next)?;
            self.startup_pending.remove(&id);
        } else {
            let removed = next.undo_completion(item_idx)?;
            self.commit(next)?;
            if let Some(removed) = removed {
                self.startup_pending.remove(&removed);
            }
        }
        Ok(())
    }

    pub fn delete(&mut self, id: Uuid) -> Result<(), String> {
        let mut next = self.data.clone();
        let index = next.assignments.iter().position(|item| item.id == id)
            .ok_or("That assignment could not be found.")?;
        if next.assignments[index].apple.is_some() { self.require_pairings()?; }
        next.assignments[index].ensure_not_revoked(&next.sync_sources)?;
        if next.assignments[index].apple.as_ref().is_some_and(|a| a.details.missing_review.is_some()) {
            return Err("Review the missing iPhone reminder before discarding its PC edits.".into());
        }
        next.protect_successor(id);
        next.cancel_creation(id)?;
        next.assignments.remove(index);
        next.cancel_arrivals_from(id);
        self.commit(next)?;
        self.startup_pending.remove(&id);
        Ok(())
    }

    pub fn dismiss(&mut self, tokens: &[ReminderToken], now: NaiveDateTime) -> Result<(), String> {
        let mut next = self.data.clone();
        let mut changed = false;
        let mut acknowledged = Vec::new();
        for token in tokens {
            let Some(item) = next.assignments.iter_mut().find(|item| item.id == token.id) else { continue };
            if item.details.due_date != Some(token.due_date) || item.details.due_time != token.due_time {
                continue;
            }
            let offset_matches = item.extra.early_alert == token.early_alert;
            if !offset_matches && token.slots.as_slice() == [Slot::Early] {
                continue;
            }
            acknowledged.push(item.id);
            for slot in item.due(now) {
                if token.slots.contains(&slot) && (slot != Slot::Early || offset_matches) {
                    changed |= item.dismissed.insert(slot);
                }
            }
        }
        for &id in &acknowledged {
            changed |= next.protect_successor(id);
        }
        if changed { self.commit(next)?; }
        for id in acknowledged {
            self.startup_pending.remove(&id);
        }
        Ok(())
    }

    fn commit(&mut self, next: Data) -> Result<(), String> {
        next.validate_creations()?;
        next.validate_actions()?;
        self.write(&next).map_err(|error| format!("Could not save assignments. {error}"))?;
        self.link_reviews.retain(|_, review| review.unchanged(&self.data, &next));
        self.data = next;
        self.revision = Uuid::new_v4();
        Ok(())
    }

    fn write(&self, next: &Data) -> io::Result<()> {
        self.temp_data(next)?.persist(&self.path)?;
        Ok(())
    }

    fn temp_data(&self, next: &Data) -> io::Result<NamedTempFile> {
        let folder = self.path.parent().filter(|path| !path.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
        fs::create_dir_all(folder)?;
        let mut file = NamedTempFile::new_in(folder)?;
        serde_json::to_writer_pretty(&mut file, next)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        Ok(file)
    }
}

fn find(data: &mut Data, id: Uuid) -> Result<&mut Assignment, String> {
    data.assignments.iter_mut().find(|item| item.id == id).ok_or_else(|| "That assignment could not be found.".into())
}

#[cfg(test)]
mod tests;
