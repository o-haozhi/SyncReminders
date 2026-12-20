use super::{Assignment, Data, Draft, ReminderChoice, Store};
use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use uuid::Uuid;

const RECEIPTS_PER_LIST: usize = 32;
const MAX_ITEMS: usize = 5_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncBatch {
    pub action_capable: bool,
    pub action_versions: BTreeMap<String,String>,
    pub action_results: BTreeMap<Uuid,String>,
    pub field_capable: bool,
    pub create_capable: bool,
    pub create_results: BTreeMap<Uuid, String>,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncItem {
    pub external_id: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<String>,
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
    pub notes: Option<PendingField<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<PendingField<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<PendingField<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<PendingField<(Option<NaiveDate>, Option<NaiveTime>)>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<PendingField<bool>>,
}

pub(crate) mod creation;
pub use creation::{CreationView, ReminderCreate};
mod moves;
mod actions;
pub use actions::{RemoteAction, ReminderAction};
mod conflicts;
pub use conflicts::{ConflictChoice, FieldConflicts, MissingChoice};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AppleDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Uuid>,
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
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub field_editable: bool,
    // Projected from the list for the Windows snapshot.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub suspended: bool,
    #[serde(default)]
    pub pending_fields: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct AppleSource {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) action: Option<actions::Operation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    arrival: Option<moves::Arrival>,
    pub(super) source_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) external_id: Option<String>,
    created_at: Option<DateTime<Utc>>,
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
    #[serde(skip)]
    pub action: Option<ReminderAction>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_confirmed: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub action_unmatched: Vec<Uuid>,
    #[serde(skip)]
    pub creates: Vec<ReminderCreate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "creation::zero")]
    pub create_reviews: usize,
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
    #[serde(default)]
    pub conflicts: usize,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SyncStatus {
    #[serde(default, skip_serializing_if = "creation::zero")]
    pub create_count: usize,
    #[serde(default, skip_serializing_if = "creation::zero")]
    pub create_review_count: usize,
    #[serde(skip)]
    pub calendar_bound: bool,
    #[serde(default)]
    pub two_way: bool,
    #[serde(default)]
    pub pending_count: usize,
    #[serde(default)]
    pub conflict_count: usize,
    #[serde(default)]
    pub missing_count: usize,
    pub source_id: Uuid,
    pub list_name: String,
    pub last_success: DateTime<Utc>,
    pub receipt: SyncReceipt,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SyncSourceState {
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    resolved_actions: VecDeque<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    versions: Option<BTreeMap<String,String>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) field_capable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    create_capable: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) revoked: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    departures: Vec<moves::Departure>,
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

struct LinkPlan {
    preview: LinkPreview,
    matches: HashMap<Uuid, usize>,
    consumed: HashSet<usize>,
}

// One in-memory approval per source. A review covers the whole incoming
// snapshot, including exact matches that aren't displayed as proposed links.
pub(super) struct LinkReview {
    revision: Uuid,
    batch: SyncBatch,
    matches: HashMap<Uuid, usize>,
}

impl LinkReview {
    pub(super) fn unchanged(&self, old: &Data, next: &Data) -> bool {
        // Compare actual rows, since another list's move reconciliation can
        // update this list without advancing its delivery sequence.
        let relevant = |row: &&Assignment| {
            row.apple.as_ref().is_some_and(|a| a.source_id == self.batch.source_id || a.action.as_ref().is_some_and(|op| op.view.destination_id == Some(self.batch.source_id)))
                || self.matches.contains_key(&row.id)
        };
        old.assignments.iter().filter(relevant).eq(next.assignments.iter().filter(relevant))
    }
}

// A creation second is only a fallback for exports without EventKit IDs.
// Mixing anonymous and identified rows at one timestamp is ambiguous.
fn record_timestamp<K: std::hash::Hash + Eq>(
    seen: &mut HashMap<K, bool>, key: K, identified: bool,
) -> bool {
    seen.insert(key, identified).is_none_or(|previous| previous && identified)
}

