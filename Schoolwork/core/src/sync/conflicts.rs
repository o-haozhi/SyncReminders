use super::{Assignment, Draft, NaiveDate, NaiveDateTime, NaiveTime, OperationOutcome, PendingEdits, PendingField, Store, SyncBatch, Uuid};
use serde::{Deserialize, Serialize};

type Deadline = (Option<NaiveDate>, Option<NaiveTime>);

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldConflict<T> {
    pub id: Uuid,
    pub phone: T,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct FieldConflicts {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<FieldConflict<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<FieldConflict<String>>,

    pub title: Option<FieldConflict<String>>,
    pub deadline: Option<FieldConflict<Deadline>>,
    pub completed: Option<FieldConflict<bool>>,
}

impl FieldConflicts {
    pub(super) fn valid_for(&self, row: &Assignment, pending: Option<&PendingEdits>) -> bool {
        if self.is_empty() { return true; }
        let Some(pending) = pending else { return false; };
        self.notes.as_ref().is_none_or(|c| !c.id.is_nil() && pending.notes.is_some() && c.phone.len() <= 32768)
        && self.priority.as_ref().is_none_or(|c| !c.id.is_nil() && pending.priority.is_some() && super::valid_priority(&c.phone))
        && self.title.as_ref().is_none_or(|c| {
            !c.id.is_nil() && pending.title.is_some() && super::valid_text(&c.phone, 160)
        }) && self.deadline.as_ref().is_none_or(|c| {
            let (due_date, due_time) = c.phone;
            !c.id.is_nil() && pending.deadline.is_some()
                && (Draft { due_date, due_time, ..row.details.clone() }).validate().is_ok()
        }) && self.completed.as_ref().is_none_or(|c| !c.id.is_nil() && pending.completed.is_some())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.notes.is_none() && self.priority.is_none() && self.title.is_none() && self.deadline.is_none() && self.completed.is_none()
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictChoice {
    KeepPc,
    UsePhone,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MissingChoice {
    KeepCopy,
    Discard,
}

impl SyncBatch {
    pub(super) fn field_conflict<T: Clone + Eq>(
        &self, pending: Option<&PendingField<T>>, agreed: &T, phone: &T,
        previous: Option<&FieldConflict<T>>,
    ) -> Option<FieldConflict<T>> {
        let pending = pending?;
        let rejected = self.outcomes.as_ref().and_then(|map| map.get(&pending.op_id))
            == Some(&OperationOutcome::Conflict);
        // A conflict reported at the baseline can also mean that an earlier
        // EventKit write had an uncertain result. Keep that choice across retries.
        let uncertain = rejected || previous.is_some_and(|old| &old.phone == agreed);
        if phone == &pending.value || (phone == agreed && !uncertain) {
            return None;
        }
        if let Some(old) = previous.filter(|c| &c.phone == phone) {
            return Some(old.clone());
        }
        Some(FieldConflict { id: Uuid::new_v4(), phone: phone.clone() })
    }
}

fn resolve_operation<T>(pending: &mut Option<PendingField<T>>, choice: ConflictChoice) -> Result<(), String> {
    let operation = pending.as_mut().ok_or("This edit is no longer pending.")?;
    match choice {
        ConflictChoice::KeepPc => operation.op_id = Uuid::new_v4(),
        ConflictChoice::UsePhone => *pending = None,
    }
    Ok(())
}

impl Store {
    pub fn resolve_missing_reminder(&mut self, id: Uuid, review_id: Uuid, choice: MissingChoice) -> Result<(), String> {
        self.require_pairings()?;
        const STALE: &str = "This missing reminder changed. Review the current list.";
        let mut next = self.data.clone();
        let index = next.assignments.iter().position(|row| row.id == id).ok_or(STALE)?;
        let row = &mut next.assignments[index];
        row.ensure_not_revoked(&next.sync_sources)?;
        row.apple.as_ref().filter(|s| s.details.missing_review == Some(review_id)).ok_or(STALE)?;
        match choice {
            MissingChoice::KeepCopy => {
                row.detach_phone();
                // The paired list is projected by apple_view/visible_extra.
                // Removing the source retains actual PC placement and alert settings.
            }
            MissingChoice::Discard => { next.assignments.remove(index); }
        }
        self.commit(next)?;
        if matches!(choice, MissingChoice::Discard) { self.startup_pending.remove(&id); }
        Ok(())
    }

    pub fn resolve_sync_conflict(
        &mut self, id: Uuid, conflict_id: Uuid, choice: ConflictChoice, now: NaiveDateTime,
    ) -> Result<(), String> {
        self.require_pairings()?;
        const STALE: &str = "This conflict changed. Review the current reminder.";
        let mut next = self.data.clone();
        let row = next.assignments.iter_mut().find(|row| row.id == id).ok_or(STALE)?;
        row.ensure_not_revoked(&next.sync_sources)?;
        if let Some(view) = row.apple_view(&next.sync_sources) {
            let needs_fields = view.conflicts.notes.iter().chain(view.conflicts.priority.iter())
                .any(|conflict| conflict.id == conflict_id);
            if needs_fields && !view.field_editable {
                return Err("Sync with field review enabled before resolving this change.".into());
            }
        }
        let apple = row.apple.as_mut().ok_or(STALE)?;
        let conflicts = &mut apple.details.conflicts;
        let agreed = apple.agreed.as_mut().ok_or(STALE)?;
        let pending = apple.pending.as_mut().ok_or(STALE)?;
        let before = (row.details.deadline(), row.submitted);

        if let Some(conflict) = conflicts.notes.as_ref().filter(|c| c.id == conflict_id) {
            agreed.notes = Some(conflict.phone.clone());
            if matches!(choice, ConflictChoice::UsePhone) {
                apple.details.notes = conflict.phone.clone();
                agreed.notes = None;
            }
            resolve_operation(&mut pending.notes, choice)?;
            if let Some(issued) = &mut apple.issued { issued.notes = None; }
            conflicts.notes = None;
        } else if let Some(conflict) = conflicts.priority.as_ref().filter(|c| c.id == conflict_id) {
            agreed.priority = Some(conflict.phone.clone());
            if matches!(choice, ConflictChoice::UsePhone) {
                apple.details.priority = conflict.phone.clone();
                agreed.priority = None;
            }
            resolve_operation(&mut pending.priority, choice)?;
            if let Some(issued) = &mut apple.issued { issued.priority = None; }
            conflicts.priority = None;
        } else if let Some(conflict) = conflicts.title.as_ref().filter(|c| c.id == conflict_id) {
            agreed.title = conflict.phone.clone();
            if matches!(choice, ConflictChoice::UsePhone) { row.details.title = agreed.title.clone(); }
            resolve_operation(&mut pending.title, choice)?;
            if let Some(issued) = &mut apple.issued { issued.title = None; }
            conflicts.title = None;
        } else if let Some(conflict) = conflicts.deadline.as_ref().filter(|c| c.id == conflict_id) {
            (agreed.due_date, agreed.due_time) = conflict.phone;
            if matches!(choice, ConflictChoice::UsePhone) {
                (row.details.due_date, row.details.due_time) = conflict.phone;
            }
            resolve_operation(&mut pending.deadline, choice)?;
            if let Some(issued) = &mut apple.issued { issued.deadline = None; }
            conflicts.deadline = None;
        } else if let Some(conflict) = conflicts.completed.as_ref().filter(|c| c.id == conflict_id) {
            agreed.completed = conflict.phone;
            if matches!(choice, ConflictChoice::UsePhone) { row.submitted = conflict.phone; }
            resolve_operation(&mut pending.completed, choice)?;
            if let Some(issued) = &mut apple.issued { issued.completed = None; }
            conflicts.completed = None;
        } else {
            return Err(STALE.into());
        }

        if pending == &PendingEdits::default() { apple.pending = None; }
        if apple.issued.as_ref() == Some(&PendingEdits::default()) { apple.issued = None; }
        let after = (row.details.deadline(), row.submitted);
        if before.0 != after.0 { row.dismissed.clear(); }
        if before != after { row.skip_elapsed_reminders(now); }
        self.commit(next)?;
        if before != after { self.startup_pending.remove(&id); }
        Ok(())
    }
}

impl Assignment {
    pub(super) fn detach_phone(&mut self) {
        let phone = self.apple.take().unwrap().details;
        self.extra.notes = phone.notes;
        self.extra.tags = phone.tags;
        self.extra.flagged = phone.flagged;
        self.extra.priority = match phone.priority.as_str() {
            "low" => crate::Priority::Low,
            "medium" => crate::Priority::Medium,
            "high" => crate::Priority::High,
            "none" => crate::Priority::None,
            _ => unreachable!("validated Apple priority"),
        };
        self.extra.subtasks = phone.subtasks.into_iter()
            .map(|title| crate::Subtask { title, completed: false }).collect();
    }
}
