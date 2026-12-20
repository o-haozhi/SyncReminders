use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderAction {
    pub op_id: Uuid,
    pub kind: String,
    pub calendar_id: String,
    pub external_id: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_calendar_id: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RemoteAction {
    pub op_id: Uuid,
    pub kind: String,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination_id: Option<Uuid>,
    pub keep_copy: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Operation {
    pub view: RemoteAction,
    version: String,
    issued: bool,
    frozen: bool,
    #[serde(default)]
    destination_seen: bool,
}
impl Operation {
    fn freeze(&mut self) {
        self.view.state = "review".into();
        self.frozen = true;
    }
}
impl SyncBatch {
    pub(super) fn actions_enabled(&self) -> bool {
        self.action_capable && self.can_edit_fields()
    }
}
pub(crate) struct Index {
    pub lists: Vec<Uuid>,
    pub eligible: HashSet<Uuid>,
}
impl Store {
    pub(crate) fn action_index(&self) -> Index {
        let mut counts = HashMap::new();
        let mut ids = HashMap::new();
        let mut busy = HashSet::new();
        let mut calendars = HashMap::new();
        for s in &self.data.sync_sources {
            if !s.revoked {
                *calendars.entry(&s.calendar_id).or_insert(0) += 1;
            }
        }
        for a in self
            .data
            .assignments
            .iter()
            .filter_map(|r| r.apple.as_ref())
        {
            if a.details.missing_review.is_none() {
                *counts.entry(a.source_id).or_insert(0) += 1;
            }
            *ids.entry(&a.external_id).or_insert(0) += 1;
            if let Some(op) = &a.action {
                busy.insert(a.source_id);
                busy.extend(op.view.destination_id);
            }
        }
        let lists: HashMap<_, _> = self
            .data
            .sync_sources
            .iter()
            .filter(|s| {
                self.pairing_error.is_none()
                    && !s.revoked
                    && s.two_way
                    && s.calendar_id.is_some()
                    && calendars.get(&s.calendar_id) == Some(&1)
                    && !busy.contains(&s.status.source_id)
            })
            .filter_map(|s| Some((s.status.source_id, s.versions.as_ref()?)))
            .collect();
        let eligible = self
            .data
            .assignments
            .iter()
            .filter_map(|r| {
                let a = r.apple.as_ref()?;
                let versions = lists.get(&a.source_id)?;
                (counts.get(&a.source_id).copied().unwrap_or(0) > 1
                    && ids[&a.external_id] == 1
                    && versions.contains_key(a.external_id.as_ref()?)
                    && a.action.is_none()
                    && !a.details.recurring
                    && a.arrival.is_none()
                    && a.pending.is_none()
                    && a.issued.is_none()
                    && a.details.missing_review.is_none()
                    && a.details.conflicts.is_empty())
                .then_some(r.id)
            })
            .collect();
        Index {
            lists: self
                .data
                .sync_sources
                .iter()
                .map(|s| s.status.source_id)
                .filter(|id| lists.contains_key(id))
                .collect(),
            eligible,
        }
    }
    pub fn queue_remote_action(
        &mut self,
        id: Uuid,
        revision: Uuid,
        kind: &str,
        destination_id: Option<Uuid>,
        keep_copy: bool,
    ) -> Result<(), String> {
        self.require_pairings()?;
        let idx = self.action_index();
        if revision != self.revision || !idx.eligible.contains(&id) {
            return Err(
                "Refresh and select an unchanged reminder in a list with at least two items."
                    .into(),
            );
        }
        let mut next = self.data.clone();
        let a = crate::find(&mut next, id)?.apple.as_mut().unwrap();
        match (kind, destination_id) {
            ("delete", None) => {}
            ("move", Some(dest))
                if !keep_copy && dest != a.source_id && idx.lists.contains(&dest) => {}
            _ => return Err("Invalid action or destination.".into()),
        }
        let version = self
            .sync_source(a.source_id)
            .unwrap()
            .versions
            .as_ref()
            .unwrap()[a.external_id.as_ref().unwrap()]
        .clone();
        a.action = Some(Operation {
            view: RemoteAction {
                op_id: Uuid::new_v4(),
                kind: kind.into(),
                destination_id,
                keep_copy,
                state: "queued".into(),
            },
            version,
            issued: false,
            frozen: false,
            destination_seen: false,
        });
        self.commit(next)?;
        self.startup_pending.remove(&id);
        Ok(())
    }
    pub fn resolve_remote_action(
        &mut self,
        id: Uuid,
        op_id: Uuid,
        choice: &str,
    ) -> Result<(), String> {
        self.require_pairings()?;
        let mut next = self.data.clone();
        let r = crate::find(&mut next, id)?;
        let a = r.apple.as_mut().ok_or("No linked reminder.")?;
        if self.sync_source(a.source_id).is_none_or(|s| s.revoked) {
            return Err("Re-pair the source list before resolving this action.".into());
        }
        let op = a
            .action
            .as_mut()
            .filter(|o| o.view.op_id == op_id)
            .ok_or("Refresh this action.")?;
        let source = a.source_id;
        match (op.view.state.as_str(), choice) {
            ("queued", "cancel") => a.action = None,
            // A lost response or an empty calendar can prevent further snapshots.
            // Never interpret manual recovery as a result or issue another command.
            ("sent", "review") => op.freeze(),
            ("review", "keepCopy") => r.detach_phone(),
            ("review", "discard") => next.assignments.retain(|r| r.id != id),
            _ => return Err("Refresh and review this action.".into()),
        }
        if matches!(choice, "keepCopy" | "discard") {
            next.record_resolution(source, op_id);
        }
        self.commit(next)
    }
}
fn same(row: &Assignment, item: &SyncItem) -> bool {
    let a = row.apple.as_ref().unwrap();
    a.created_at == item.created_at
        && a.details == item.metadata(&a.details.list_name)
        && row.details.title == item.title
        && row.details.due_date == item.due_date
        && row.details.due_time == item.due_time
        && row.submitted == item.completed
}
impl Data {
    pub(super) fn freeze_actions(&mut self, affected: impl Fn(Uuid) -> bool) -> bool {
        let mut changed = false;
        for a in self.assignments.iter_mut().filter_map(|r| r.apple.as_mut()) {
            if let Some(op) = &mut a.action {
                if !op.frozen
                    && (affected(a.source_id) || op.view.destination_id.is_some_and(&affected))
                {
                    op.freeze();
                    changed = true;
                }
            }
        }
        changed
    }
    fn record_resolution(&mut self, source: Uuid, id: Uuid) {
        let history = &mut self
            .sync_sources
            .iter_mut()
            .find(|s| s.status.source_id == source)
            .unwrap()
            .resolved_actions;
        if history.len() >= 128 {
            history.pop_front();
        }
        history.push_back(id);
    }
    pub(super) fn reconcile_actions(
        &mut self,
        b: &SyncBatch,
        receipt: &mut SyncReceipt,
        live: bool,
    ) -> Option<ReminderAction> {
        let source = b.source_id;
        if let Some(s) = self
            .sync_sources
            .iter()
            .find(|s| s.status.source_id == source)
        {
            receipt.action_confirmed.extend(
                s.resolved_actions
                    .iter()
                    .filter(|id| b.action_results.contains_key(id))
                    .copied(),
            );
        }
        // A phone can retain a journal across a Windows backup restore. Tell
        // it which receipts need manual review, without claiming success.
        let active = self
            .assignments
            .iter()
            .filter_map(|r| r.apple.as_ref())
            .find_map(|a| {
                a.action
                    .as_ref()
                    .filter(|_| a.source_id == source)
                    .map(|op| op.view.op_id)
            });
        receipt.action_unmatched.extend(
            b.action_results
                .keys()
                .copied()
                .filter(|id| Some(*id) != active && !receipt.action_confirmed.contains(id)),
        );
        let i = self.assignments.iter().position(|r| {
            r.apple.as_ref().is_some_and(|a| {
                a.action.as_ref().is_some_and(|op| {
                    a.source_id == source || op.view.destination_id == Some(source)
                })
            })
        })?;
        let row = &self.assignments[i];
        let a = row.apple.as_ref()?;
        let ext = a.external_id.clone()?;
        let mut op = a.action.clone()?;
        if op.frozen {
            return None;
        }
        let id = op.view.op_id;
        let dest = op.view.destination_id;
        let target = self.sync_sources.iter().find(|s| {
            Some(s.status.source_id) == dest && !s.revoked && s.two_way && s.versions.is_some()
        });
        let calendar = target.and_then(|s| s.calendar_id.clone());
        let item = b
            .items
            .iter()
            .find(|x| x.external_id.as_ref() == Some(&ext));
        let unique = !self.assignments.iter().any(|r| {
            r.id != row.id
                && r.apple
                    .as_ref()
                    .is_some_and(|other| other.external_id.as_ref() == Some(&ext))
        });
        let changed_identity = item.is_none()
            && a.created_at.is_some()
            && b.items.iter().any(|x| x.created_at == a.created_at);
        let mut command = None;
        if !b.actions_enabled()
            || !unique
            || dest.is_some()
                && (calendar.is_none()
                    || self.sync_sources.iter().any(|s| {
                        !s.revoked && Some(s.status.source_id) != dest && s.calendar_id == calendar
                    }))
            || self.sync_sources.iter().any(|s| {
                !s.revoked && s.status.source_id != source && s.calendar_id == b.calendar_id
            })
        {
            op.freeze();
        } else if dest == Some(source) {
            // Reserve an early arrival. The source result still has to prove the move.
            if item.is_some_and(|x| !op.issued || !same(row, x))
                || (op.destination_seen && item.is_none())
                || changed_identity
            {
                op.freeze();
            } else if item.is_some() {
                op.destination_seen = true;
            }
        } else if !op.issued {
            if b.items.len() < 2
                || !item.is_some_and(|x| same(row, x))
                || b.action_versions.get(&ext) != Some(&op.version)
                || b.action_results.contains_key(&id)
            {
                op.freeze();
            } else if live
                && b.outcomes.is_none()
                && b.action_results.is_empty()
                && b.create_results.is_empty()
            {
                op.issued = true;
                op.view.state = "sent".into();
                command = Some(ReminderAction {
                    op_id: id,
                    kind: op.view.kind.clone(),
                    calendar_id: b.calendar_id.clone()?,
                    external_id: ext,
                    version: op.version.clone(),
                    destination_calendar_id: calendar,
                });
            }
        } else {
            let result = b.action_results.get(&id).map(String::as_str);
            let expected = if dest.is_some() { "moved" } else { "deleted" };
            if changed_identity
                || item.is_some_and(|x| !same(row, x))
                || result.is_some_and(|v| v != expected)
                || (result.is_some() && item.is_some())
            {
                op.freeze();
            } else if item.is_none() && result == Some(expected) {
                // The phone reports moved only after re-reading the same identifier in
                // the requested calendar. The destination snapshot may arrive later.
                if let Some(t) = target {
                    let apple = self.assignments[i].apple.as_mut()?;
                    apple.source_id = t.status.source_id;
                    apple.details.list_name = t.status.list_name.clone();
                    apple.action = None;
                    receipt.updated += 1;
                } else if op.view.keep_copy {
                    self.assignments[i].detach_phone();
                    receipt.updated += 1;
                } else {
                    self.assignments.remove(i);
                    receipt.deleted += 1;
                }
                self.record_resolution(source, id);
                receipt.action_confirmed.push(id);
                return None;
            } else {
                op.view.state = "review".into();
            }
        }
        self.assignments[i].apple.as_mut()?.action = Some(op);
        command
    }
}

impl Data {
    pub(crate) fn validate_actions(&self) -> Result<(), String> {
        let mut busy = HashSet::new();
        let mut ids = HashSet::new();
        let mut lists = HashMap::new();
        let error = "Invalid saved iPhone action.";
        for s in &self.sync_sources {
            lists.insert(s.status.source_id, s);
            if s.resolved_actions.len() > 128
                || s.resolved_actions
                    .iter()
                    .any(|id| id.is_nil() || !ids.insert(*id))
                || s.versions.as_ref().is_some_and(|versions| {
                    s.revoked
                        || !s.two_way
                        || !s.field_capable
                        || s.calendar_id.is_none()
                        || versions.len() > MAX_ITEMS
                        || versions
                            .iter()
                            .any(|(k, v)| !valid_text(k, 256) || !valid_text(v, 128))
                })
            {
                return Err(error.into());
            }
        }
        for a in self.assignments.iter().filter_map(|r| r.apple.as_ref()) {
            let Some(op) = &a.action else { continue };
            let v = &op.view;
            let source = lists.get(&a.source_id).ok_or(error)?;
            if !busy.insert(a.source_id)
                || v.op_id.is_nil()
                || !ids.insert(v.op_id)
                || !valid_text(&op.version, 128)
                || (op.destination_seen && (!op.issued || v.destination_id.is_none()))
                || a.arrival.is_some()
                || a.pending.is_some()
                || a.issued.is_some()
                || a.details.recurring
                || a.external_id.is_none()
                || a.details.missing_review.is_some()
                || !a.details.conflicts.is_empty()
                || source.calendar_id.is_none()
                || (!op.frozen && source.versions.is_none())
                || !matches!(
                    (v.state.as_str(), op.issued, op.frozen),
                    ("queued", false, false)
                        | ("sent", true, false)
                        | ("review", true, _)
                        | ("review", false, true)
                )
            {
                return Err(error.into());
            }
            match (v.kind.as_str(), v.destination_id) {
                ("delete", None) => {}
                ("move", Some(dest)) if !v.keep_copy && busy.insert(dest) => {
                    let target = lists.get(&dest).ok_or(error)?;
                    if target.calendar_id.is_none()
                        || target.calendar_id == source.calendar_id
                        || (!op.frozen && target.versions.is_none())
                    {
                        return Err(error.into());
                    }
                }
                _ => return Err(error.into()),
            }
        }
        Ok(())
    }
}