impl SyncBatch {
    fn merge_string_field(
        &self, pending: &mut Option<PendingField<String>>, issued: Option<&PendingField<String>>,
        baseline: Option<&String>, phone: &String, confirmed: &mut Vec<Uuid>,
    ) -> Option<String> {
        if let Some(edit) = pending {
            if self.can_edit_fields() && self.confirms(edit.op_id) && edit.value == *phone {
                if self.outcomes.is_some() { confirmed.push(edit.op_id); }
                *pending = None;
            } else if !self.can_edit_fields() || !self.observed_issued(issued, phone) {
                return Some(baseline.unwrap_or(phone).clone());
            }
        }
        // Clean rows already hold the current phone value in AppleDetails.
        // Only a pending edit needs a second copy for comparison.
        pending.as_ref().map(|_| phone.clone())
    }

    fn can_edit_fields(&self) -> bool {
        self.field_capable && self.two_way && self.writeback && self.calendar_id.is_some()
    }

    fn confirms(&self, id: Uuid) -> bool {
        self.outcomes.as_ref().is_none_or(|results| matches!(results.get(&id),
            Some(OperationOutcome::Applied | OperationOutcome::AlreadyApplied)))
    }

    fn observed_issued<T: PartialEq>(&self, field: Option<&PendingField<T>>, observed: &T) -> bool {
        field.is_some_and(|p| self.confirms(p.op_id) && p.value == *observed)
    }

    fn validate(&self) -> Result<(), String> {
        if self.items.is_empty() { return Err("empty_list_unverified".into()); }
        if (self.action_capable && !self.can_edit_fields())
            || (!self.action_capable && !(self.action_versions.is_empty() && self.action_results.is_empty()))
            || self.action_versions.len() > MAX_ITEMS || self.action_results.len() > MAX_ITEMS
            || self.action_versions.iter().any(|(k, v)| !valid_text(k, 256) || !valid_text(v, 128))
            || self.action_results.iter().any(|(id, v)| id.is_nil() || !matches!(v.as_str(), "deleted" | "moved" | "review"))
            || self.source_id.is_nil() || self.sequence == 0
            || !valid_text(&self.list_name, 100)
            || self.list_name.trim() != self.list_name
            || self.calendar_id.as_deref().is_some_and(|id| !valid_text(id, 256))
            || !valid_delivery_id(&self.delivery_id)
            || !valid_digest(&self.digest)
            || self.items.len() > MAX_ITEMS
            || (self.field_capable && (!self.can_edit_fields()
                || self.items.iter().any(|row| row.external_id.is_none() || row.notes.contains('\0'))))
        {
            return Err("invalid_snapshot".into());
        }
        let mut timestamps = HashMap::new();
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
            if item.created_at.is_none() && item.external_id.is_none() {
                return Err("invalid_snapshot".into());
            }
            if item.created_at.is_some_and(|time| !record_timestamp(&mut timestamps, time, item.external_id.is_some())) {
                return Err("ambiguous_identity".into());
            }
        }
        if self.action_versions.keys().any(|key| !external_ids.contains(key.as_str())) {
            return Err("invalid_snapshot".into());
        }
        Ok(())
    }
}

pub(super) fn valid_priority(value: &str) -> bool {
    matches!(value, "none" | "low" | "medium" | "high")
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
            && valid_priority(&self.priority)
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
            source_id: None,
            list_name: list_name.to_owned(),
            notes: self.notes.clone(),
            flagged: self.flagged,
            priority: self.priority.clone(),
            tags: self.tags.clone(),
            subtasks: self.subtasks.clone(),
            recurring: self.recurring,
            editable: false, field_editable: false,
            revoked: false,
            suspended: false,
            pending_fields: Vec::new(),
            conflicts: FieldConflicts::default(),
            missing_review: None,
        }
    }
}

