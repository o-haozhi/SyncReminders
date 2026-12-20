#![forbid(unsafe_code)]

mod export;
mod https;
mod identity;
#[cfg(test)]
mod tests;

use schoolwork_core::{SyncBatch, SyncReceipt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Write};
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::sync::{atomic::AtomicBool, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub use https::Listener;
/// Called under the registry lock. Use the supplied active IDs instead of calling Service.
pub type BatchHandler = Arc<dyn Fn(SyncBatch, &HashSet<Uuid>) -> Result<SyncReceipt, String> + Send + Sync>;

const FORMAT_VERSION: u32 = 1;
const TICKET_TTL_SECONDS: u64 = 15 * 60;
const MAX_TICKETS: usize = 256;
const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_PAIRING_CODES: usize = 32;

type ReplacementGuard = Arc<dyn Fn(Uuid) -> Result<(), String> + Send + Sync>;

#[derive(Clone)]
pub struct Service {
    inner: Arc<Inner>,
    field_review: bool,
    before_replace: Option<ReplacementGuard>,
}

struct Inner {
    folder: PathBuf,
    registry: Mutex<Registry>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    version: u32,
    installation: Uuid,
    lists: Vec<Source>,
    #[serde(skip)]
    pairing_codes: HashMap<String, PairingCode>,
}

#[derive(Clone)]
struct PairingCode {
    digest: [u8; 32],
    expires_at: Instant,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairingRequest {
    list_name: String,
    code: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: Uuid,
    name: String,
    token_digest: [u8; 32],
    sequence: u64,
    tickets: Vec<Ticket>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    id: Uuid,
    sequence: u64,
    issued_at: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedList {
    pub source_id: Uuid,
    pub list_name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    pub source_id: Uuid,
    pub list_name: String,
    pub pairing_token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TicketRequest {
    list_name: String,
    pairing_token: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncRequest {
    #[serde(default)]
    writeback: bool,
    #[serde(default)]
    field_capable: bool,
    #[serde(default)]
    action_capable: bool,
    #[serde(default, deserialize_with = "unique_map")]
    action_versions: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "operation_results")]
    action_results: BTreeMap<Uuid, String>,
    #[serde(default)]
    create_capable: bool,
    #[serde(default, deserialize_with = "operation_results")]
    create_results: BTreeMap<Uuid, String>,
    #[serde(default)]
    outcomes: Option<std::collections::BTreeMap<Uuid, schoolwork_core::OperationOutcome>>,
    list_name: String,
    pairing_token: String,
    #[serde(default)]
    calendar_id: Option<String>,
    #[serde(default)]
    two_way: bool,
    delivery_id: Uuid,
    count: usize,
    export: String,
}

// Plain map deserialization silently overwrites repeated operation IDs.
fn operation_results<'de, D: serde::Deserializer<'de>>(input: D) -> Result<BTreeMap<Uuid, String>, D::Error> {
    let results = unique_map::<_, Uuid>(input)?;
    if results.keys().any(Uuid::is_nil) {
        return Err(serde::de::Error::custom("invalid operation ID"));
    }
    Ok(results)
}

fn unique_map<'de, D: serde::Deserializer<'de>, K: Deserialize<'de> + Ord>(
    input: D,
) -> Result<BTreeMap<K, String>, D::Error> {
    struct Results<K>(std::marker::PhantomData<K>);
    impl<'de, K: Deserialize<'de> + Ord> serde::de::Visitor<'de> for Results<K> {
        type Value = BTreeMap<K, String>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a map with unique keys")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut results = BTreeMap::new();
            while let Some((op, id)) = map.next_entry::<K, String>()? {
                if results.len() >= 5000 || results.insert(op, id).is_some() {
                    return Err(serde::de::Error::custom("duplicate key or oversized map"));
                }
            }
            Ok(results)
        }
    }
    input.deserialize_map(Results(std::marker::PhantomData))
}

