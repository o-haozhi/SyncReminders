use super::*;
use crate::AssignmentExtra;
use conflicts::FieldConflict;

pub(super) fn zero(n: &usize) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReminderCreate {
    pub op_id: Uuid,
    pub origin_id: Uuid,
    pub calendar_id: String,
    pub title: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<NaiveTime>,
    pub completed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreationView {
    pub op_id: Uuid,
    pub state: &'static str,
    pub paused: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Creation {
    op: Uuid,
    origin: Uuid,
    pub(super) source: Uuid,
    calendar: String,
    pub(super) frozen: bool,
    phase: Phase,
}

#[derive(Clone, Serialize, Deserialize)]
enum Phase {
    Queued,
    Sent(AgreedState),
    Review(AgreedState),
    Confirmed(String),
}

impl Creation {
    pub(super) fn count(&self, status: &mut SyncStatus) {
        match self.phase {
            Phase::Queued | Phase::Sent(_) => status.create_count += 1,
            Phase::Review(_) => status.create_review_count += 1,
            Phase::Confirmed(_) => {}
        }
    }
    fn active(&self) -> bool {
        !matches!(self.phase, Phase::Confirmed(_))
    }
    fn state(&self) -> &'static str {
        match self.phase {
            Phase::Queued => "queued",
            Phase::Sent(_) => "sent",
            Phase::Review(_) => "review",
            Phase::Confirmed(_) => "confirmed",
        }
    }
}

impl SyncBatch {
    pub(super) fn can_create(&self) -> bool {
        self.create_capable && self.two_way && self.writeback && self.calendar_id.is_some()
    }
}

fn supported(extra: &AssignmentExtra) -> bool {
    *extra
        == AssignmentExtra {
            early_alert: extra.early_alert,
            ..Default::default()
        }
}

impl Data {
    fn creation(&self, id: Uuid) -> Option<&Creation> {
        self.creations.iter().find(|c| c.origin == id && c.active())
    }

    pub(super) fn creation_proofs<'a>(&self, batch: &'a SyncBatch) -> HashSet<&'a str> {
        if !batch.can_create() || batch.create_results.is_empty() {
            return HashSet::new();
        }
        self.creations.iter()
            .filter(|c| c.source == batch.source_id && !c.frozen
                && matches!(c.phase, Phase::Sent(_) | Phase::Review(_)))
            .filter_map(|c| batch.create_results.get(&c.op).map(String::as_str))
            .collect()
    }

    pub(crate) fn validate_creations(&self) -> Result<(), String> {
        let mut ops = HashSet::new();
        let mut origins = HashSet::new();
        let mut results = HashSet::new();
        let invalid = "Invalid reminder creation record.";
        let rows: HashMap<_, _> = self.assignments.iter().map(|r| (r.id, r)).collect();
        for c in &self.creations {
            if c.op.is_nil()
                || c.origin.is_nil()
                || !ops.insert(c.op)
                || !origins.insert(c.origin)
                || !self.sync_sources.iter().any(|s| {
                    s.status.source_id == c.source
                        && s.calendar_id.as_ref() == Some(&c.calendar)
                        && (!s.revoked || c.frozen)
                })
            {
                return Err(invalid.into());
            }
            if let Phase::Confirmed(ext) = &c.phase {
                if !valid_text(ext, 256) || !results.insert((c.source, ext)) {
                    return Err(invalid.into());
                }
                continue;
            }
            let row = rows.get(&c.origin).ok_or(invalid)?;
            if row.apple.is_some()
                || row.reminder_source.is_some()
                || !supported(&row.extra)
                || !valid_text(&row.details.title, 160)
            {
                return Err(invalid.into());
            }
            if let Phase::Sent(v) | Phase::Review(v) = &c.phase {
                if !valid_text(&v.title, 160) {
                    return Err(invalid.into());
                }
                Draft {
                    title: v.title.clone(),
                    due_date: v.due_date,
                    due_time: v.due_time,
                    course: String::new(),
                    reminders: ReminderChoice::None,
                }
                .validate()?;
            }
        }
        Ok(())
    }
    pub(crate) fn normalize_creation_extra(
        &self,
        id: Uuid,
        extra: &mut AssignmentExtra,
    ) -> Result<(), String> {
        if let Some(c) = self.creation(id) {
            if extra.list_id.take() != Some(c.source) || !supported(extra) {
                return Err("Keep the paired list and edit only supported reminder fields.".into());
            }
        }
        Ok(())
    }
    pub(crate) fn cancel_creation(&mut self, id: Uuid) -> Result<(), String> {
        if let Some(c) = self.creation(id) {
            if !matches!(c.phase, Phase::Queued) {
                return Err("This reminder may already be on your phone. Review it first.".into());
            }
            self.creations.retain(|c| c.origin != id)
        }
        Ok(())
    }
    pub(super) fn freeze_creations(&mut self, id: Uuid) {
        for c in &mut self.creations {
            if c.source == id {
                c.frozen = true
            }
        }
    }
    pub(super) fn dispatch_creations(&mut self, b: &SyncBatch) -> Vec<ReminderCreate> {
        if !b.can_create() || b.outcomes.is_some() {
            return vec![];
        }
        let rows: HashMap<_, _> = self.assignments.iter().map(|r| (r.id, r)).collect();
        self.creations
            .iter_mut()
            .filter(|c| c.source == b.source_id && !c.frozen && matches!(c.phase, Phase::Queued))
            .take(MAX_ITEMS.saturating_sub(b.items.len()))
            .map(|c| {
                let r = rows[&c.origin];
                let d = &r.details;
                c.phase = Phase::Sent(AgreedState {
                    notes: None, priority: None,
                    title: d.title.clone(),
                    due_date: d.due_date,
                    due_time: d.due_time,
                    completed: r.submitted,
                });
                ReminderCreate {
                    op_id: c.op,
                    origin_id: c.origin,
                    calendar_id: c.calendar.clone(),
                    title: d.title.clone(),
                    due_date: d.due_date,
                    due_time: d.due_time,
                    completed: r.submitted,
                }
            })
            .collect()
    }

    pub(super) fn reconcile_creations(
        &mut self,
        b: &SyncBatch,
        receipt: &mut SyncReceipt,
        matches: &mut HashMap<Uuid, usize>,
        consumed: &mut HashSet<usize>,
    ) -> Result<(), String> {
        let incoming: HashMap<_, _> = b
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, r)| Some((r.external_id.as_ref()?, i)))
            .collect();
        let mut seen = HashSet::new();
        for ext in b.create_results.values() {
            if !seen.insert(ext) || !incoming.contains_key(ext) {
                return Err("invalid_create_result".into());
            }
        }
        let prior: HashSet<_> = self
            .creations
            .iter()
            .filter_map(|c| {
                if let Phase::Confirmed(ext) = &c.phase {
                    Some((c.source, ext.clone()))
                } else {
                    None
                }
            })
            .collect();
        for c in self
            .creations
            .iter_mut()
            .filter(|c| c.source == b.source_id && !c.frozen)
        {
            if let Phase::Sent(v) = &c.phase {
                c.phase = Phase::Review(v.clone())
            }
            if let Some(ext) = b.create_results.get(&c.op).filter(|_| b.can_create()) {
                let idx = incoming[ext];
                match &c.phase {
                    Phase::Confirmed(saved) if saved == ext => receipt.created.push(c.op),
                    Phase::Review(base)
                        if !consumed.contains(&idx)
                            && !prior.contains(&(c.source, ext.clone())) =>
                    {
                        let item = &b.items[idx];
                        let row = self
                            .assignments
                            .iter_mut()
                            .find(|r| r.id == c.origin)
                            .ok_or("missing_draft")?;
                        let apple = AppleSource {
                            action: None,
                            arrival: None,
                            source_id: c.source,
                            external_id: Some(ext.clone()),
                            created_at: item.created_at,
                            details: item.metadata(&b.list_name),
                            agreed: Some(AgreedState {
                                notes: None, priority: None,
                                title: item.title.clone(),
                                due_date: item.due_date,
                                due_time: item.due_time,
                                completed: item.completed,
                            }),
                            pending: None,
                            issued: None,
                        };
                        // Let the ordinary snapshot path apply observed values so it
                        // also invalidates elapsed alerts and stale startup notices.
                        let before = (row.details.clone(), row.submitted);
                        bind(row, base, apple)?;
                        (row.details, row.submitted) = before;
                        matches.insert(row.id, idx);
                        consumed.insert(idx);
                        c.phase = Phase::Confirmed(ext.clone());
                        receipt.created.push(c.op);
                    }
                    _ => {}
                }
            }
            receipt.create_reviews += usize::from(matches!(c.phase, Phase::Review(_)));
        }
        Ok(())
    }
}