pub(super) fn validate_store(data: &Data) -> Result<(), String> {
    data.validate_creations()?;
    data.validate_actions()?;
    let mut sources = HashSet::new();
    for source in &data.sync_sources {
        let mut delivery_ids = HashSet::new();
        let valid = sources.insert(source.status.source_id)
            && !source.status.source_id.is_nil()
            && valid_text(&source.status.list_name, 100)
            && source.calendar_id.as_deref().is_none_or(|id| valid_text(id, 256))
            && (!(source.create_capable || source.field_capable) || (source.two_way && source.calendar_id.is_some() && !source.revoked))
            && moves::valid_history(source)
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
    let mut identities = HashMap::new();
    let mut ext_identities = HashSet::new();
    for item in &data.assignments {
        if let Some(source) = &item.apple {
            let valid_ext = source.external_id.as_deref().is_none_or(|ext_id| {
                valid_text(ext_id, 256) && ext_identities.insert((source.source_id, ext_id))
            });
            let valid_agreed = source.agreed.as_ref().is_none_or(|agreed| {
                valid_text(&agreed.title, 160)
                    && agreed.notes.as_ref().is_none_or(|n| n.len() <= 32768)
                    && agreed.priority.as_deref().is_none_or(valid_priority)
            });
            let valid_pending = source.pending.iter().chain(source.issued.iter()).all(|pending| {
                pending.notes.as_ref().is_none_or(|p| !p.op_id.is_nil() && p.value.len() <= 32768 && !p.value.contains('\0'))
                    && pending.priority.as_ref().is_none_or(|p| !p.op_id.is_nil() && valid_priority(&p.value))
                    && pending.title.as_ref().is_none_or(|p| !p.op_id.is_nil() && valid_text(&p.value, 160))
                    && pending.deadline.as_ref().is_none_or(|p| !p.op_id.is_nil())
                    && pending.completed.as_ref().is_none_or(|p| !p.op_id.is_nil())
            });
            let fields_match = source.pending.as_ref().is_none_or(|pending| {
                pending.notes.as_ref().is_none_or(|p| p.value == source.details.notes
                    && source.agreed.as_ref().is_some_and(|a| a.notes.is_some()))
                && pending.priority.as_ref().is_none_or(|p| p.value == source.details.priority
                    && source.agreed.as_ref().is_some_and(|a| a.priority.is_some()))
            });
            if !fields_match || item.reminder_source.is_some() || !sources.contains(&source.source_id)
                || !source.details.valid()
                || (source.created_at.is_none() && (source.external_id.is_none() || source.arrival.is_some()))
                || !valid_ext
                || !valid_agreed
                || !valid_pending
                || !source.details.conflicts.valid_for(item, source.pending.as_ref())
                || match source.details.missing_review {
                    Some(review) => review.is_nil() || source.external_id.is_none()
                        || source.pending.as_ref().is_none_or(|p| p == &PendingEdits::default())
                        || !source.details.conflicts.is_empty(),
                    None => source.created_at.is_some_and(|time| !record_timestamp(&mut identities,
                        (source.source_id, time), source.external_id.is_some())),
                }
            {
                return Err("Invalid synced reminder in the saved assignment store.".into());
            }
        }
    }
    Ok(())
}

impl Store {
    pub fn disable_field_review(&mut self) {
        self.data.freeze_actions(|_| true);
        for source in &mut self.data.sync_sources {
            source.versions = None;
            source.field_capable = false;
        }
    }

    /// Called on startup and migration. An unavailable registry says nothing
    /// about revocations. Keep this failure outside Data, even across PC saves.
    pub fn initialize_pairings(&mut self, active: Result<HashSet<Uuid>, String>) -> Result<(), String> {
        match active {
            Ok(ids) => self.restrict_pairings(&ids),
            Err(error) => {
                self.pairing_error = Some(format!("{error} Reopen Schoolwork when the registry is available."));
                Ok(())
            }
        }
    }

    pub(super) fn require_pairings(&self) -> Result<(), String> {
        match &self.pairing_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    // The pairing registry is authoritative, including after an interrupted
    // revocation. Only a new authenticated snapshot may restore editability.
    pub fn restrict_pairings(&mut self, active: &HashSet<Uuid>) -> Result<(), String> {
        self.require_pairings()?;
        self.active_pairings.clone_from(active);
        self.disable_pairings(|id| !active.contains(&id))
    }

    /// Called while the registry holds its replacement lock. Shortcut uploads
    /// cannot identify the calendar, even for one-way or revoked sources.
    pub fn prepare_shortcut_replacement(&mut self, id: Uuid) -> Result<(), String> {
        if self.sync_source(id).is_some_and(|source| source.calendar_id.is_some()) {
            return Err("This list is linked to an Apple calendar. Generate a pairing QR and choose the same list in SyncReminders.".into());
        }
        self.reset_pairing_consent(id)
    }

    /// A new credential must opt in independently. Keep the calendar binding,
    /// pending operations, last receipt and move history for this same list.
    pub fn reset_pairing_consent(&mut self, id: Uuid) -> Result<(), String> {
        self.require_pairings()?;
        self.link_reviews.remove(&id);
        if !self.data.sync_sources.iter().any(|s| s.status.source_id == id && (s.two_way || self.data.creations.iter().any(|c| c.source == id && !c.frozen))) {
            return Ok(());
        }
        let mut next = self.data.clone();
        next.freeze_creations(id);
        next.freeze_actions(|source| source == id);
        for source in &mut next.sync_sources {
            if source.status.source_id == id {
                source.versions = None;
                source.create_capable = false;
                source.two_way = false;
                source.field_capable = false;
            }
        }
        self.commit(next)
    }

    pub fn revoke_pairing(&mut self, revoked: Uuid) -> Result<(), String> {
        self.require_pairings()?;
        self.active_pairings.remove(&revoked);
        self.disable_pairings(|id| id == revoked)
    }

    fn disable_pairings(&mut self, revoked: impl Fn(Uuid) -> bool) -> Result<(), String> {
        self.link_reviews.retain(|id, _| !revoked(*id));
        let mut changed = false;
        for source in &mut self.data.sync_sources {
            if !source.revoked && revoked(source.status.source_id) {
                source.revoked = true;
                source.departures.clear();
                source.versions = None;
                source.create_capable = false;
                source.two_way = false;
                source.field_capable = false;
                changed = true;
            }
        }
        for op in &mut self.data.creations { if revoked(op.source) { op.frozen = true; } }
        changed |= self.data.freeze_actions(&revoked);
        changed |= moves::cancel_revoked(&mut self.data, revoked, |id| {
            self.link_reviews.remove(&id);
        });
        if changed {
            self.revision = Uuid::new_v4();
            // Fail closed in memory even if the registry change was the last
            // successful write. Opening the store rechecks it before first use.
            self.write(&self.data).map_err(|e| format!("Could not save pairing permissions. {e}"))?;
        }
        Ok(())
    }

    pub fn sync_status(&self) -> Vec<SyncStatus> {
        let mut statuses: Vec<_> = self.data.sync_sources.iter().map(|source| SyncStatus {
            create_count: 0, create_review_count: 0, calendar_bound: source.calendar_id.is_some(),
            two_way: self.pairing_error.is_none() && source.two_way && source.calendar_id.is_some(),
            pending_count: 0, conflict_count: 0, missing_count: 0,
            ..source.status.clone()
        }).collect();
        let mut index: HashMap<_, _> = statuses.iter_mut().map(|s| (s.source_id, s)).collect();
        for op in &self.data.creations {
            if let Some(status) = index.get_mut(&op.source) { op.count(status); }
        }
        for apple in self.data.assignments.iter().filter_map(|row| row.apple.as_ref()) {
            if let Some(status) = index.get_mut(&apple.source_id) {
                if let Some(op) = &apple.action {
                    if op.view.state == "review" { status.conflict_count += 1; }
                    else { status.pending_count += 1; }
                }
                status.pending_count += usize::from(apple.pending.is_some());
                status.conflict_count += usize::from(!apple.details.conflicts.is_empty());
                status.missing_count += usize::from(apple.details.missing_review.is_some());
            }
        }
        statuses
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

    pub fn preview_sync_links(&mut self, batch: &SyncBatch) -> Result<LinkPreview, String> {
        self.require_pairings()?;
        batch.validate()?;
        let LinkPlan { preview, matches, .. } = self.plan_links(batch);
        self.link_reviews.insert(batch.source_id, LinkReview {
            revision: preview.revision, batch: batch.clone(), matches,
        });
        Ok(preview)
    }

    fn plan_links(&self, batch: &SyncBatch) -> LinkPlan {
        let mut preview = LinkPreview {
            source_id: batch.source_id,
            list_name: batch.list_name.clone(),
            delivery_id: batch.delivery_id.clone(),
            links: Vec::new(),
            ambiguous: Vec::new(),
            revision: Uuid::new_v4(),
        };
        let mut matches = HashMap::new();
        let mut consumed = HashSet::new();
        let incoming_ids: HashMap<_, _> = batch.items.iter().enumerate()
            .filter_map(|(index, item)| Some((item.external_id.as_deref()?, index))).collect();
        for source in self.data.assignments.iter().filter_map(|r| r.apple.as_ref()) {
            if source.action.as_ref().is_some_and(|op| op.view.destination_id == Some(batch.source_id)) {
                if let Some(index) = source.external_id.as_deref().and_then(|id| incoming_ids.get(id)) {
                    consumed.insert(*index);
                }
            }
        }
        let first_sync = self.sync_source(batch.source_id).is_none();
        let list = batch.list_name.to_lowercase();
        let mut unmatched = BTreeMap::<DateTime<Utc>, Vec<&Assignment>>::new();
        let mut pending_times = HashSet::new();

        // Reserve exact identities before considering time-based candidates.
        // Removing one sibling must never claim another created in the same second.
        for row in &self.data.assignments {
            if let Some(source) = row.apple.as_ref().filter(|a| a.source_id == batch.source_id) {
                if let Some(&index) = source.external_id.as_deref().and_then(|id| incoming_ids.get(id)) {
                    matches.insert(row.id, index);
                    consumed.insert(index);
                } else if let Some(time) = source.created_at {
                    if source.action.is_some() || source.pending.is_some() {
                        pending_times.insert(time);
                    } else {
                        unmatched.entry(time).or_default().push(row);
                    }
                }
            } else if first_sync {
                if let Some(legacy) = row.reminder_source.as_ref().filter(|s| s.list == list) {
                    unmatched.entry(legacy.created_at).or_default().push(row);
                }
            }
        }

        // A journaled creation belongs to its PC draft. Never offer a timestamp
        // link to an old reminder that disappeared in the same delivery.
        let proofs = self.data.creation_proofs(batch);
        let mut candidates = HashMap::<DateTime<Utc>, Vec<usize>>::new();
        for (index, item) in batch.items.iter().enumerate() {
            if consumed.contains(&index) || item.external_id.as_deref().is_some_and(|id| proofs.contains(id)) {
                continue;
            }
            let Some(time) = item.created_at else { continue };
            if item.external_id.is_none() && pending_times.contains(&time) {
                // The anonymous item cannot safely confirm or duplicate a pending row.
                if unmatched.contains_key(&time) {
                    preview.ambiguous.push(time.to_rfc3339());
                }
                consumed.insert(index);
            } else {
                candidates.entry(time).or_default().push(index);
            }
        }
        for (time, rows) in unmatched {
            let Some(indices) = candidates.get(&time) else { continue; };
            let ([row], &[index]) = (rows.as_slice(), indices.as_slice()) else {
                preview.ambiguous.push(time.to_rfc3339());
                continue;
            };
            let incoming = &batch.items[index];
            let changed_identity = row.apple.as_ref().is_some_and(|s| s.external_id.is_some())
                && incoming.external_id.is_some();
            if row.apple.is_none() || changed_identity {
                preview.links.push(LinkCandidate {
                    id: row.id,
                    title: row.details.title.clone(),
                    incoming_title: incoming.title.clone(),
                    created_at: time,
                });
            }
            matches.insert(row.id, index);
            consumed.insert(index);
        }
        LinkPlan { preview, matches, consumed }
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
        self.require_pairings()?;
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
        let LinkPlan { preview, matches: mut stored_matches, mut consumed } = self.plan_links(batch);
        if let Some(revision) = approved_revision {
            if self.link_reviews.get(&batch.source_id).is_none_or(|review|
                review.revision != revision || &review.batch != batch || review.matches != stored_matches)
            {
                return Err("link_preview_stale".into());
            }
        }
        if !preview.ambiguous.is_empty() || (!preview.links.is_empty() && approved_revision.is_none()) {
            if self.link_reviews.get(&batch.source_id).is_some_and(|r| r.batch.sequence <= batch.sequence) {
                self.link_reviews.remove(&batch.source_id);
            }
            return Err("link_review_required".into());
        }
        let mut next = self.data.clone();
        let mut invalidate_startup = Vec::new();
        let mut receipt = SyncReceipt {
            action: None, action_confirmed: vec![], action_unmatched: vec![],
            creates: vec![], created: vec![], create_reviews: 0,
            edits: Vec::new(), confirmed: Vec::new(),
            ok: true, receipt: Uuid::new_v4(), delivery_id: batch.delivery_id.clone(),
            added: 0, updated: 0, unchanged: 0, deleted: 0, conflicts: 0,
        };

        next.reconcile_creations(batch, &mut receipt, &mut stored_matches, &mut consumed)?;
        next.assignments.retain_mut(|stored| {
            if stored.apple.as_ref().is_some_and(|a| a.action.is_some()) { return true; }
            let is_this_source = stored.apple.as_ref().is_some_and(|a| a.source_id == batch.source_id);
            let is_legacy = stored.apple.is_none() && stored_matches.contains_key(&stored.id);
            if !is_this_source && !is_legacy {
                return true;
            }

            let Some(&idx) = stored_matches.get(&stored.id) else {
                // If this reminder has pending PC edits, preserve the row and its operations
                if let Some(source) = stored.apple.as_mut().filter(|a| a.pending.is_some()) {
                    if source.details.missing_review.is_none() {
                        source.details.conflicts = FieldConflicts::default();
                        source.details.missing_review = Some(Uuid::new_v4());
                        source.arrival = None;
                        invalidate_startup.push(stored.id);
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

            let agreed_notes = batch.merge_string_field(
                &mut pending.notes, issued.and_then(|p| p.notes.as_ref()),
                previous_agreed.as_ref().and_then(|a| a.notes.as_ref()), &item.notes, &mut receipt.confirmed,
            );
            let agreed_priority = batch.merge_string_field(
                &mut pending.priority, issued.and_then(|p| p.priority.as_ref()),
                previous_agreed.as_ref().and_then(|a| a.priority.as_ref()), &item.priority, &mut receipt.confirmed,
            );
            let pending_opt = if pending == PendingEdits::default() {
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
                notes: agreed_notes, priority: agreed_priority,
                title: agreed_title,
                due_date: agreed_due_date,
                due_time: agreed_due_time,
                completed: agreed_completed,
            };

            let mut meta = item.metadata(&batch.list_name);
            if let Some(pending) = &pending_opt {
                let old = stored.apple.as_ref().map(|source| &source.details.conflicts);
                if let Some(edit) = &pending.notes { meta.notes = edit.value.clone(); }
                if let Some(edit) = &pending.priority { meta.priority = edit.value.clone(); }
                meta.conflicts = FieldConflicts {
                    // Older snapshots can lack exact field values. Never replace
                    // or silently resolve an outstanding decision with one.
                    notes: if batch.can_edit_fields() {
                        batch.field_conflict(pending.notes.as_ref(), agreed.notes.as_ref().unwrap_or(&item.notes),
                            &item.notes, old.and_then(|c| c.notes.as_ref()))
                    } else { old.and_then(|c| c.notes.clone()) },
                    priority: if batch.can_edit_fields() {
                        batch.field_conflict(pending.priority.as_ref(), agreed.priority.as_ref().unwrap_or(&item.priority),
                            &item.priority, old.and_then(|c| c.priority.as_ref()))
                    } else { old.and_then(|c| c.priority.clone()) },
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
                action: None,
                arrival: stored.apple.as_ref().and_then(|a| a.arrival.clone()),
                source_id: batch.source_id,
                external_id,
                created_at: item.created_at,
                details: meta,
                agreed: Some(agreed),
                issued: pending_opt.as_ref().and_then(|pending| {
                    let mut sent = issued?.clone();
                    if pending.notes.is_none() { sent.notes = None; }
                    if pending.priority.is_none() { sent.priority = None; }
                    if pending.title.is_none() { sent.title = None; }
                    if pending.deadline.is_none() { sent.deadline = None; }
                    if pending.completed.is_none() { sent.completed = None; }
                    (sent != PendingEdits::default()).then_some(sent)
                }),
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
            if !consumed.contains(&idx) {
                let agreed = AgreedState {
                    notes: None, priority: None,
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
                        action: None,
                        arrival: None,
                        source_id: batch.source_id,
                        external_id: item.external_id.clone(),
                        created_at: item.created_at,
                        details: meta,
                        agreed: Some(agreed),
                        pending: None,
                        issued: None,
                    }),
                    extra: Default::default(),
                    repeat: Default::default(),
                };
                added.skip_elapsed_reminders(now);
                next.assignments.push(added);
                receipt.added += 1;
            }
        }
        let command = next.reconcile_actions(batch, &mut receipt, approved_revision.is_none());
        let versions = batch.actions_enabled().then(|| batch.action_versions.clone());
        receipt.conflicts = next.assignments.iter().filter_map(|row| row.apple.as_ref())
            .filter(|a| a.source_id == batch.source_id &&
                (!a.details.conflicts.is_empty() || a.details.missing_review.is_some()
                    || a.action.as_ref().is_some_and(|op| op.view.state == "review")))
            .count();
        let status = SyncStatus {
            create_count: 0, create_review_count: 0, calendar_bound: false, two_way: false, pending_count: 0, conflict_count: 0, missing_count: 0,
            source_id: batch.source_id, list_name: batch.list_name.clone(),
            last_success: Utc::now(), receipt: receipt.clone(),
        };
        let delivery = Delivery { sequence: batch.sequence, digest: batch.digest.clone(), receipt: receipt.clone() };
        if let Some(source) = next.sync_sources.iter_mut().find(|source| source.status.source_id == batch.source_id) {
            source.versions = versions;
            source.create_capable = batch.can_create();
            source.field_capable = batch.can_edit_fields();
            source.revoked = false;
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
                resolved_actions: Default::default(), versions,
                field_capable: batch.can_edit_fields(), create_capable: batch.can_create(), revoked: false, departures: Vec::new(),
                status,
                calendar_id: batch.calendar_id.clone(),
                two_way: batch.two_way,
                sequence: batch.sequence,
                deliveries: VecDeque::from([delivery]),
            });
        }
        receipt.action = command;
        moves::reconcile(&self.data, &self.active_pairings, &mut next, batch, now, &mut invalidate_startup);
        next.organizer.apply_apple_list(batch.source_id, &batch.list_name)?;
        // A desktop link approval commits a held snapshot after the phone request
        // has ended. Only a live response can issue pending edits to the phone.
        if approved_revision.is_none() && batch.writeback && batch.two_way && batch.outcomes.is_none() {
            if let Some(calendar_id) = &batch.calendar_id {
                receipt.edits = next.assignments.iter_mut().filter_map(|row| {
                    let apple = row.apple.as_mut()?;
                    if apple.source_id != batch.source_id || apple.details.recurring { return None; }
                    if !stored_matches.contains_key(&row.id) { return None; }
                    let mut deliver = apple.pending.clone()?;
                    let conflicts = &apple.details.conflicts;
                    if !batch.can_edit_fields() || conflicts.notes.is_some() { deliver.notes = None; }
                    if !batch.can_edit_fields() || conflicts.priority.is_some() { deliver.priority = None; }
                    if conflicts.title.is_some() { deliver.title = None; }
                    if conflicts.deadline.is_some() { deliver.deadline = None; }
                    if conflicts.completed.is_some() { deliver.completed = None; }
                    if deliver == PendingEdits::default() { return None; }
                    let mut agreed = apple.agreed.clone()?;
                    if deliver.notes.is_none() { agreed.notes = None; }
                    if deliver.priority.is_none() { agreed.priority = None; }
                    let edit = ReminderEdits {
                        calendar_id: calendar_id.clone(),
                        external_id: apple.external_id.clone()?,
                        agreed,
                        pending: deliver,
                    };
                    // A filtered response cannot cancel a previous in-flight write.
                    let issued = apple.issued.get_or_insert_with(PendingEdits::default);
                    if edit.pending.notes.is_some() { issued.notes = edit.pending.notes.clone(); }
                    if edit.pending.priority.is_some() { issued.priority = edit.pending.priority.clone(); }
                    if edit.pending.title.is_some() { issued.title = edit.pending.title.clone(); }
                    if edit.pending.deadline.is_some() { issued.deadline = edit.pending.deadline.clone(); }
                    if edit.pending.completed.is_some() { issued.completed = edit.pending.completed.clone(); }
                    Some(edit)
                }).collect();
            }
        }
        // Approving a held snapshot returns to the desktop dialog. Only a
        // live phone request can deliver a one-shot creation command.
        if approved_revision.is_none() {
            receipt.creates = next.dispatch_creations(batch);
        }
        self.commit(next)?;
        self.link_reviews.remove(&batch.source_id);
        for id in invalidate_startup {
            self.startup_pending.remove(&id);
        }
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests;
