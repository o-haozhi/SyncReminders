#![forbid(unsafe_code)]

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use uuid::Uuid;

mod reminders_import;
pub use reminders_import::{ImportChoice, ImportPreview};
mod sync;
pub use sync::{AppleDetails, LinkCandidate, LinkPreview, SyncBatch, SyncItem, SyncReceipt, SyncStatus};
mod organizer;
pub use organizer::{
    AssignmentExtra, OrganizationGroup, OrganizationList, OrganizationSection, OrganizeAction, OrganizerView, Priority, Subtask,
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

impl Draft {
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

#[derive(Clone, Debug, Deserialize, Serialize)]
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

    fn schedule(&self) -> Option<[(Slot, NaiveDateTime); 2]> {
        let deadline = self.details.deadline()?;
        let date = deadline.date();
        let evening_before = date.pred_opt().expect("validated date").and_time(clock(19, 0, 0));
        let due_day = deadline.min(date.and_time(clock(8, 0, 0)));
        Some([(Slot::DayBefore, evening_before), (Slot::DueDay, due_day)])
    }

    fn enabled(&self, slot: Slot) -> bool {
        !self.submitted && matches!(
            (self.details.reminders, slot),
            (ReminderChoice::Both, _)
                | (ReminderChoice::DayBefore, Slot::DayBefore)
                | (ReminderChoice::DueDay, Slot::DueDay)
        )
    }

    fn due(&self, now: NaiveDateTime) -> Vec<Slot> {
        self.schedule().into_iter().flatten().filter_map(|(slot, scheduled)| {
            (self.enabled(slot) && !self.dismissed.contains(&slot) && now >= scheduled).then_some(slot)
        }).collect()
    }

    fn skip_elapsed_reminders(&mut self, now: NaiveDateTime) {
        let elapsed = self.due(now);
        self.dismissed.extend(elapsed);
    }

    fn in_reminder_period(&self, now: NaiveDateTime) -> bool {
        // Deadlines are entered to minute precision, including deadlines earlier than 8 a.m.
        let minute = now.date().and_time(clock(now.hour(), now.minute(), 0));
        self.schedule().into_iter().flatten().any(|(slot, start)| {
            self.enabled(slot) && minute >= start && match slot {
                Slot::DayBefore => minute.date() == start.date(),
                Slot::DueDay => self.details.deadline().is_some_and(|deadline| minute <= deadline),
            }
        })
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
    today: NaiveDate,
    assignments: Vec<AssignmentView>,
    pub notices: Vec<Notice>,
    pub organizer: OrganizerView,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Data {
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
    startup_pending: HashSet<Uuid>,
    revision: Uuid,
}

impl Store {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let data: Data = match File::open(&path) {
            Ok(file) => serde_json::from_reader(io::BufReader::new(file)).map_err(|error| error.to_string())?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Data {
                version: STORE_VERSION, assignments: Vec::new(), sync_sources: Vec::new(),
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
            if !ids.insert(item.id) {
                return Err("Duplicate assignment ID in saved data.".into());
            }
        }
        Ok(Self { path, data, startup_pending: HashSet::new(), revision: Uuid::new_v4() })
    }

    pub fn check_on_launch(&mut self, now: NaiveDateTime) {
        self.startup_pending = self.data.assignments.iter()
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
            let slots = item.due(now);
            let startup = self.startup_pending.contains(&item.id);
            if slots.is_empty() && !startup {
                return None;
            }
            Some(Notice {
                token: ReminderToken { id: item.id, due_date: item.details.due_date?, due_time: item.details.due_time, slots },
                startup,
                title: item.details.title.clone(),
                course: item.details.course.clone(),
                status: item.status(now),
            })
        }).collect();
        let assignments = ordered.into_iter().map(|item| AssignmentView {
            id: item.id, details: item.details.clone(), status: item.status(now),
            apple: item.apple.as_ref().map(|source| source.details.clone()),
            extra: item.visible_extra(),
        }).collect();
        Snapshot { today: now.date(), assignments, notices, organizer: self.data.organizer.clone() }
    }

    pub fn has_due(&self, now: NaiveDateTime) -> bool {
        !self.startup_pending.is_empty() || self.data.assignments.iter().any(|item| !item.due(now).is_empty())
    }

    pub fn save(&mut self, id: Option<Uuid>, details: Draft, now: NaiveDateTime) -> Result<(), String> {
        self.save_details(id, details, None, now)
    }

    pub fn save_with_extra(
        &mut self, id: Option<Uuid>, details: Draft, mut extra: AssignmentExtra, now: NaiveDateTime,
    ) -> Result<(), String> {
        extra.trim_values();
        self.save_details(id, details, Some(extra), now)
    }

    fn save_details(
        &mut self, id: Option<Uuid>, mut details: Draft, extra: Option<AssignmentExtra>, now: NaiveDateTime,
    ) -> Result<(), String> {
        details.title = details.title.trim().to_owned();
        details.course = details.course.trim().to_owned();
        details.validate()?;
        let mut next = self.data.clone();
        if let Some(id) = id {
            let item = next.assignments.iter_mut().find(|item| item.id == id)
                .ok_or("That assignment could not be found.")?;
            if item.apple.is_some() && (item.details.title != details.title
                || item.details.due_date != details.due_date || item.details.due_time != details.due_time)
            {
                return Err("Change this reminder's title or deadline on your iPhone.".into());
            }
            if let Some(extra) = extra {
                item.set_extra(extra, &next.organizer)?;
            }
            let deadline_changed = item.details.due_date != details.due_date || item.details.due_time != details.due_time;
            let reminder_changed = item.details.reminders != details.reminders;
            if deadline_changed {
                item.dismissed.clear();
            }
            item.details = details;
            self.commit(next)?;
            if deadline_changed || reminder_changed {
                self.startup_pending.remove(&id);
            }
        } else {
            let mut item = Assignment {
                id: Uuid::new_v4(), details, submitted: false, dismissed: HashSet::new(), reminder_source: None, apple: None,
                extra: AssignmentExtra::default(),
            };
            if let Some(extra) = extra {
                item.set_extra(extra, &next.organizer)?;
            }
            item.skip_elapsed_reminders(now);
            next.assignments.push(item);
            self.commit(next)?;
        }
        Ok(())
    }

    pub fn set_submitted(&mut self, id: Uuid, submitted: bool) -> Result<(), String> {
        let mut next = self.data.clone();
        let item = find(&mut next, id)?;
        if item.apple.is_some() && item.submitted != submitted {
            return Err("Change this reminder's completion on your iPhone.".into());
        }
        item.submitted = submitted;
        self.commit(next)?;
        if submitted {
            self.startup_pending.remove(&id);
        }
        Ok(())
    }

    pub fn delete(&mut self, id: Uuid) -> Result<(), String> {
        let mut next = self.data.clone();
        let index = next.assignments.iter().position(|item| item.id == id)
            .ok_or("That assignment could not be found.")?;
        next.assignments.remove(index);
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
            acknowledged.push(item.id);
            for slot in item.due(now) {
                if token.slots.contains(&slot) {
                    changed |= item.dismissed.insert(slot);
                }
            }
        }
        if changed { self.commit(next)?; }
        for id in acknowledged {
            self.startup_pending.remove(&id);
        }
        Ok(())
    }

    fn commit(&mut self, next: Data) -> Result<(), String> {
        self.write(&next).map_err(|error| format!("Could not save assignments. {error}"))?;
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