// Only edits made after dispatch compete with the latest phone values.
fn merge<T: Eq + Clone>(
    pc: &mut T,
    base: &T,
    phone: &mut T,
    conflict: &mut Option<FieldConflict<T>>,
) -> Option<PendingField<T>> {
    if pc == base || pc == phone {
        *pc = phone.clone();
        return None;
    }
    if phone != base {
        *conflict = Some(FieldConflict {
            id: Uuid::new_v4(),
            phone: phone.clone(),
        });
        *phone = base.clone()
    }
    Some(PendingField {
        op_id: Uuid::new_v4(),
        value: pc.clone(),
    })
}
fn bind(row: &mut Assignment, base: &AgreedState, mut apple: AppleSource) -> Result<(), String> {
    let phone = apple.agreed.as_mut().ok_or("Missing phone baseline.")?;
    let conflicts = &mut apple.details.conflicts;
    let mut pc_due = (row.details.due_date, row.details.due_time);
    let mut phone_due = (phone.due_date, phone.due_time);
    let pending = PendingEdits {
        notes: None, priority: None,
        title: merge(
            &mut row.details.title,
            &base.title,
            &mut phone.title,
            &mut conflicts.title,
        ),
        deadline: merge(
            &mut pc_due,
            &(base.due_date, base.due_time),
            &mut phone_due,
            &mut conflicts.deadline,
        ),
        completed: merge(
            &mut row.submitted,
            &base.completed,
            &mut phone.completed,
            &mut conflicts.completed,
        ),
    };
    (row.details.due_date, row.details.due_time) = pc_due;
    (phone.due_date, phone.due_time) = phone_due;
    apple.pending = (pending != PendingEdits::default()).then_some(pending);
    row.apple = Some(apple);
    Ok(())
}

