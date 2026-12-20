use super::*;
use crate::{EarlyAlert, Slot};

// A destination seen before its origin is refreshed is provisional. Record
// which settings the user changes here, including edits back to defaults.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Arrival {
    origin: Uuid,
    course: bool,
    reminders: bool,
    early: bool,
}

impl Assignment {
    pub(crate) fn alerts_paused(&self) -> bool {
        self.apple.as_ref().is_some_and(|a| a.action.is_some() || a.arrival.is_some() || a.details.missing_review.is_some())
    }

    pub(crate) fn track_arrival_edits(&mut self, previous: &Self) {
        if let Some(wait) = self.apple.as_mut().and_then(|a| a.arrival.as_mut()) {
            wait.course |= previous.details.course != self.details.course;
            wait.reminders |= previous.details.reminders != self.details.reminders;
            wait.early |= previous.extra.early_alert != self.extra.early_alert;
        }
    }
}

impl Data {
    pub(crate) fn cancel_arrivals_from(&mut self, origin: Uuid) {
        for apple in self.assignments.iter_mut().filter_map(|row| row.apple.as_mut()) {
            if apple.arrival.as_ref().is_some_and(|a| a.origin == origin) {
                apple.arrival = None;
            }
        }
    }
}

pub(super) fn cancel_revoked(data: &mut Data, revoked: impl Fn(Uuid) -> bool,
    mut invalidate: impl FnMut(Uuid)) -> bool {
    let mut changed = false;
    let rows: HashSet<_> = data.assignments.iter()
        .filter(|row| row.apple.as_ref().is_some_and(|a| revoked(a.source_id)))
        .map(|row| row.id).collect();
    for row in &mut data.assignments {
        if let Some(apple) = &mut row.apple {
            if apple.arrival.as_ref().is_some_and(|a| rows.contains(&row.id) || rows.contains(&a.origin)) {
                invalidate(apple.source_id);
                changed = true;
                apple.arrival = None;
            }
        }
    }
    for source in &mut data.sync_sources {
        source.departures.retain_mut(|group| {
            let count = group.awaiting.len();
            group.awaiting.retain(|id| !revoked(*id));
            changed |= count != group.awaiting.len();
            !group.awaiting.is_empty()
        });
    }
    changed
}

// Group removals by validated snapshot. Bound retained records by one
// snapshot per source in total. Failed requests never advance this history.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Departure {
    awaiting: Vec<Uuid>,
    removed: Vec<Settings>,
}

// No Apple content, operations, conflicts, or list-specific placement.
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    external_id: String,
    created_at: DateTime<Utc>,
    course: String,
    reminders: ReminderChoice,
    early: Option<EarlyAlert>,
    dismissed: HashSet<Slot>,
    deadline: Option<NaiveDateTime>,
}

pub(super) fn valid_history(source: &SyncSourceState) -> bool {
    let mut ids = HashSet::new();
    (!source.revoked || (!source.two_way && source.departures.is_empty()))
        && source.departures.iter().all(|group| !group.awaiting.is_empty()
        && group.awaiting.iter().all(|id| !id.is_nil() && *id != source.status.source_id)
        && !group.removed.is_empty() && group.removed.iter().all(|s| {
        valid_text(&s.external_id, 256) && ids.insert(&s.external_id)
            && s.course.chars().count() <= 100
            && s.early.is_none_or(|a| (1..=1000).contains(&a.amount))
    })) && ids.len() <= MAX_ITEMS
}

impl Settings {
    fn capture(row: &Assignment, apple: &AppleSource, id: &str) -> Option<Self> {
        let mut dismissed = row.dismissed.clone();
        // Never retain an unconfirmed PC deadline for a transfer.
        if apple.pending.as_ref().is_some_and(|p| p.deadline.is_some()) {
            dismissed.clear();
        }
        Some(Self {
            external_id: id.into(), created_at: apple.created_at?,
            course: row.details.course.clone(), reminders: row.details.reminders,
            early: row.extra.early_alert,
            deadline: if dismissed.is_empty() { None } else { row.details.deadline() },
            dismissed,
        })
    }