#[derive(Debug)]
struct Reject(u16, &'static str);

fn valid_identifier(id: &str) -> bool {
    !id.is_empty() && id.trim() == id && id.chars().count() <= 256 && !id.chars().any(char::is_control)
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn time_now() -> Result<u64, Reject> {
    SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|_| Reject(503, "ticket_service_unavailable"))
}

fn write_atomic(path: &Path, body: &[u8]) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other("missing parent"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(body)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

impl Registry {
    fn active_ids(&self) -> HashSet<Uuid> {
        self.lists.iter().filter(|source| source.active()).map(|source| source.id).collect()
    }

    fn read(path: &Path) -> Result<Self, String> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                let registry = Self { version: FORMAT_VERSION, installation: Uuid::new_v4(), lists: Vec::new(), pairing_codes: HashMap::new() };
                registry.write(path)?;
                return Ok(registry);
            }
            Err(_) => return Err("Could not open the iPhone Sync registry.".into()),
        };
        let registry: Self = serde_json::from_reader(BufReader::new(file))
            .map_err(|_| "Could not read the iPhone Sync registry.")?;
        if registry.version != FORMAT_VERSION {
            return Err("This iPhone Sync registry uses another version.".into());
        }
        Ok(registry)
    }

    fn write(&self, path: &Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|_| "Could not encode iPhone Sync configuration.")?;
        write_atomic(path, &bytes).map_err(|_| "Could not save iPhone Sync configuration.".into())
    }
}

fn valid_list_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 512 && !name.chars().any(char::is_control)
}

fn new_secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

impl Source {
    fn authorizes(&self, name: &str, token: &str) -> bool {
        self.active() && self.name == name && token.len() == 64
            && bool::from(self.token_digest.ct_eq(&digest(token.as_bytes())))
    }

    fn active(&self) -> bool {
        self.token_digest != [0; 32]
    }
}

impl Service {
    pub fn open(folder: impl AsRef<Path>) -> Result<Self, String> {
        let folder = folder.as_ref().to_path_buf();
        fs::create_dir_all(&folder).map_err(|_| "Could not initialize iPhone Sync storage.")?;
        let registry = Registry::read(&folder.join("sources.json"))?;
        Ok(Self { inner: Arc::new(Inner { folder, registry: Mutex::new(registry) }), before_replace: None, field_review: false })
    }

    /// Enable negotiated field writeback for an explicit review profile only.
    pub fn with_field_review(&self, enabled: bool) -> Self {
        Self { field_review: enabled, ..self.clone() }
    }

    /// Serialize the desktop consent reset with token rotation and uploads.
    /// Like a batch handler this callback must not re-enter the registry.
    pub fn with_replacement_guard(&self, guard: impl Fn(Uuid) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Self { before_replace: Some(Arc::new(guard)), ..self.clone() }
    }