impl Store {
    fn eligible(&self, s: &SyncSourceState) -> bool {
        self.pairing_error.is_none()
            && !s.revoked
            && s.two_way
            && s.create_capable
            && s.calendar_id.is_some()
    }
    pub(crate) fn create_list_ids(&self) -> Vec<Uuid> {
        self.data
            .sync_sources
            .iter()
            .filter(|s| self.eligible(s))
            .map(|s| s.status.source_id)
            .collect()
    }
    pub(crate) fn creation_index(&self) -> HashMap<Uuid, &Creation> {
        self.data.creations.iter().map(|c| (c.origin, c)).collect()
    }

    pub(crate) fn creation_view(&self, r: &Assignment, record: Option<&Creation>)
        -> (Option<CreationView>, bool, AssignmentExtra) {
        let mut extra = r.visible_extra();
        let confirmed = record.is_some_and(|c| !c.active()) && r.apple.is_some();
        let view = record.filter(|c| c.active()).map(|c| {
            extra.list_id = Some(c.source);
            CreationView {
                op_id: c.op,
                state: c.state(),
                paused: c.frozen || !self.sync_source(c.source).is_some_and(|s| self.eligible(s)),
            }
        });
        (view, confirmed, extra)
    }
    pub fn queue_creation(
        &mut self,
        mut details: Draft,
        mut extra: AssignmentExtra,
        now: NaiveDateTime,
    ) -> Result<(), String> {
        let s = extra
            .list_id
            .take()
            .and_then(|id| self.sync_source(id))
            .filter(|s| self.eligible(s))
            .ok_or("Sync this list with a compatible iPhone and enable changes first.")?;
        if !supported(&extra) {
            return Err("Only title, deadline, class and alerts are supported.".into());
        }
        details.title = details.title.trim().into();
        details.course = details.course.trim().into();
        details.validate()?;
        let mut next = self.data.clone();
        let origin = Uuid::new_v4();
        let mut row = Assignment {
            id: origin,
            details,
            submitted: false,
            dismissed: Default::default(),
            reminder_source: None,
            apple: None,
            extra: Default::default(),
            repeat: Default::default(),
        };
        row.set_extra(extra, &next.organizer)?;
        row.skip_elapsed_reminders(now);
        next.assignments.push(row);
        next.creations.push(Creation {
            origin,
            op: Uuid::new_v4(),
            source: s.status.source_id,
            calendar: s.calendar_id.clone().unwrap(),
            phase: Phase::Queued,
            frozen: false,
        });
        self.commit(next)
    }

