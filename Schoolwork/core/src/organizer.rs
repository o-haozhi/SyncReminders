use super::{Assignment, Data, Store};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Url;
use uuid::Uuid;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OrganizerView {
    pub groups: Vec<OrganizationGroup>,
    pub lists: Vec<OrganizationList>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationGroup {
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct OrganizationList {
    pub id: Uuid,
    pub name: String,
    pub group_id: Option<Uuid>,
    pub pinned: bool,
    pub apple: bool,
    pub sections: Vec<OrganizationSection>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OrganizationSection {
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RecurrenceFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RecurrenceRule {
    pub frequency: RecurrenceFrequency,
    pub interval: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<chrono::NaiveDate>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EarlyUnit {
    Minutes,
    Hours,
    Days,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EarlyAlert {
    pub amount: u32,
    pub unit: EarlyUnit,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EditScope {
    ThisOccurrence,
    ThisAndFuture,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AssignmentExtra {
    pub list_id: Option<Uuid>,
    pub section_id: Option<Uuid>,
    pub notes: String,
    pub tags: Vec<String>,
    pub flagged: bool,
    pub priority: Priority,
    pub links: Vec<String>,
    pub subtasks: Vec<Subtask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<RecurrenceRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub series_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_date: Option<chrono::NaiveDate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub early_alert: Option<EarlyAlert>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Priority {
    #[default]
    None,
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Subtask {
    pub title: String,
    pub completed: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OrganizeAction {
    AddGroup { name: String },
    RenameGroup { id: Uuid, name: String },
    AddList { name: String, group_id: Option<Uuid> },
    RenameList { id: Uuid, name: String },
    SetListGroup { id: Uuid, group_id: Option<Uuid> },
    SetPinned { id: Uuid, pinned: bool },
    MoveList { id: Uuid, up: bool },
    AddSection { list_id: Uuid, name: String },
    RenameSection { list_id: Uuid, id: Uuid, name: String },
}

impl AssignmentExtra {
    pub(super) fn trim_values(&mut self) {
        for value in self.tags.iter_mut().chain(&mut self.links) {
            *value = value.trim().to_owned();
        }
        for subtask in &mut self.subtasks {
            subtask.title = subtask.title.trim().to_owned();
        }
    }

    pub(super) fn validate(&self, organization: &OrganizerView, previous: &Self) -> Result<(), String> {
        match (self.list_id, self.section_id) {
            (None, Some(_)) => return Err("Select a list for the section.".into()),
            (Some(id), section) => {
                let list = organization.lists.iter().find(|list| list.id == id)
                    .ok_or("The selected list no longer exists.")?;
                if list.apple {
                    return Err("Move the reminder to the iPhone list from Apple Reminders.".into());
                }
                if section.is_some_and(|id| !list.sections.iter().any(|section| section.id == id)) {
                    return Err("Select a section in the selected list.".into());
                }
            }
            (None, None) => {}
        }
        if self.notes.len() > 32 * 1024 || (self.notes.contains('\0') && self.notes != previous.notes) {
            return Err("Enter notes of up to 32 KB.".into());
        }
        if self.tags.len() > 128 || self.tags.iter().any(|tag| {
            !valid_name(tag, 100) && !(crate::sync::valid_text(tag, 512) && previous.tags.contains(tag))
        }) {
            return Err("Add up to 128 tags of 1 to 100 characters each.".into());
        }
        if self.links.len() > 32 || self.links.iter().any(|link| !valid_link(link)) {
            return Err("Add up to 32 valid HTTP or HTTPS links.".into());
        }
        if self.subtasks.len() > 256 || self.subtasks.iter().any(|subtask| {
            !valid_name(&subtask.title, 160) && !(crate::sync::valid_text(&subtask.title, 2048)
                && previous.subtasks.iter().any(|old| old.title == subtask.title))
        }) {
            return Err("Add up to 256 subtasks with titles of 1 to 160 characters.".into());
        }
        if let Some(early) = self.early_alert {
            if early.amount == 0 || early.amount > 1000 {
                return Err("Enter an early alert interval of 1 to 1000.".into());
            }
        }
        if let Some(recurrence) = &self.recurrence {
            if recurrence.interval == 0 || recurrence.interval > 999 {
                return Err("Enter a repeat interval of 1 to 999.".into());
            }
            if let Some(end) = recurrence.end_date {
                use chrono::Datelike;
                if !(1900..=9999).contains(&end.year()) {
                    return Err("Enter an end date from 1900 through 9999.".into());
                }
            }
        }
        Ok(())
    }
}

fn valid_link(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once("://") else { return false; };
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || rest.is_empty() || rest.starts_with(['/', '\\']) || value.len() > 2048
        || value.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\')
    {
        return false;
    }
    Url::parse(value).is_ok_and(|url| url.has_host())
}

fn valid_name(value: &str, max_chars: usize) -> bool {
    !value.trim().is_empty() && !value.chars().any(char::is_control) && value.chars().count() <= max_chars
}

fn name(value: String) -> Result<String, String> {
    let value = value.trim();
    if !valid_name(value, 100) {
        return Err("Enter a name of 1 to 100 characters.".into());
    }
    Ok(value.to_owned())
}

impl OrganizerView {
    pub(super) fn apply_apple_list(&mut self, id: Uuid, list_name: &str) -> Result<(), String> {
        if self.groups.iter().any(|group| group.id == id)
            || self.lists.iter().any(|list| list.sections.iter().any(|section| section.id == id))
        {
            return Err("invalid_snapshot".into());
        }
        if let Some(list) = self.lists.iter_mut().find(|list| list.id == id) {
            if !list.apple { return Err("invalid_snapshot".into()); }
            list.name = list_name.to_owned();
        } else {
            self.lists.push(OrganizationList {
                id, name: list_name.to_owned(), group_id: None, pinned: false, apple: true, sections: Vec::new(),
            });
        }
        Ok(())
    }

    fn update(&mut self, action: OrganizeAction) -> Result<(), String> {
        match action {
            OrganizeAction::AddGroup { name: value } => {
                self.groups.push(OrganizationGroup { id: Uuid::new_v4(), name: name(value)? });
            }
            OrganizeAction::RenameGroup { id, name: value } => {
                let group = self.groups.iter_mut().find(|group| group.id == id).ok_or("That group no longer exists.")?;
                group.name = name(value)?;
            }
            OrganizeAction::AddList { name: value, group_id } => {
                self.validate_group(group_id)?;
                self.lists.push(OrganizationList {
                    id: Uuid::new_v4(), name: name(value)?, group_id, pinned: false, apple: false, sections: Vec::new(),
                });
            }
            OrganizeAction::RenameList { id, name: value } => self.local_list_mut(id)?.name = name(value)?,
            OrganizeAction::SetListGroup { id, group_id } => {
                self.validate_group(group_id)?;
                self.list_mut(id)?.group_id = group_id;
            }
            OrganizeAction::SetPinned { id, pinned } => self.list_mut(id)?.pinned = pinned,
            OrganizeAction::MoveList { id, up } => self.move_list(id, up)?,
            OrganizeAction::AddSection { list_id, name: value } => {
                self.local_list_mut(list_id)?.sections.push(OrganizationSection {
                    id: Uuid::new_v4(), name: name(value)?,
                });
            }
            OrganizeAction::RenameSection { list_id, id, name: value } => {
                let section = self.local_list_mut(list_id)?.sections.iter_mut().find(|section| section.id == id)
                    .ok_or("That section no longer exists.")?;
                section.name = name(value)?;
            }
        }
        Ok(())
    }

    fn validate_group(&self, id: Option<Uuid>) -> Result<(), String> {
        if id.is_some_and(|id| !self.groups.iter().any(|group| group.id == id)) {
            return Err("The selected group no longer exists.".into());
        }
        Ok(())
    }

    fn list_mut(&mut self, id: Uuid) -> Result<&mut OrganizationList, String> {
        self.lists.iter_mut().find(|list| list.id == id).ok_or_else(|| "That list no longer exists.".into())
    }

    fn local_list_mut(&mut self, id: Uuid) -> Result<&mut OrganizationList, String> {
        let list = self.list_mut(id)?;
        if list.apple {
            return Err("Change this list's name or sections in Apple Reminders.".into());
        }
        Ok(list)
    }

    fn move_list(&mut self, id: Uuid, up: bool) -> Result<(), String> {
        let index = self.lists.iter().position(|list| list.id == id).ok_or("That list no longer exists.")?;
        let target = &self.lists[index];
        let same_bucket = |list: &OrganizationList| {
            list.pinned == target.pinned && (target.pinned || list.group_id == target.group_id)
        };
        let sibling = if up {
            self.lists[..index].iter().rposition(same_bucket)
        } else {
            self.lists[index + 1..].iter().position(same_bucket).map(|position| index + 1 + position)
        };
        if let Some(sibling) = sibling { self.lists.swap(index, sibling); }
        Ok(())
    }
}

impl Assignment {
    pub(super) fn visible_extra(&self) -> AssignmentExtra {
        let mut extra = self.extra.clone();
        if let Some(source) = &self.apple {
            extra.list_id = Some(source.source_id);
            extra.section_id = None;
        }
        extra
    }

    pub(super) fn set_extra(
        &mut self, extra: AssignmentExtra, organization: &OrganizerView,
    ) -> Result<(), String> {
        if self.apple.is_some() {
            if extra.recurrence.is_some() {
                return Err("Repeating reminders must be configured in Apple Reminders.".into());
            }
            let mut expected = self.visible_extra();
            expected.early_alert = extra.early_alert;
            if expected != extra {
                return Err("Change this reminder's details or list on your iPhone.".into());
            }
            if let Some(early) = extra.early_alert {
                if early.amount == 0 || early.amount > 1000 {
                    return Err("Enter an early alert interval of 1 to 1000.".into());
                }
            }
            self.extra.early_alert = extra.early_alert;
            return Ok(());
        }
        extra.validate(organization, &self.extra)?;
        self.extra = extra;
        Ok(())
    }
}

pub(super) fn validate_store(data: &Data) -> Result<(), String> {
    let organization = &data.organizer;
    let mut ids = HashSet::new();
    let mut valid_id = |id: Uuid| !id.is_nil() && ids.insert(id);
    for group in &organization.groups {
        if !valid_id(group.id) || !valid_name(&group.name, 100) {
            return Err("Invalid group in the saved assignment store.".into());
        }
    }
    for list in &organization.lists {
        let matching_source = data.sync_sources.iter().find(|source| source.status.source_id == list.id);
        let name_valid = if list.apple {
            !list.name.trim().is_empty() && list.name.chars().count() <= 100 && !list.name.contains('\0')
        } else {
            valid_name(&list.name, 100)
        };
        if !valid_id(list.id) || !name_valid
            || list.apple != matching_source.is_some()
            || matching_source.is_some_and(|source| source.status.list_name != list.name || !list.sections.is_empty())
        {
            return Err("Invalid list in the saved assignment store.".into());
        }
        organization.validate_group(list.group_id)?;
        for section in &list.sections {
            if !valid_id(section.id) || !valid_name(&section.name, 100) {
                return Err("Invalid section in the saved assignment store.".into());
            }
        }
    }
    if data.sync_sources.iter().any(|source| !organization.lists.iter().any(|list| list.id == source.status.source_id)) {
        return Err("A paired list is missing from the saved assignment store.".into());
    }
    for assignment in &data.assignments {
        // A detached iPhone copy can contain labels longer than PC entry limits.
        // Preserve those values on disk and when editing other fields.
        assignment.extra.validate(organization, &assignment.extra)?;
    }
    Ok(())
}

impl Store {
    pub fn organize(&mut self, action: OrganizeAction) -> Result<(), String> {
        let mut next = self.data.clone();
        next.organizer.update(action)?;
        if next.organizer != self.data.organizer {
            self.commit(next)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