    fn apply(self, row: &mut Assignment, edits: Option<&Arrival>, now: NaiveDateTime) {
        if !edits.is_some_and(|e| e.course) { row.details.course = self.course; }
        if !edits.is_some_and(|e| e.reminders) { row.details.reminders = self.reminders; }
        if !edits.is_some_and(|e| e.early) {
            row.extra.early_alert = self.early;
            row.dismissed.remove(&Slot::Early);
        }
        if self.deadline.is_some() && self.deadline == row.details.deadline() {
            row.dismissed.extend(self.dismissed.into_iter().filter(|slot| {
                *slot != Slot::Early || !edits.is_some_and(|e| e.early)
            }));
        }
        row.skip_elapsed_reminders(now);
    }
}

fn live(row: &Assignment) -> Option<(&str, &AppleSource)> {
    let apple = row.apple.as_ref().filter(|a| a.action.is_none() && a.details.missing_review.is_none())?;
    Some((apple.external_id.as_deref()?, apple))
}

pub(super) fn reconcile(old: &Data, pairings: &HashSet<Uuid>, next: &mut Data, batch: &SyncBatch, now: NaiveDateTime,
    invalidate: &mut Vec<Uuid>) {
    let current = batch.source_id;
    let Some(calendar) = batch.calendar_id.as_deref() else {
        // An accepted legacy snapshot ends this peer's wait without proving a move.
        for source in &mut next.sync_sources {
            source.departures.retain_mut(|group| {
                group.awaiting.retain(|id| *id != current);
                !group.awaiting.is_empty()
            });
        }
        return;
    };
    let peers: HashSet<_> = next.sync_sources.iter().filter(|s| !s.revoked &&
        s.calendar_id.as_deref().is_some_and(|c| c != calendar))
        .map(|s| s.status.source_id).collect();
    let incoming: HashSet<_> = batch.items.iter().filter_map(|i| i.external_id.as_deref()).collect();
    let mut previous = HashMap::new();
    let mut others = HashMap::<_, Vec<_>>::new();
    let mut existing = HashSet::new();
    let mut missing = HashSet::new();
    let anonymous_times: HashSet<_> = batch.items.iter().filter(|item| item.external_id.is_none())
        .filter_map(|item| item.created_at).collect();
    for row in &old.assignments {
        if row.apple.as_ref().is_none_or(|a| a.details.missing_review.is_none()) {
            existing.insert(row.id);
        } else if let Some(id) = row.apple.as_ref().and_then(|a| a.external_id.as_deref()) {
            missing.insert(id);
        }
        if let Some((id, a)) = live(row) {
            if a.source_id == current { previous.insert(id, (row, a)); }
            else { others.entry(id).or_default().push((row, a)); }
        }
    }
    let active: HashSet<_> = next.assignments.iter()
        .filter(|row| row.apple.as_ref().is_some_and(|a| a.source_id == current && a.details.missing_review.is_none()))
        .map(|row| row.id).collect();

    // Consume once, even on a mismatched creation time or a same-list
    // reappearance. Never let a later replay resurrect old preferences.
    let mut available = HashMap::<String, Option<Settings>>::new();
    for source in &mut next.sync_sources {
        let origin = source.status.source_id;
        source.departures.retain_mut(|group| {
            let eligible = peers.contains(&origin)
                && group.awaiting.contains(&current);
            group.removed.retain(|settings| {
                if !incoming.contains(settings.external_id.as_str()) { return true; }
                if eligible {
                    available.entry(settings.external_id.clone())
                        .and_modify(|slot| *slot = None).or_insert_with(|| Some(settings.clone()));
                }
                false
            });
            if group.removed.is_empty() { return false; }
            if origin == current { return true; }
            group.awaiting.retain(|id| *id != current);
            !group.awaiting.is_empty()
        });
    }

    for row in &mut next.assignments {
        let Some((id, apple)) = live(row) else { continue };
        let other = others.get(id).map(Vec::as_slice).unwrap_or_default();
        if apple.source_id == current {
            if !incoming.contains(id) || existing.contains(&row.id) {
                if let Some(wait) = &apple.arrival {
                    if !matches!(other, [(origin, a)] if origin.id == wait.origin && peers.contains(&a.source_id)
                        && apple.created_at.is_some() && a.created_at == apple.created_at)
                        || !incoming.contains(id) {
                        row.apple.as_mut().unwrap().arrival = None;
                    }
                }
                continue;
            }
            match other {
                [] => {
                    if let Some(Some(settings)) = available.remove(id) {
                        if Some(settings.created_at) == apple.created_at { settings.apply(row, None, now); }
                    }
                }
                [(origin, a)] if peers.contains(&a.source_id) && apple.created_at.is_some() && a.created_at == apple.created_at => {
                    row.apple.as_mut().unwrap().arrival = Some(Arrival {
                        origin: origin.id, course: false, reminders: false, early: false,
                    });
                    invalidate.push(row.id);
                }
                _ => {}
            }
        } else if let Some(wait) = apple.arrival.clone() {
            if let Some(&(origin, a)) = previous.get(id).filter(|(r, _)| r.id == wait.origin) {
                // A fresh origin snapshot resolves the overlap. Continued
                // presence in both lists means two independent rows.
                let transfer = other.len() == 1 && peers.contains(&apple.source_id)
                    && !active.contains(&origin.id) && apple.created_at == a.created_at
                    && a.created_at.is_some_and(|time| !anonymous_times.contains(&time));
                let settings = transfer.then(|| Settings::capture(origin, a, id)).flatten();
                row.apple.as_mut().unwrap().arrival = None;
                if let Some(settings) = settings { settings.apply(row, Some(&wait), now); }
            } else if incoming.contains(id) {
                // A third list has the ID too.
                row.apple.as_mut().unwrap().arrival = None;
            }
        }
    }

    if !old.sync_sources.iter().any(|s| s.status.source_id == current && !s.revoked && s.calendar_id.is_some()) {
        return;
    }
    // New and legacy unbound pairings get one accepted snapshot to bind.
    // Only a distinct bound calendar can consume a record.
    let bound: HashSet<_> = next.sync_sources.iter().filter(|s| s.calendar_id.is_some())
        .map(|s| s.status.source_id).collect();
    let mut awaiting: Vec<_> = peers.into_iter().collect();
    awaiting.extend(pairings.difference(&bound).copied());
    // A re-paired list stays revoked until its first valid upload. Wait
    // for that upload without trusting its old rows as live move peers.
    awaiting.extend(next.sync_sources.iter().filter(|s| s.revoked
        && pairings.contains(&s.status.source_id)
        && s.calendar_id.as_deref().is_some_and(|c| c != calendar))
        .map(|s| s.status.source_id));
    if awaiting.is_empty() { return; }
    let removed: Vec<_> = previous.into_iter().filter_map(|(id, (row, apple))| {
        if active.contains(&row.id) || others.contains_key(id) || incoming.contains(id) { return None; }
        if anonymous_times.contains(&apple.created_at?) { return None; }
        let settings = Settings::capture(row, apple, id)?;
        // A missing row can return with stale overrides. Defaults must
        // replace those overrides too, even when all settings were cleared.
        if !missing.contains(id) && settings.course.is_empty() && settings.reminders == ReminderChoice::Both
            && settings.early.is_none() && settings.dismissed.is_empty() { return None; }
        Some(settings)
    }).collect();
    if removed.is_empty() { return; }
    let history = &mut next.sync_sources.iter_mut().find(|s| s.status.source_id == current).unwrap().departures;
    history.push(Departure { awaiting, removed });
    let mut remaining = MAX_ITEMS;
    for group in history.iter_mut().rev() {
        group.removed.truncate(remaining);
        remaining -= group.removed.len();
    }
    history.retain(|group| !group.removed.is_empty());
}