    pub fn resolve_creation(
        &mut self,
        id: Uuid,
        op_id: Uuid,
        choice: &str,
        target_id: Option<Uuid>,
        now: NaiveDateTime,
    ) -> Result<(), String> {
        let c = self
            .data
            .creation(id)
            .filter(|c| c.op == op_id)
            .ok_or("This draft changed. Refresh and review it again.")?;
        let mut next = self.data.clone();
        let op = next.creations.iter_mut().find(|x| x.op == op_id).unwrap();
        if choice == "local" && target_id.is_none() {
            next.creations.retain(|x| x.op != op_id);
            return self.commit(next);
        }
        let Phase::Review(base) = &c.phase else {
            return Err("Check the phone on the next sync first.".into());
        };
        if c.frozen || !self.sync_source(c.source).is_some_and(|s| self.eligible(s)) {
            return Err("Creation is paused for this pairing.".into());
        }
        match (choice, target_id) {
            ("retry", None) => {
                op.op = Uuid::new_v4();
                op.phase = Phase::Queued;
                self.commit(next)
            }
            ("link", Some(target)) => {
                if self
                    .data
                    .creations
                    .iter()
                    .any(|record| record.origin == target)
                {
                    return Err("That reminder already belongs to another draft.".into());
                }
                let i = next
                    .assignments
                    .iter()
                    .position(|r| r.id == target)
                    .ok_or("Reminder unavailable.")?;
                let candidate = &next.assignments[i];
                let draft = next.assignments.iter().find(|r| r.id == id).ok_or("Missing draft.")?;
                if (!candidate.details.course.is_empty() && candidate.details.course != draft.details.course)
                    || (candidate.details.reminders != ReminderChoice::Both
                        && candidate.details.reminders != draft.details.reminders)
                    || (candidate.extra.early_alert.is_some()
                        && candidate.extra.early_alert != draft.extra.early_alert)
                {
                    return Err("This reminder already has different PC settings. Review its class and alerts before linking.".into());
                }
                let apple = next
                    .assignments
                    .remove(i)
                    .apple
                    .filter(|a| {
                        a.source_id == c.source
                            && a.pending.is_none()
                            && a.issued.is_none()
                            && !a.details.recurring
                            && a.details.missing_review.is_none()
                            && a.action.is_none()
                            && a.arrival.is_none()
                    })
                    .ok_or("Choose an unchanged reminder in the same list.")?;
                let ext = apple
                    .external_id
                    .clone()
                    .ok_or("Missing phone identifier.")?;
                let row = next.assignments.iter_mut().find(|r| r.id == id).unwrap();
                let old = row.details.deadline();
                bind(row, base, apple)?;
                if row.details.deadline() != old {
                    row.dismissed.clear();
                    row.skip_elapsed_reminders(now)
                }
                op.phase = Phase::Confirmed(ext);
                next.cancel_arrivals_from(target);
                self.commit(next)?;
                self.startup_pending.remove(&target);
                self.startup_pending.remove(&id);
                Ok(())
            }
            _ => Err("Invalid creation choice.".into()),
        }
    }
}
