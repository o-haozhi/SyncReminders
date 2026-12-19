use super::{find, Assignment, Draft, ReminderChoice, Store};
use chrono::{DateTime, FixedOffset, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const MAX_BYTES: usize = 1024 * 1024;
const MAX_ROWS: usize = 500;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ReminderSource {
    pub(super) list: String,
    pub(super) created_at: DateTime<Utc>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum ImportStatus {
    Add,
    Update,
    Unchanged,
    Review,
    Skip,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct MatchOption {
    id: Uuid,
    details: Draft,
    submitted: bool,
}

impl From<&Assignment> for MatchOption {
    fn from(item: &Assignment) -> Self {
        Self { id: item.id, details: item.details.clone(), submitted: item.submitted }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportRow {
    row: usize,
    title: String,
    details: Option<Draft>,
    submitted: Option<bool>,
    status: ImportStatus,
    issue: Option<String>,
    previous: Option<MatchOption>,
    matches: Vec<MatchOption>,
}

#[derive(Debug, Serialize)]
pub struct ImportPreview {
    revision: Uuid,
    rows: Vec<ImportRow>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImportChoice {
    row: usize,
    action: ImportAction,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "camelCase")]
enum ImportAction {
    Skip,
    Add,
    Update { id: Uuid },
}

#[derive(Debug)]
struct Imported {
    details: Draft,
    submitted: bool,
    created_at: DateTime<Utc>,
}

#[derive(Default)]
struct Record {
    fields: HashMap<&'static str, String>,
    error: Option<String>,
}

struct PlannedRow {
    preview: ImportRow,
    incoming: Option<Imported>,
    target: Option<Uuid>,
}

impl Store {
    pub fn preview_reminders(&self, list: &str, content: &str) -> Result<ImportPreview, String> {
        Ok(ImportPreview {
            revision: self.revision,
            rows: self.plan_import(list, content)?.into_iter().map(|row| row.preview).collect(),
        })
    }

    pub fn import_reminders(
        &mut self,
        list: &str,
        content: &str,
        revision: Uuid,
        choices: Vec<ImportChoice>,
        now: NaiveDateTime,
    ) -> Result<(), String> {
        if self.revision != revision {
            return Err("Assignments changed since this preview. Preview the export again.".into());
        }
        let plan = self.plan_import(list, content)?;
        let mut decisions = HashMap::new();
        for choice in choices {
            if decisions.insert(choice.row, choice.action).is_some() {
                return Err("Choose one action per reminder.".into());
            }
        }
        let mut next = self.data.clone();
        let mut updated = HashSet::new();
        let mut invalidate_startup = Vec::new();
        let mut changed = false;
        for PlannedRow { preview, incoming, target } in plan {
            let action = match preview.status {
                ImportStatus::Add => ImportAction::Add,
                ImportStatus::Update => ImportAction::Update { id: target.expect("matched assignment") },
                ImportStatus::Review => decisions.remove(&preview.row)
                    .ok_or_else(|| format!("Choose an action for reminder {}.", preview.row))?,
                ImportStatus::Skip | ImportStatus::Unchanged => continue,
            };
            if matches!(action, ImportAction::Skip) {
                continue;
            }
            let incoming = incoming.expect("validated reminder");
            match action {
                ImportAction::Add => {
                    let mut item = Assignment {
                        id: Uuid::new_v4(),
                        details: incoming.details,
                        submitted: incoming.submitted,
                        dismissed: HashSet::new(),
                        reminder_source: Some(ReminderSource {
                            list: list.trim().to_lowercase(),
                            created_at: incoming.created_at,
                        }),
                        apple: None,
                        extra: Default::default(),
                        repeat: Default::default(),
                    };
                    item.skip_elapsed_reminders(now);
                    next.assignments.push(item);
                    changed = true;
                }
                ImportAction::Update { id } => {
                    if Some(id) != target && !preview.matches.iter().any(|item| item.id == id) {
                        return Err("The selected assignment is outside this reminder's possible matches.".into());
                    }
                    if !updated.insert(id) {
                        return Err("Two reminders target the same assignment. Choose a different match or skip one.".into());
                    }
                    let item = find(&mut next, id)?;
                    if same_reminder(item, &incoming) {
                        continue;
                    }
                    let deadline_changed = item.details.deadline() != incoming.details.deadline();
                    let submitted_changed = item.submitted != incoming.submitted;
                    item.details.title = incoming.details.title;
                    item.details.due_date = incoming.details.due_date;
                    item.details.due_time = incoming.details.due_time;
                    item.submitted = incoming.submitted;
                    if deadline_changed {
                        item.dismissed.clear();
                    }
                    if deadline_changed || submitted_changed {
                        item.skip_elapsed_reminders(now);
                        invalidate_startup.push(id);
                    }
                    changed = true;
                }
                ImportAction::Skip => {}
            }
        }
        if !decisions.is_empty() {
            return Err("Review choices no longer match the preview. Preview the export again.".into());
        }
        if changed {
            self.commit(next)?;
            for id in invalidate_startup {
                self.startup_pending.remove(&id);
            }
        }
        Ok(())
    }

    fn plan_import(&self, list: &str, content: &str) -> Result<Vec<PlannedRow>, String> {
        let list = list.trim();
        if list.is_empty() || list.chars().count() > 100 {
            return Err("Enter the Apple Reminders list name using 1 to 100 characters.".into());
        }
        if self.is_paired_list(list) {
            return Err("This list is managed by iPhone Sync. Sync it from the iPhone to update its reminders.".into());
        }
        let records = parse_export(content)?;
        let list_key = list.to_lowercase();
        let mut existing = HashMap::<DateTime<Utc>, Vec<&Assignment>>::new();
        for item in &self.data.assignments {
            if let Some(source) = &item.reminder_source {
                if source.list == list_key {
                    existing.entry(source.created_at).or_default().push(item);
                }
            }
        }
        let mut counts = HashMap::new();
        for record in &records {
            if let Some(created_at) = record.created_at() {
                *counts.entry(created_at).or_insert(0) += 1;
            }
        }
        Ok(records.into_iter().enumerate().map(|(index, record)| {
            let mut preview = ImportRow {
                row: index + 1,
                title: record.fields.get("title").filter(|value| !value.is_empty())
                    .cloned().unwrap_or_else(|| format!("Reminder {}", index + 1)),
                details: None,
                submitted: None,
                status: ImportStatus::Skip,
                issue: None,
                previous: None,
                matches: Vec::new(),
            };
            let incoming = match record.validate(list) {
                Ok(incoming) => incoming,
                Err(issue) => {
                    preview.issue = Some(issue);
                    return PlannedRow { preview, incoming: None, target: None };
                }
            };
            preview.details = Some(incoming.details.clone());
            preview.submitted = Some(incoming.submitted);
            let matches = existing.get(&incoming.created_at).map(Vec::as_slice).unwrap_or_default();
            let mut target = None;
            if counts.get(&incoming.created_at).copied().unwrap_or_default() > 1 || matches.len() > 1 {
                preview.status = ImportStatus::Review;
                preview.issue = Some("More than one reminder or assignment has this creation timestamp.".into());
                preview.matches = matches.iter().copied().map(MatchOption::from).collect();
            } else if let [item] = matches {
                target = Some(item.id);
                if same_reminder(item, &incoming) {
                    preview.status = ImportStatus::Unchanged;
                } else {
                    preview.status = ImportStatus::Update;
                    preview.previous = Some(MatchOption::from(*item));
                }
            } else {
                preview.status = ImportStatus::Add;
            }
            PlannedRow { preview, incoming: Some(incoming), target }
        }).collect())
    }
}

fn same_reminder(item: &Assignment, incoming: &Imported) -> bool {
    item.details.title == incoming.details.title
        && item.details.due_date == incoming.details.due_date
        && item.details.due_time == incoming.details.due_time
        && item.submitted == incoming.submitted
}

fn parse_export(text: &str) -> Result<Vec<Record>, String> {
    if text.len() > MAX_BYTES {
        return Err("Choose a Shortcut text export of 1 MB or less.".into());
    }
    let mut records = Vec::new();
    let mut record: Option<Record> = None;
    let mut last_field = None;
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line == "---" {
            if let Some(old) = record.replace(Record::default()) {
                if !old.fields.is_empty() || old.error.is_some() {
                    records.push(old);
                }
            }
            last_field = None;
            continue;
        }
        let current = record.as_mut().ok_or("Use the Shortcut text export with --- before each reminder.")?;
        let field = line.split_once(':').and_then(|(name, value)| {
            let key = match name.trim() {
                "title" => "title",
                "due" => "due",
                "completed" => "completed",
                "identifier_or_created" => "identifier_or_created",
                "tag" | "tags" => "tag",
                _ => return None,
            };
            Some((key, value.trim()))
        });
        if let Some((key, value)) = field {
            if current.fields.insert(key, value.into()).is_some() {
                current.error.get_or_insert_with(|| format!("The {key} field appears more than once."));
            }
            last_field = Some(key);
        } else if last_field == Some("tag") {
            if let Some(tags) = current.fields.get_mut("tag") {
                tags.push(' ');
                tags.push_str(line);
            }
        } else {
            current.error.get_or_insert_with(|| "Each Shortcut block must contain one reminder with one value per field.".into());
        }
    }
    if let Some(old) = record {
        if !old.fields.is_empty() || old.error.is_some() {
            records.push(old);
        }
    }
    if records.is_empty() {
        return Err("The export contains no reminder blocks.".into());
    }
    if records.len() > MAX_ROWS {
        return Err(format!("Import up to {MAX_ROWS} reminders at a time."));
    }
    Ok(records)
}

impl Record {
    fn field(&self, key: &str) -> &str {
        self.fields.get(key).map(String::as_str).unwrap_or_default()
    }

    fn created_at(&self) -> Option<DateTime<Utc>> {
        let value = spaces(self.field("identifier_or_created"));
        let (date, zone) = value.rsplit_once(' ')?;
        let local = [
            "%d/%m/%y, %I:%M:%S%.f %p",
            "%d/%m/%Y, %I:%M:%S%.f %p",
        ].iter().find_map(|format| NaiveDateTime::parse_from_str(date, format).ok())?;
        local.and_local_timezone(export_zone(zone)?).single().map(|value| value.with_timezone(&Utc))
    }

    fn validate(&self, list: &str) -> Result<Imported, String> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        let raw_due = self.field("due");
        if raw_due.is_empty() {
            return Err("This reminder has no due date.".into());
        }
        let due = NaiveDateTime::parse_from_str(&spaces(raw_due), "%d %b %Y at %I:%M %p")
            .map_err(|_| "The due date could not be read. Use the Shortcut date format shown in the guide.")?;
        let midnight = self.field("tag").split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .any(|tag| tag.trim_start_matches('#').eq_ignore_ascii_case("schoolwork-midnight"));
        let due_time = (midnight || due.time() != NaiveTime::MIN).then_some(due.time());
        let submitted = match self.field("completed").to_ascii_lowercase().as_str() {
            "yes" | "true" => true,
            "no" | "false" => false,
            _ => return Err("The completion field must say Yes or No.".into()),
        };
        let created_at = self.created_at().ok_or("The creation timestamp needs seconds and a GMT offset.")?;
        let details = Draft {
            title: self.field("title").into(),
            course: list.into(),
            due_date: Some(due.date()),
            due_time,
            reminders: ReminderChoice::Both,
        };
        details.validate()?;
        Ok(Imported { details, submitted, created_at })
    }
}

fn spaces(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn export_zone(zone: &str) -> Option<FixedOffset> {
    let offset = zone.strip_prefix("GMT").or_else(|| zone.strip_prefix("UTC"))?;
    if offset.is_empty() {
        return FixedOffset::east_opt(0);
    }
    let sign = match offset.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits = &offset[1..];
    let (hours, minutes) = if let Some(pair) = digits.split_once(':') {
        pair
    } else if digits.len() == 4 && digits.is_ascii() {
        digits.split_at(2)
    } else {
        (digits, "0")
    };
    let hours = hours.parse::<u8>().ok()?;
    let minutes = minutes.parse::<u8>().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    FixedOffset::east_opt(sign * (i32::from(hours) * 3600 + i32::from(minutes) * 60))
}

#[cfg(test)]
mod tests;
