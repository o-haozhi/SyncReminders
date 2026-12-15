use super::{
    clock, Assignment, AssignmentExtra, Data, Draft, EditScope, OrganizerView, RecurrenceFrequency,
    RecurrenceRule,
};
use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct SeriesTemplate {
    details: Draft,
    extra: AssignmentExtra,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
struct Undo {
    // None is the last completion of a series that reached its end date.
    successor: Option<Uuid>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(super) struct RepeatState {
    template: Option<SeriesTemplate>,
    undo: Option<Undo>,
}

impl RepeatState {
    pub(super) fn is_empty(&self) -> bool {
        self.template.is_none() && self.undo.is_none()
    }

    pub(super) fn validate(&self, organizer: &OrganizerView) -> Result<(), String> {
        if let Some(template) = &self.template {
            template.details.validate()?;
            template.extra.validate(organizer, &template.extra)?;
        }
        Ok(())
    }
}

fn clamped_date(year: i32, month: u32, day: u32) -> Option<NaiveDate> {
    (day.min(28)..=day)
        .rev()
        .find_map(|d| NaiveDate::from_ymd_opt(year, month, d))
}

fn next_date(
    mut scheduled: NaiveDate,
    anchor: NaiveDate,
    rule: &RecurrenceRule,
    time: chrono::NaiveTime,
    after: NaiveDateTime,
) -> Option<NaiveDate> {
    let interval = rule.interval;
    loop {
        scheduled = match rule.frequency {
            RecurrenceFrequency::Daily => {
                scheduled.checked_add_signed(Duration::days(interval.into()))?
            }
            RecurrenceFrequency::Weekly => {
                scheduled.checked_add_signed(Duration::weeks(interval.into()))?
            }
            RecurrenceFrequency::Monthly => {
                let month = scheduled.month0() + interval;
                clamped_date(
                    scheduled.year() + (month / 12) as i32,
                    month % 12 + 1,
                    anchor.day(),
                )?
            }
            RecurrenceFrequency::Yearly => clamped_date(
                scheduled.year() + interval as i32,
                anchor.month(),
                anchor.day(),
            )?,
        };
        if scheduled.year() > 9999 || rule.end_date.is_some_and(|end| scheduled > end) {
            return None;
        }
        if scheduled.and_time(time) > after {
            return Some(scheduled);
        }
    }
}

impl Assignment {
    pub(super) fn initialize_series(&mut self) -> Result<(), String> {
        if self.extra.recurrence.is_some() {
            let date = self
                .details
                .due_date
                .ok_or("Choose a due date for a repeating reminder.")?;
            self.extra.series_id = Some(Uuid::new_v4());
            self.extra.anchor_date = Some(date);
        } else {
            self.extra.series_id = None;
            self.extra.anchor_date = None;
        }
        Ok(())
    }

    pub(super) fn update_series(
        &mut self,
        previous: &Self,
        scope: EditScope,
    ) -> Result<(), String> {
        // The store owns series identity even when an older editor omits these fields.
        self.extra.series_id = previous.extra.series_id;
        self.extra.anchor_date = previous.extra.anchor_date;
        if self.submitted {
            return Ok(());
        }
        if previous.extra.recurrence.is_none() || self.extra.recurrence.is_none() {
            self.repeat.template = None;
            return self.initialize_series();
        }
        let date = self
            .details
            .due_date
            .ok_or("Choose a due date for a repeating reminder.")?;
        self.extra.series_id.get_or_insert_with(Uuid::new_v4);
        self.extra
            .anchor_date
            .get_or_insert(previous.details.due_date.unwrap_or(date));
        if scope == EditScope::ThisOccurrence {
            // Keep the regular occurrence, including its original date, through
            // subsequent edits to the exception and through a restart.
            if self.repeat.template.is_none()
                && (previous.details != self.details || previous.extra != self.extra)
            {
                self.repeat.template = Some(SeriesTemplate {
                    details: previous.details.clone(),
                    extra: previous.extra.clone(),
                });
            }
        } else {
            let regular = self.repeat.template.take();
            let scheduled = regular
                .as_ref()
                .map_or(&previous.details, |template| &template.details);
            if scheduled.due_date != self.details.due_date {
                self.extra.anchor_date = Some(date);
            }
        }
        Ok(())
    }

    pub(super) fn advance_series(&mut self, now: NaiveDateTime) -> Option<Self> {
        let (mut details, mut extra) = match &self.repeat.template {
            Some(template) => (template.details.clone(), template.extra.clone()),
            None => (self.details.clone(), self.extra.clone()),
        };
        let rule = extra.recurrence.as_ref()?;
        let scheduled = details.due_date?;
        let series = *self.extra.series_id.get_or_insert_with(Uuid::new_v4);
        let anchor = *self.extra.anchor_date.get_or_insert(scheduled);
        let after = now.max(self.details.deadline()?);
        let time = details.due_time.unwrap_or(clock(23, 59, 59));
        let date = next_date(scheduled, anchor, rule, time, after);
        let successor_id = date.map(|_| Uuid::new_v4());
        self.repeat.undo = Some(Undo {
            successor: successor_id,
        });

        details.due_date = Some(date?);
        extra.series_id = Some(series);
        extra.anchor_date = Some(anchor);
        for subtask in &mut extra.subtasks {
            subtask.completed = false;
        }
        let mut successor = Self {
            id: successor_id?,
            details,
            extra,
            submitted: false,
            dismissed: Default::default(),
            reminder_source: None,
            apple: None,
            repeat: RepeatState::default(),
        };
        successor.skip_elapsed_reminders(now);
        Some(successor)
    }
}

impl Data {
    // A successor stops being disposable as soon as the user interacts with it.
    pub(super) fn protect_successor(&mut self, id: Uuid) -> bool {
        for row in &mut self.assignments {
            if row.repeat.undo.as_ref().and_then(|undo| undo.successor) == Some(id) {
                row.repeat.undo = None;
                return true;
            }
        }
        false
    }

    pub(super) fn undo_completion(&mut self, index: usize) -> Result<Option<Uuid>, String> {
        const BLOCKED: &str =
            "Only the latest completion with an untouched successor can be undone.";
        let item = &mut self.assignments[index];
        let Some(series) = item.extra.series_id else {
            item.submitted = false;
            return Ok(None);
        };
        // Pre-5.5 history has no proof that a successor is safe to remove.
        let undo = item.repeat.undo.take().ok_or(BLOCKED)?;
        let active = self
            .assignments
            .iter()
            .find(|a| a.extra.series_id == Some(series) && !a.submitted);
        if active.map(|a| a.id) != undo.successor {
            return Err(BLOCKED.into());
        }
        self.assignments[index].submitted = false;
        if let Some(id) = undo.successor {
            self.assignments.retain(|a| a.id != id);
        }
        Ok(undo.successor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_anchor_days_clamp_and_recover_for_monthly_and_yearly_series() {
        let date = |year, month, day| NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let time = clock(9, 0, 0);
        let advance = |frequency, scheduled: NaiveDate, anchor| {
            let rule = RecurrenceRule {
                frequency,
                interval: 1,
                end_date: None,
            };
            next_date(scheduled, anchor, &rule, time, scheduled.and_time(time)).unwrap()
        };
        for day in 1..=31 {
            let jan = date(2030, 1, day);
            let feb = advance(RecurrenceFrequency::Monthly, jan, jan);
            assert_eq!(feb, date(2030, 2, day.min(28)));
            assert_eq!(
                advance(RecurrenceFrequency::Monthly, feb, jan),
                date(2030, 3, day)
            );
            assert_eq!(
                advance(RecurrenceFrequency::Yearly, jan, jan),
                date(2031, 1, day)
            );
        }
        let leap = date(2028, 2, 29);
        assert_eq!(
            advance(RecurrenceFrequency::Yearly, leap, leap),
            date(2029, 2, 28)
        );
        assert_eq!(
            advance(RecurrenceFrequency::Yearly, date(2031, 2, 28), leap),
            date(2032, 2, 29)
        );
    }
}
