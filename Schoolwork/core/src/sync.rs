use super::{Assignment, Data, Draft, ReminderChoice, Store};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use uuid::Uuid;

const RECEIPTS_PER_LIST: usize = 32;
const MAX_ITEMS: usize = 5_000;

#[derive(Clone, Debug)]
pub struct SyncBatch {
    pub writeback: bool,
    pub outcomes: Option<BTreeMap<Uuid, OperationOutcome>>,
    pub source_id: Uuid,
    pub list_name: String,
    pub calendar_id: Option<String>,
    pub two_way: bool,
    pub delivery_id: String,
    pub sequence: u64,
    pub digest: String,
    pub items: Vec<SyncItem>,
}

#[derive(Clone, Debug)]
pub struct SyncItem {
    pub external_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub title: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<NaiveTime>,
    pub completed: bool,
    pub notes: String,
    pub flagged: bool,
    pub priority: String,
    pub tags: Vec<String>,
    pub subtasks: Vec<String>,
    pub recurring: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AgreedState {
    pub title: String,
    pub due_date: Option<NaiveDate>,
    pub due_time: Option<NaiveTime>,
    pub completed: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PendingField<T> {
    pub op_id: Uuid,
    pub value: T,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PendingEdits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<PendingField<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<PendingField<(Option<NaiveDate>, Option<NaiveTime>)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<PendingField<bool>>,
}

mod conflicts;
pub use conflicts::{ConflictChoice, FieldConflicts, MissingChoice};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AppleDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_review: Option<Uuid>,
    #[serde(default, skip_serializing_if = "FieldConflicts::is_empty")]
    pub conflicts: FieldConflicts,
    pub list_name: String,
    pub notes: String,
    pub flagged: bool,
    pub priority: String,
    pub tags: Vec<String>,
    pub subtasks: Vec<String>,
    #[serde(default)]
    pub recurring: bool,
    #[serde(default)]
    pub editable: bool,
    #[serde(default)]
    pub pending_fields: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct AppleSource {
    pub(super) source_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) external_id: Option<String>,
    created_at: DateTime<Utc>,
    pub(super) details: AppleDetails,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) agreed: Option<AgreedState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) pending: Option<PendingEdits>,
    // The phone may still commit a previously issued operation while the PC edits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) issued: Option<PendingEdits>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OperationOutcome {
    Applied,
    AlreadyApplied,
    Conflict,
    Unavailable,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderEdits {
    pub calendar_id: String,
    pub external_id: String,
    pub agreed: AgreedState,
    pub pending: PendingEdits,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SyncReceipt {
    // Return commands only with a fresh commit. Cached receipt replays cannot issue writes.
    #[serde(skip)]
    pub edits: Vec<ReminderEdits>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub confirmed: Vec<Uuid>,
    pub ok: bool,
    pub receipt: Uuid,
    pub delivery_id: String,
    pub added: usize,
    pub updated: usize,
    pub unchanged: usize,
    pub deleted: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SyncStatus {
    pub source_id: Uuid,
    pub list_name: String,
    pub last_success: DateTime<Utc>,
    pub receipt: SyncReceipt,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SyncSourceState {
    pub(super) status: SyncStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) calendar_id: Option<String>,
    #[serde(default)]
    pub(super) two_way: bool,
    sequence: u64,
    deliveries: VecDeque<Delivery>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    sequence: u64,
    digest: String,
    receipt: SyncReceipt,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreview {
    pub source_id: Uuid,
    pub list_name: String,
    pub delivery_id: String,
    pub links: Vec<LinkCandidate>,
    pub ambiguous: Vec<String>,
    pub revision: Uuid,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkCandidate {
    pub id: Uuid,
    pub title: String,
    pub incoming_title: String,
    pub created_at: DateTime<Utc>,
}

impl SyncBatch {
    fn confirms(&self, id: Uuid) -> bool {
        self.outcomes.as_ref().is_none_or(|results| matches!(results.get(&id),
            Some(OperationOutcome::Applied | OperationOutcome::AlreadyApplied)))
    }

    fn observed_issued<T: PartialEq>(&self, field: Option<&PendingField<T>>, observed: &T) -> bool {
        field.is_some_and(|p| self.confirms(p.op_id) && p.value == *observed)
    }

    fn validate(&self) -> Result<(), String> {
        if self.items.is_empty() { return Err("empty_list_unverified".into()); }
        if self.source_id.is_nil() || self.sequence == 0
            || !valid_text(&self.list_name, 100)
            || self.list_name.trim() != self.list_name
            || self.calendar_id.as_deref().is_some_and(|id| !valid_text(id, 256))
            || !valid_delivery_id(&self.delivery_id)
            || !valid_digest(&self.digest)
            || self.items.len() > MAX_ITEMS
        {
            return Err("invalid_snapshot".into());
        }
        let mut timestamps = HashSet::new();
        let mut external_ids = HashSet::new();
        for item in &self.items {
            item.draft(&self.list_name, ReminderChoice::Both).validate()
                .map_err(|_| String::from("invalid_snapshot"))?;
            let details = item.metadata(&self.list_name);
            if item.title.trim() != item.title || item.title.contains('\0') || !details.valid() {
                return Err("invalid_snapshot".into());
            }
            if let Some(ref ext_id) = item.external_id {
                if !valid_text(ext_id, 256) {
                    return Err("invalid_snapshot".into());
                }
                if !external_ids.insert(ext_id.as_str()) {
                    return Err("ambiguous_identity".into());
                }
            }
            if !timestamps.insert(item.created_at) {
                return Err("ambiguous_identity".into());
            }
        }
        Ok(())
    }
}

pub(super) fn valid_text(value: &str, max_chars: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max_chars && !value.contains('\0')
}

fn valid_delivery_id(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

impl AppleDetails {
    fn valid(&self) -> bool {
        valid_text(&self.list_name, 100)
            && self.notes.len() <= 32 * 1024
            && matches!(self.priority.as_str(), "none" | "low" | "medium" | "high")
            && self.tags.len() <= 128
            && self.tags.iter().all(|value| valid_text(value, 512))
            && self.subtasks.len() <= 256
            && self.subtasks.iter().all(|value| valid_text(value, 2048))
    }
}

impl SyncItem {
    fn draft(&self, course: &str, reminders: ReminderChoice) -> Draft {
        Draft {
            title: self.title.clone(),
            course: course.to_owned(),
            due_date: self.due_date,
            due_time: self.due_time,
            reminders,
        }
    }

    fn metadata(&self, list_name: &str) -> AppleDetails {
        AppleDetails {
            list_name: list_name.to_owned(),
            notes: self.notes.clone(),
            flagged: self.flagged,
            priority: self.priority.clone(),
            tags: self.tags.clone(),
            subtasks: self.subtasks.clone(),
            recurring: self.recurring,
            editable: false,
            pending_fields: Vec::new(),
            conflicts: FieldConflicts::default(),
            missing_review: None,
        }
    }
}

pub(super) fn validate_store(data: &Data) -> Result<(), String> {
    let mut sources = HashSet::new();
    for source in &data.sync_sources {
        let mut delivery_ids = HashSet::new();
        let valid = sources.insert(source.status.source_id)
            && !source.status.source_id.is_nil()
            && valid_text(&source.status.list_name, 100)
            && source.calendar_id.as_deref().is_none_or(|id| valid_text(id, 256))
            && source.sequence > 0
            && source.deliveries.len() <= RECEIPTS_PER_LIST
            && source.deliveries.back().is_some_and(|delivery| {
                delivery.sequence == source.sequence && delivery.receipt == source.status.receipt
            })
            && source.deliveries.iter().all(|delivery| {
                delivery.sequence > 0 && delivery.sequence <= source.sequence
                    && valid_digest(&delivery.digest)
                    && delivery.receipt.ok
                    && valid_delivery_id(&delivery.receipt.delivery_id)
                    && delivery_ids.insert(&delivery.receipt.delivery_id)
            });
        if !valid { return Err("Invalid sync history in the saved assignment store.".into()); }
    }
    let mut identities = HashSet::new();
    let mut ext_identities = HashSet::new();
    for item in &data.assignments {
        if let Some(source) = &item.apple {
            let valid_ext = source.external_id.as_deref().is_none_or(|ext_id| {
                valid_text(ext_id, 256) && ext_identities.insert((source.source_id, ext_id))
            });
            let valid_agreed = source.agreed.as_ref().is_none_or(|agreed| {
                valid_text(&agreed.title, 160)
            });
            let valid_pending = source.pending.as_ref().is_none_or(|pending| {
                pending.title.as_ref().is_none_or(|p| !p.op_id.is_nil() && valid_text(&p.value, 160))
                    && pending.deadline.as_ref().is_none_or(|p| !p.op_id.is_nil())
                    && pending.completed.as_ref().is_none_or(|p| !p.op_id.is_nil())
            });
            if item.reminder_source.is_some() || !sources.contains(&source.source_id)
                || !source.details.valid()
                || !valid_ext
                || !valid_agreed
                || !valid_pending
                || !source.details.conflicts.valid_for(item, source.pending.as_ref())
                || match source.details.missing_review {
                    Some(review) => review.is_nil() || source.external_id.is_none()
                        || source.pending.as_ref().is_none_or(|p| p == &PendingEdits::default())
                        || !source.details.conflicts.is_empty(),
                    None => !identities.insert((source.source_id, source.created_at)),
                }
            {
                return Err("Invalid synced reminder in the saved assignment store.".into());
            }
        }
    }
    Ok(())
}

impl Store {
    pub fn sync_status(&self) -> Vec<SyncStatus> {
        self.data.sync_sources.iter().map(|source| source.status.clone()).collect()
    }

    pub fn sync_sequence(&self, source_id: Uuid) -> u64 {
        self.sync_source(source_id).map(|source| source.sequence).unwrap_or_default()
    }

    pub(super) fn is_paired_list(&self, list_name: &str) -> bool {
        let name = list_name.trim().to_lowercase();
        self.data.sync_sources.iter().any(|source| source.status.list_name.to_lowercase() == name)
    }

    fn sync_source(&self, source_id: Uuid) -> Option<&SyncSourceState> {
        self.data.sync_sources.iter().find(|source| source.status.source_id == source_id)
    }

    pub fn preview_sync_links(&self, batch: &SyncBatch) -> Result<LinkPreview, String> {
        batch.validate()?;
        Ok(self.legacy_links(batch))
    }

    fn pending_external_ids(&self, source_id: Uuid) -> HashSet<&str> {
        self.data.assignments.iter().filter_map(|row| row.apple.as_ref())
            .filter(|source| source.source_id == source_id && source.pending.is_some())
            .filter_map(|source| source.external_id.as_deref()).collect()
    }

    fn legacy_links(&self, batch: &SyncBatch) -> LinkPreview {
        let mut preview = LinkPreview {
            source_id: batch.source_id,
            list_name: batch.list_name.clone(),
            delivery_id: batch.delivery_id.clone(),
            links: Vec::new(),
            ambiguous: Vec::new(),
            revision: self.revision,
        };
        if self.sync_source(batch.source_id).is_none() {
            let list = batch.list_name.to_lowercase();
            let mut legacy = HashMap::<DateTime<Utc>, Vec<&Assignment>>::new();
            for item in &self.data.assignments {
                if let Some(source) = &item.reminder_source {
                    if source.list == list {
                        legacy.entry(source.created_at).or_default().push(item);
                    }
                }
            }
            for incoming in &batch.items {
                match legacy.get(&incoming.created_at).map(Vec::as_slice) {
                    Some([item]) => preview.links.push(LinkCandidate {
                        id: item.id,
                        title: item.details.title.clone(),
                        incoming_title: incoming.title.clone(),
                        created_at: incoming.created_at,
                    }),
                    Some(_) => preview.ambiguous.push(incoming.created_at.to_rfc3339()),
                    None => {}
                }
            }
            return preview;
        }
        let mut incoming_by_ext_id = HashMap::<&str, &SyncItem>::new();
        let mut incoming_by_timestamp = HashMap::<DateTime<Utc>, &SyncItem>::new();
        for item in &batch.items {
            if let Some(ref ext_id) = item.external_id {
                incoming_by_ext_id.insert(ext_id.as_str(), item);
            }
            incoming_by_timestamp.insert(item.created_at, item);
        }
        let stored_ext_ids: HashSet<&str> = self.data.assignments.iter()
            .filter_map(|item| item.apple.as_ref())
            .filter(|source| source.source_id == batch.source_id)
            .filter_map(|source| source.external_id.as_deref())
            .collect();
        let pending_ids = self.pending_external_ids(batch.source_id);
        for stored in &self.data.assignments {
            let Some(source) = stored.apple.as_ref() else { continue; };
            if source.source_id != batch.source_id { continue; }
            let Some(stored_ext_id) = source.external_id.as_deref() else { continue; };
            if source.pending.is_some() || incoming_by_ext_id.contains_key(stored_ext_id) { continue; }
            if let Some(incoming) = incoming_by_timestamp.get(&source.created_at) {
                if let Some(new_ext_id) = incoming.external_id.as_deref() {
                    // A returning pending reminder already owns its stable phone ID.
                    if pending_ids.contains(new_ext_id) { continue; }
                    if stored_ext_ids.contains(new_ext_id) {
                        preview.ambiguous.push(incoming.created_at.to_rfc3339());
                    } else {
                        preview.links.push(LinkCandidate {
                            id: stored.id,
                            title: stored.details.title.clone(),
                            incoming_title: incoming.title.clone(),
                            created_at: incoming.created_at,
                        });
                    }
                }
            }
        }
        preview
    }

    pub fn apply_sync(&mut self, batch: SyncBatch, now: NaiveDateTime) -> Result<SyncReceipt, String> {
        self.commit_sync(&batch, None, now)
    }

    pub fn approve_sync_links(
        &mut self, batch: &SyncBatch, revision: Uuid, now: NaiveDateTime,
    ) -> Result<SyncReceipt, String> {
        self.commit_sync(batch, Some(revision), now)
    }

    fn commit_sync(
        &mut self, batch: &SyncBatch, approved_revision: Option<Uuid>, now: NaiveDateTime,
    ) -> Result<SyncReceipt, String> {
        batch.validate()?;
        if let Some(source) = self.sync_source(batch.source_id) {
            if let Some(delivery) = source.deliveries.iter()
                .find(|delivery| delivery.receipt.delivery_id == batch.delivery_id)
            {
                return if delivery.digest == batch.digest && delivery.sequence == batch.sequence {
                    Ok(delivery.receipt.clone())
                } else {
                    Err("delivery_conflict".into())
                };
            }
            if source.sequence >= batch.sequence {
                return Err("stale_delivery".into());
            }
            if let Some(bound_cal) = source.calendar_id.as_deref() {
                if batch.calendar_id.as_deref() != Some(bound_cal) {
                    return Err("calendar_mismatch".into());
                }
            }
        }
        let preview = self.legacy_links(batch);
        if approved_revision.is_some_and(|revision| revision != preview.revision) {
            return Err("link_preview_stale".into());
        }
        if !preview.ambiguous.is_empty() || (!preview.links.is_empty() && approved_revision.is_none()) {
            return Err("link_review_required".into());
        }
        let mut next = self.data.clone();
        let approved_links = preview.links.into_iter().map(|link| (link.id, link.created_at)).collect::<HashMap<_, _>>();
        let mut incoming_by_ext_id = HashMap::<&str, usize>::new();
        let mut incoming_by_timestamp = HashMap::<DateTime<Utc>, usize>::new();
        for (idx, item) in batch.items.iter().enumerate() {
            if let Some(ref ext_id) = item.external_id {
                incoming_by_ext_id.insert(ext_id.as_str(), idx);
            }
            incoming_by_timestamp.insert(item.created_at, idx);
        }

        let mut stored_matches = HashMap::<Uuid, usize>::new();
        let mut matched_incoming = HashMap::<usize, Uuid>::new();
        let mut unidentified = HashSet::new();

        let pending_ids = self.pending_external_ids(batch.source_id);
        for stored in &next.assignments {
            let (stored_time, stored_ext_id) = if let Some(source) = stored.apple.as_ref() {
                if source.source_id != batch.source_id { continue; }
                (source.created_at, source.external_id.as_deref())
            } else if let Some(&timestamp) = approved_links.get(&stored.id) {
                (timestamp, None)
            } else {
                continue;
            };

            let match_by_id = stored_ext_id.and_then(|id| incoming_by_ext_id.get(id).copied());
            let match_by_time = incoming_by_timestamp.get(&stored_time).copied();

            let matched_idx = match (match_by_id, match_by_time) {
                (Some(i), Some(j)) if i == j => Some(i),
                (Some(_), Some(_)) => return Err("ambiguous_identity".into()),
                (Some(i), None) => Some(i),
                (None, Some(j)) => {
                    // Never transfer pending edits on a timestamp match. A distinct
                    // incoming reminder gets its own row, even if it shares that time.
                    if stored_ext_id.is_some_and(|id| pending_ids.contains(id)) {
                        if batch.items[j].external_id.is_none() { unidentified.insert(j); }
                        continue;
                    }
                    if batch.items[j].external_id.as_deref().is_some_and(|id| pending_ids.contains(id)) {
                        continue;
                    }
                    if stored_ext_id.is_some() && batch.items[j].external_id.is_some()
                        && !approved_links.contains_key(&stored.id)
                    {
                        return Err("link_review_required".into());
                    }
                    Some(j)
                }
                (None, None) => None,
            };

            if let Some(idx) = matched_idx {
                if matched_incoming.insert(idx, stored.id).is_some() {
                    return Err("ambiguous_identity".into());
                }
                stored_matches.insert(stored.id, idx);
            }
        }

        let mut invalidate_startup = Vec::new();
        let mut receipt = SyncReceipt {
            edits: Vec::new(), confirmed: Vec::new(),
            ok: true, receipt: Uuid::new_v4(), delivery_id: batch.delivery_id.clone(),
            added: 0, updated: 0, unchanged: 0, deleted: 0,
        };

        next.assignments.retain_mut(|stored| {
            let is_this_source = stored.apple.as_ref().is_some_and(|a| a.source_id == batch.source_id);
            let is_legacy = stored.apple.is_none() && approved_links.contains_key(&stored.id);
            if !is_this_source && !is_legacy {
                return true;
            }

            let Some(&idx) = stored_matches.get(&stored.id) else {
                // If this reminder has pending PC edits, preserve the row and its operations
                if let Some(source) = stored.apple.as_mut().filter(|a| a.pending.is_some()) {
                    if source.details.missing_review.is_none() {
                        source.details.conflicts = FieldConflicts::default();
                        source.details.missing_review = Some(Uuid::new_v4());
                        receipt.updated += 1;
                    }
                    return true;
                }
                receipt.deleted += 1;
                invalidate_startup.push(stored.id);
                return false;
            };

            let item = &batch.items[idx];
            let external_id = item.external_id.clone().or_else(|| {
                stored.apple.as_ref().and_then(|a| a.external_id.clone())
            });

            let issued = stored.apple.as_ref().and_then(|a| a.issued.as_ref());
            let previous_agreed = stored.apple.as_ref().and_then(|a| a.agreed.clone());
            let mut pending = stored.apple.as_ref().and_then(|a| a.pending.clone()).unwrap_or_default();
            let title = if let Some(ref p_title) = pending.title {
                if batch.confirms(p_title.op_id) && p_title.value == item.title {
                    if batch.outcomes.is_some() { receipt.confirmed.push(p_title.op_id); }
                    pending.title = None;
                    item.title.clone()
                } else {
                    p_title.value.clone()
                }
            } else {
                item.title.clone()
            };

            let (due_date, due_time) = if let Some(ref p_dl) = pending.deadline {
                if batch.confirms(p_dl.op_id) && p_dl.value == (item.due_date, item.due_time) {
                    if batch.outcomes.is_some() { receipt.confirmed.push(p_dl.op_id); }
                    pending.deadline = None;
                    (item.due_date, item.due_time)
                } else {
                    p_dl.value
                }
            } else {
                (item.due_date, item.due_time)
            };

            let submitted = if let Some(ref p_comp) = pending.completed {
                if batch.confirms(p_comp.op_id) && p_comp.value == item.completed {
                    if batch.outcomes.is_some() { receipt.confirmed.push(p_comp.op_id); }
                    pending.completed = None;
                    item.completed
                } else {
                    p_comp.value
                }
            } else {
                item.completed
            };

            let pending_opt = if pending.title.is_none() && pending.deadline.is_none() && pending.completed.is_none() {
                None
            } else {
                Some(pending)
            };

            // Preserve last agreed value for pending fields during independent phone edits (conflict)
            let agreed_title = if pending_opt.as_ref().is_some_and(|p| p.title.is_some())
                && !batch.observed_issued(issued.and_then(|p| p.title.as_ref()), &item.title) {
                previous_agreed.as_ref().map(|a| a.title.clone()).unwrap_or_else(|| item.title.clone())
            } else {
                item.title.clone()
            };

            let (agreed_due_date, agreed_due_time) = if pending_opt.as_ref().is_some_and(|p| p.deadline.is_some())
                && !batch.observed_issued(issued.and_then(|p| p.deadline.as_ref()), &(item.due_date, item.due_time)) {
                previous_agreed.as_ref().map(|a| (a.due_date, a.due_time)).unwrap_or((item.due_date, item.due_time))
            } else {
                (item.due_date, item.due_time)
            };

            let agreed_completed = if pending_opt.as_ref().is_some_and(|p| p.completed.is_some())
                && !batch.observed_issued(issued.and_then(|p| p.completed.as_ref()), &item.completed) {
                previous_agreed.as_ref().map(|a| a.completed).unwrap_or(item.completed)
            } else {
                item.completed
            };

            let agreed = AgreedState {
                title: agreed_title,
                due_date: agreed_due_date,
                due_time: agreed_due_time,
                completed: agreed_completed,
            };

            let mut meta = item.metadata(&batch.list_name);
            if let Some(pending) = &pending_opt {
                let old = stored.apple.as_ref().map(|source| &source.details.conflicts);
                meta.conflicts = FieldConflicts {
                    title: batch.field_conflict(pending.title.as_ref(), &agreed.title, &item.title,
                        old.and_then(|c| c.title.as_ref())),
                    deadline: batch.field_conflict(pending.deadline.as_ref(),
                        &(agreed.due_date, agreed.due_time), &(item.due_date, item.due_time),
                        old.and_then(|c| c.deadline.as_ref())),
                    completed: batch.field_conflict(pending.completed.as_ref(), &agreed.completed,
                        &item.completed, old.and_then(|c| c.completed.as_ref())),
                };
            }

            let updated_source = AppleSource {
                source_id: batch.source_id,
                external_id,
                created_at: item.created_at,
                details: meta,
                agreed: Some(agreed),
                issued: pending_opt.as_ref().and(issued).cloned(),
                pending: pending_opt,
            };

            let details = Draft {
                title,
                course: stored.details.course.clone(),
                due_date,
                due_time,
                reminders: stored.details.reminders,
            };

            let same_apple = stored.apple.as_ref().is_some_and(|prev| {
                let mut normalized = prev.clone();
                normalized.details.editable = false;
                normalized.details.pending_fields.clear();
                normalized == updated_source
            });

            if stored.details == details && stored.submitted == submitted && same_apple {
                receipt.unchanged += 1;
                return true;
            }

            let deadline_changed = stored.details.deadline() != details.deadline();
            let completion_changed = stored.submitted != submitted;
            stored.details = details;
            stored.submitted = submitted;
            stored.apple = Some(updated_source);
            stored.reminder_source = None;
            if deadline_changed {
                stored.dismissed.clear();
            }
            if deadline_changed || completion_changed {
                stored.skip_elapsed_reminders(now);
                invalidate_startup.push(stored.id);
            }
            receipt.updated += 1;
            true
        });

        for (idx, item) in batch.items.iter().enumerate() {
            if !matched_incoming.contains_key(&idx) && !unidentified.contains(&idx) {
                let agreed = AgreedState {
                    title: item.title.clone(),
                    due_date: item.due_date,
                    due_time: item.due_time,
                    completed: item.completed,
                };
                let meta = item.metadata(&batch.list_name);
                let mut added = Assignment {
                    id: Uuid::new_v4(),
                    details: item.draft("", ReminderChoice::Both),
                    submitted: item.completed,
                    dismissed: HashSet::new(),
                    reminder_source: None,
                    apple: Some(AppleSource {
                        source_id: batch.source_id,
                        external_id: item.external_id.clone(),
                        created_at: item.created_at,
                        details: meta,
                        agreed: Some(agreed),
                        pending: None,
                        issued: None,
                    }),
                    extra: Default::default(),
                };
                added.skip_elapsed_reminders(now);
                next.assignments.push(added);
                receipt.added += 1;
            }
        }
        let status = SyncStatus {
            source_id: batch.source_id, list_name: batch.list_name.clone(),
            last_success: Utc::now(), receipt: receipt.clone(),
        };
        let delivery = Delivery { sequence: batch.sequence, digest: batch.digest.clone(), receipt: receipt.clone() };
        if let Some(source) = next.sync_sources.iter_mut().find(|source| source.status.source_id == batch.source_id) {
            source.status = status;
            if source.calendar_id.is_none() {
                source.calendar_id = batch.calendar_id.clone();
            }
            source.two_way = batch.two_way;
            source.sequence = batch.sequence;
            if source.deliveries.len() == RECEIPTS_PER_LIST { source.deliveries.pop_front(); }
            source.deliveries.push_back(delivery);
        } else {
            next.sync_sources.push(SyncSourceState {
                status,
                calendar_id: batch.calendar_id.clone(),
                two_way: batch.two_way,
                sequence: batch.sequence,
                deliveries: VecDeque::from([delivery]),
            });
        }
        next.organizer.apply_apple_list(batch.source_id, &batch.list_name)?;
        if batch.writeback && batch.two_way && batch.outcomes.is_none() {
            if let Some(calendar_id) = &batch.calendar_id {
                receipt.edits = next.assignments.iter_mut().filter_map(|row| {
                    let apple = row.apple.as_mut()?;
                    if apple.source_id != batch.source_id || apple.details.recurring { return None; }
                    if !stored_matches.contains_key(&row.id) { return None; }
                    let mut deliver = apple.pending.clone()?;
                    let conflicts = &apple.details.conflicts;
                    if conflicts.title.is_some() { deliver.title = None; }
                    if conflicts.deadline.is_some() { deliver.deadline = None; }
                    if conflicts.completed.is_some() { deliver.completed = None; }
                    if deliver == PendingEdits::default() { return None; }
                    let edit = ReminderEdits {
                        calendar_id: calendar_id.clone(),
                        external_id: apple.external_id.clone()?,
                        agreed: apple.agreed.clone()?,
                        pending: deliver,
                    };
                    apple.issued = Some(edit.pending.clone());
                    Some(edit)
                }).collect();
            }
        }
        self.commit(next)?;
        for id in invalidate_startup {
            self.startup_pending.remove(&id);
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests;