    fn registry(&self) -> Result<MutexGuard<'_, Registry>, String> {
        self.inner.registry.lock().map_err(|_| "The iPhone Sync registry is unavailable.".into())
    }

    fn path(&self) -> PathBuf {
        self.inner.folder.join("sources.json")
    }

    pub fn list(&self) -> Result<Vec<PairedList>, String> {
        Ok(self.registry()?.lists.iter().filter(|source| source.active()).map(|source| PairedList {
            source_id: source.id,
            list_name: source.name.clone(),
        }).collect())
    }

    /// Keep approval serialized with revocation and replacement. Both clear the
    /// original tickets even if the same source ID is paired again.
    /// The callback must not call back into Service.
    pub fn with_pending_delivery<T>(
        &self, id: Uuid, delivery_id: &str, approve: impl FnOnce(&HashSet<Uuid>) -> Result<T, String>,
    ) -> Result<T, String> {
        let registry = self.registry()?;
        let ticket_id = Uuid::parse_str(delivery_id).map_err(|_| "Invalid delivery ID.")?;
        if !registry.lists.iter().any(|source| source.id == id && source.active()
            && source.tickets.iter().any(|ticket| ticket.id == ticket_id))
        {
            return Err("This review is no longer available. Pair again if needed and run sync again.".into());
        }
        approve(&registry.active_ids())
    }

    pub fn issue_pairing_code(&self, name: &str) -> Result<String, String> {
        let name = name.trim();
        if !valid_list_name(name) {
            return Err("Enter the exact Apple Reminders list name.".into());
        }
        let mut registry = self.registry()?;
        let now = Instant::now();
        registry.pairing_codes.retain(|_, entry| entry.expires_at > now);
        if registry.pairing_codes.len() >= MAX_PAIRING_CODES && !registry.pairing_codes.contains_key(name) {
            return Err("Too many pending pairing codes. Try again after they expire.".into());
        }
        let code = new_secret();
        registry.pairing_codes.insert(name.to_owned(), PairingCode {
            digest: digest(code.as_bytes()), expires_at: now + PAIRING_TTL,
        });
        Ok(code)
    }

    fn redeem_pairing_code(&self, body: &[u8]) -> Result<serde_json::Value, Reject> {
        let request: PairingRequest = serde_json::from_slice(body)
            .map_err(|_| Reject(422, "invalid_pairing_request"))?;
        let mut registry = self.registry().map_err(|_| Reject(503, "pairing_service_unavailable"))?;
        registry.pairing_codes.retain(|_, entry| entry.expires_at > Instant::now());
        let authorized = request.code.len() == 64 && registry.pairing_codes.get(&request.list_name)
            .is_some_and(|entry| bool::from(entry.digest.ct_eq(&digest(request.code.as_bytes()))));
        if !authorized {
            return Err(Reject(409, "pairing_code_invalid_or_expired"));
        }
        let pair = self.activate_pairing(&mut registry, &request.list_name)
            .map_err(|_| Reject(503, "pairing_service_unavailable"))?;
        Ok(serde_json::json!({ "ok": true, "pairing_token": pair.pairing_token }))
    }

    pub fn pair(&self, name: &str) -> Result<Pairing, String> {
        let name = name.trim();
        if !valid_list_name(name) {
            return Err("Enter the exact Apple Reminders list name.".into());
        }
        let mut registry = self.registry()?;
        self.activate_pairing(&mut registry, name)
    }

    fn activate_pairing(&self, registry: &mut Registry, name: &str) -> Result<Pairing, String> {
        let mut next = registry.clone();
        next.pairing_codes.remove(name);
        let token = new_secret();
        let token_digest = digest(token.as_bytes());
        let source_id = if let Some(source) = next.lists.iter_mut().find(|source| source.name == name) {
            // Reset before publishing the new credential. A failed reset
            // leaves the old token in force and the QR available for retry.
            if let Some(guard) = &self.before_replace { guard(source.id)?; }
            source.token_digest = token_digest;
            source.tickets.clear();
            source.id
        } else {
            let source_id = Uuid::new_v4();
            next.lists.push(Source {
                id: source_id, name: name.to_owned(), token_digest, sequence: 0, tickets: Vec::new(),
            });
            source_id
        };
        next.write(&self.path())?;
        *registry = next;
        Ok(Pairing { source_id, list_name: name.to_owned(), pairing_token: token })
    }

    pub fn revoke(&self, source_id: Uuid) -> Result<(), String> {
        let mut registry = self.registry()?;
        let mut next = registry.clone();
        let source = next.lists.iter_mut().find(|source| source.id == source_id)
            .ok_or("This source list is unavailable.")?;
        // Keep the original ID and ordering if the same source is paired again.
        source.token_digest = [0; 32];
        source.tickets.clear();
        next.pairing_codes.remove(&source.name);
        next.write(&self.path())?;
        *registry = next;
        Ok(())
    }

    pub fn start(&self, bind: SocketAddrV4, hostname: &str, handle: BatchHandler) -> Result<Listener, String> {
        let registry = self.registry()?;
        let identity = identity::Identity::open(&self.inner.folder, registry.installation)?;
        drop(registry);
        https::start(self.clone(), bind, hostname, identity, handle)
    }

    fn ticket(&self, body: &[u8]) -> Result<serde_json::Value, Reject> {
        let request: TicketRequest = serde_json::from_slice(body).map_err(|_| Reject(422, "invalid_ticket_request"))?;
        let mut registry = self.registry().map_err(|_| Reject(503, "ticket_service_unavailable"))?;
        let mut next = registry.clone();
        let source = next.lists.iter_mut().find(|source| source.authorizes(&request.list_name, &request.pairing_token))
            .ok_or(Reject(401, "unauthorized"))?;
        let issued_at = time_now()?;
        source.sequence = source.sequence.checked_add(1).ok_or(Reject(503, "ticket_service_unavailable"))?;
        let id = Uuid::new_v4();
        source.tickets.retain(|ticket| issued_at.abs_diff(ticket.issued_at) <= TICKET_TTL_SECONDS);
        if source.tickets.len() >= MAX_TICKETS {
            return Err(Reject(429, "too_many_tickets"));
        }
        source.tickets.push(Ticket { id, sequence: source.sequence, issued_at });
        next.write(&self.path()).map_err(|_| Reject(503, "ticket_service_unavailable"))?;
        *registry = next;
        let mut ticket = serde_json::json!({ "ok": true, "delivery_id": id, "create_capable": true });
        if self.field_review {
            ticket["action_capable"] = serde_json::json!(true);
            ticket["field_capable"] = serde_json::json!(true);
        }
        Ok(ticket)
    }

    fn sync(
        &self,
        body: &[u8],
        handle: &BatchHandler,
        shutdown: &AtomicBool,
    ) -> Result<serde_json::Value, Reject> {
        let request: SyncRequest = serde_json::from_slice(body).map_err(|_| Reject(422, "invalid_snapshot"))?;
        let max_outcomes = if request.field_capable { https::MAX_FIELD_OUTCOMES } else { 15_000 };
        if body.len() > https::MAX_SNAPSHOT_BODY + max_outcomes * 64
            || request.export.len() > https::MAX_SNAPSHOT_BODY
            || (request.outcomes.is_none() && request.create_results.is_empty() && body.len() > https::MAX_SNAPSHOT_BODY)
        {
            return Err(Reject(413, "snapshot_too_large"));
        }
        let registry = self.registry().map_err(|_| Reject(503, "ticket_service_unavailable"))?;
        let source = registry.lists.iter().find(|source| source.authorizes(&request.list_name, &request.pairing_token))
            .ok_or(Reject(401, "unauthorized"))?;
        let now = time_now()?;
        let ticket = source.tickets.iter().find(|ticket| ticket.id == request.delivery_id
            && now.abs_diff(ticket.issued_at) <= TICKET_TTL_SECONDS)
            .ok_or(Reject(409, "expired_or_unknown_ticket"))?;
        if request.count > 5000 {
            return Err(Reject(422, "invalid_count"));
        }
        if (request.action_capable && !request.field_capable)
            || (!request.action_capable && (!request.action_versions.is_empty() || !request.action_results.is_empty()))
        {
            return Err(Reject(422, "invalid_action_capability"));
        }
        if request.field_capable && (!self.field_review || !request.two_way || !request.writeback
            || request.calendar_id.as_deref().is_none_or(|id| !valid_identifier(id)))
        {
            return Err(Reject(422, "invalid_field_capability"));
        }
        let items = export::parse(&request.export, &source.name, request.count, request.field_capable)
            .map_err(|reason| Reject(422, reason))?;
        if items.is_empty() {
            return Err(Reject(409, "empty_list_unverified"));
        }
        if shutdown.load(std::sync::atomic::Ordering::Acquire) {
            return Err(Reject(503, "sync_paused"));
        }
        let mut fingerprint_hasher = Sha256::new();
        fingerprint_hasher.update(request.export.as_bytes());
        fingerprint_hasher.update(&[0]);
        fingerprint_hasher.update(request.calendar_id.as_deref().unwrap_or("").as_bytes());
        fingerprint_hasher.update(&[0]);
        fingerprint_hasher.update(if request.two_way { b"1" } else { b"0" });
        if request.writeback { fingerprint_hasher.update(b"writeback-v1"); }
        if request.field_capable {
            // Only quoted snapshots can round-trip exact notes and require an ID on every row.
            if items.iter().any(|item| item.notes.len() > 32 * 1024 || item.notes.contains('\0'))
            {
                return Err(Reject(422, "invalid_snapshot"));
            }
            fingerprint_hasher.update(b"\0fields-v1\0");
        }
        if let Some(results) = &request.outcomes {
            if !request.writeback || !request.two_way || request.calendar_id.is_none() || results.len() > max_outcomes {
                return Err(Reject(422, "invalid_writeback_results"));
            }
            fingerprint_hasher.update([0]);
            fingerprint_hasher.update(serde_json::to_vec(results).map_err(|_| Reject(422, "invalid_writeback_results"))?);
        }
        if request.create_capable {
            if !request.writeback || !request.two_way
                || request.calendar_id.as_deref().is_none_or(|id| id.trim().is_empty())
            {
                return Err(Reject(422, "invalid_create_capability"));
            }
            // Preserve legacy delivery digests and canonicalize the UUID-keyed map.
            fingerprint_hasher.update(b"\0create-v1\0");
            fingerprint_hasher.update(serde_json::to_vec(&request.create_results)
                .map_err(|_| Reject(422, "invalid_create_result"))?);
        }
        if !request.create_results.is_empty() {
            let mut available: HashSet<_> = items.iter().filter_map(|item| item.external_id.as_deref()).collect();
            if !request.create_capable || request.create_results.len() > items.len()
                || request.create_results.values().any(|id| id.trim().is_empty()
                    || id.chars().count() > 256 || id.chars().any(char::is_control)
                    || !available.remove(id.as_str()))
            {
                return Err(Reject(422, "invalid_create_result"));
            }
        }
        if request.action_capable {
            let ids: HashSet<_> = items.iter().filter_map(|item| item.external_id.as_deref()).collect();
            if ids.len() != items.len() || request.action_versions.iter().any(|(id, version)| {
                !ids.contains(id.as_str()) || !(1..=128).contains(&version.len())
                    || !version.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
            }) {
                return Err(Reject(422, "invalid_action_version"));
            }
            if request.action_results.iter().any(|(id, status)| {
                !matches!(status.as_str(), "deleted" | "moved" | "review")
                    || request.create_results.contains_key(id)
                    || request.outcomes.as_ref().is_some_and(|results| results.contains_key(id))
            }) {
                return Err(Reject(422, "invalid_action_result"));
            }
            fingerprint_hasher.update(b"\0actions-v1\0");
            fingerprint_hasher.update(serde_json::to_vec(&(&request.action_versions, &request.action_results))
                .map_err(|_| Reject(422, "invalid_action_result"))?);
        }
        let fingerprint: String = fingerprint_hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect();
        let result = handle(SyncBatch {
            writeback: request.writeback,
            field_capable: request.field_capable,
            action_capable: request.action_capable,
            action_versions: request.action_versions,
            action_results: request.action_results,
            create_capable: request.create_capable,
            create_results: request.create_results,
            outcomes: request.outcomes,
            source_id: source.id,
            list_name: source.name.clone(),
            calendar_id: request.calendar_id,
            two_way: request.two_way,
            delivery_id: ticket.id.to_string(),
            sequence: ticket.sequence,
            digest: fingerprint,
            items,
        }, &registry.active_ids()).map_err(|error| match error.as_str() {
            "link_review_required" => Reject(409, "link_review_required"),
            "link_preview_stale" => Reject(409, "link_preview_stale"),
            "calendar_mismatch" => Reject(409, "calendar_mismatch"),
            "delivery_conflict" => Reject(409, "delivery_conflict"),
            "stale_delivery" => Reject(409, "stale_delivery"),
            "ambiguous_identity" => Reject(409, "ambiguous_identity"),
            "invalid_create_result" => Reject(422, "invalid_create_result"),
            "invalid_action_result" => Reject(422, "invalid_action_result"),
            "invalid_action_version" => Reject(422, "invalid_action_version"),
            "invalid_action_capability" => Reject(422, "invalid_action_capability"),
            "invalid_snapshot" => Reject(422, "invalid_snapshot"),
            _ => Reject(503, "assignment_store_unavailable"),
        })?;
        let mut response = serde_json::json!({
            "ok": result.ok,
            "delivery_id": result.delivery_id,
            "receipt": result.receipt,
            "added": result.added,
            "updated": result.updated,
            "unchanged": result.unchanged,
            "deleted": result.deleted,
            "edits": result.edits,
            "confirmed": result.confirmed,
            "conflicts": result.conflicts,
        });
        if request.create_capable {
            response["creates"] = serde_json::json!(result.creates);
            response["created"] = serde_json::json!(result.created);
            response["create_reviews"] = serde_json::json!(result.create_reviews);
        }
        if request.action_capable {
            response["action"] = serde_json::json!(result.action);
            response["action_confirmed"] = serde_json::json!(result.action_confirmed);
            response["action_unmatched"] = serde_json::json!(result.action_unmatched);
        }
        Ok(response)
    }
}
