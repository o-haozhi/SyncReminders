use crate::{sync_reminders, Assignments};
use schoolwork_core::{local_now, LinkPreview, Store, SyncBatch, SyncReceipt};
use schoolwork_sync_server::{Listener, Service};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::{AppHandle, Emitter, Manager, State};
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize)]
struct Configuration {
    enabled: bool,
    hostname: String,
    address: String,
    interface: Option<String>,
    port: u16,
}

impl Default for Configuration {
    fn default() -> Self {
        let hostname = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .map(|name| format!("{}.local", name.split('.').next().unwrap_or("").to_lowercase()))
            .unwrap_or_default();
        Self { enabled: false, hostname, address: String::new(), interface: None, port: 8443 }
    }
}

struct Control {
    configuration: Configuration,
    configuration_error: Option<String>,
    listener: Option<Listener>,
    message: String,
}

struct Pending {
    batch: SyncBatch,
    preview: LinkPreview,
}

pub(crate) struct SyncState {
    field_review: bool,
    configuration_path: PathBuf,
    service: Result<Service, String>,
    control: Mutex<Control>,
    pending: Mutex<BTreeMap<Uuid, Pending>>,
    v3_path: PathBuf,
    v2_path: PathBuf,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Settings {
    enabled: bool,
    listening: bool,
    message: String,
    hostname: String,
    address: String,
    port: u16,
    certificate_path: Option<String>,
    sources: Vec<Source>,
    last: Vec<SyncResult>,
    pending: Vec<PendingView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Source {
    id: Uuid,
    name: String,
}

#[derive(Serialize)]
pub(crate) struct Pair {
    id: Uuid,
    name: String,
    token: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncResult {
    source_id: Uuid,
    list_name: String,
    calendar_bound: bool,
    two_way: bool,
    pending_count: usize,
    conflict_count: usize,
    missing_count: usize,
    create_count: usize,
    create_review_count: usize,
    receipt: ReceiptView,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReceiptView {
    #[serde(flatten)]
    value: SyncReceipt,
    committed_at: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PendingView {
    source_id: Uuid,
    list_name: String,
    delivery_id: String,
    revision: Uuid,
    matches_count: usize,
    detail: String,
}

impl SyncState {
    pub(crate) fn open(folder: PathBuf, v3_path: PathBuf, v2_path: PathBuf, field_review: bool) -> Self {
        let configuration_path = folder.join("iphone-sync.json");
        let loaded = read_configuration(&configuration_path);
        let (configuration, configuration_error) = match loaded {
            Ok(configuration) => (configuration, None),
            Err(error) => (Configuration::default(), Some(error)),
        };
        Self {
            field_review,
            configuration_path,
            service: Service::open(folder.join("iphone-pairing"))
                .map(|service| service.with_field_review(field_review)),
            control: Mutex::new(Control { configuration, configuration_error, listener: None, message: String::new() }),
            pending: Mutex::new(BTreeMap::new()), v3_path, v2_path,
        }
    }

    pub(crate) fn is_review_profile(&self) -> bool {
        self.field_review
    }

    pub(crate) fn active_sources(&self) -> Result<std::collections::HashSet<Uuid>, String> {
        Ok(self.service()?.list()?.into_iter().map(|source| source.source_id).collect())
    }

    fn control(&self) -> Result<MutexGuard<'_, Control>, String> {
        self.control.lock().map_err(|_| "Sync settings are unavailable. Reopen Schoolwork.".into())
    }

    fn pending(&self) -> Result<MutexGuard<'_, BTreeMap<Uuid, Pending>>, String> {
        self.pending.lock().map_err(|_| "Sync review is unavailable. Reopen Schoolwork.".into())
    }

    fn service(&self) -> Result<&Service, String> {
        self.service.as_ref().map_err(Clone::clone)
    }
}

fn read_configuration(path: &Path) -> Result<Configuration, String> {
    match File::open(path) {
        Ok(file) => serde_json::from_reader(file).map_err(|_| "Saved sync settings are invalid. Save Settings to reset them.".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Configuration::default()),
        Err(_) => Err("Could not read saved sync settings.".into()),
    }
}

fn write_configuration(path: &Path, configuration: &Configuration) -> Result<(), String> {
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let folder = path.parent().ok_or("settings directory unavailable")?;
        fs::create_dir_all(folder)?;
        let file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(file.as_file(), configuration)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    })();
    result.map_err(|_| "Could not save the iPhone Sync settings.".into())
}

fn eligible(address: Ipv4Addr) -> bool {
    address.is_private() || (address.is_loopback() && std::env::var_os("SCHOOLWORK_TEST_DATA_DIR").is_some())
}

fn current_address(configuration: &Configuration) -> Result<Ipv4Addr, String> {
    let preferred = configuration.address.parse::<Ipv4Addr>()
        .map_err(|_| "Enter the PC’s private Wi-Fi IPv4 address.".to_string())?;
    let interfaces = if_addrs::get_if_addrs().map_err(|_| "Windows could not list network interfaces.".to_string())?;
    let mut candidates = interfaces.iter().filter_map(|network| match network.ip() {
        IpAddr::V4(address) if eligible(address)
            && configuration.interface.as_ref().is_none_or(|name| *name == network.name) => Some(address),
        _ => None,
    });
    if candidates.clone().any(|address| address == preferred) {
        return Ok(preferred);
    }
    if configuration.interface.is_some() {
        if let (Some(address), None) = (candidates.next(), candidates.next()) {
            return Ok(address);
        }
    }
    Err("The selected Wi-Fi address is unavailable. Check the network or update Settings.".into())
}

fn pairing_service(
    app: &AppHandle,
    service: &Service,
    prepare: fn(&mut Store, Uuid) -> Result<(), String>,
) -> Service {
    let handle = app.clone();
    service.with_replacement_guard(move |id| {
        handle.state::<Assignments>().write(|store| prepare(store, id))?;
        handle.state::<SyncState>().pending()?.remove(&id);
        after_change(&handle);
        Ok(())
    })
}

fn begin_listener(app: &AppHandle, service: &Service, target: SocketAddrV4, hostname: &str) -> Result<Listener, String> {
    let handle = app.clone();
    pairing_service(app, service, Store::reset_pairing_consent).start(target, hostname, Arc::new(move |batch, active| apply_from_phone(&handle, batch, active)))
}

fn apply_from_phone(app: &AppHandle, batch: SyncBatch, active: &std::collections::HashSet<Uuid>) -> Result<SyncReceipt, String> {
    let sync = app.state::<SyncState>();
    let assignments = app.state::<Assignments>();
    let result = assignments.write(|store| {
        store.restrict_pairings(active)?;
        match store.apply_sync(batch.clone(), local_now()) {
            Err(error) if error == "link_review_required" => {
                let mut pending = sync.pending()?;
                if pending.get(&batch.source_id).is_none_or(|current| current.batch.sequence <= batch.sequence) {
                    let preview = store.preview_sync_links(&batch)?;
                    pending.insert(batch.source_id, Pending { batch: batch.clone(), preview });
                }
                Err(error)
            }
            result => result,
        }
    });
    if result.is_ok() {
        let mut pending = sync.pending()?;
        if pending.get(&batch.source_id).is_some_and(|current| current.batch.sequence <= batch.sequence) {
            pending.remove(&batch.source_id);
        }
        drop(pending);
        after_change(app);
    }
    result
}

fn after_change(app: &AppHandle) {
    sync_reminders(app);
    let _ = app.emit("schoolwork-sync-committed", ());
}

pub(crate) fn refresh_listener(app: &AppHandle) {
    let state = app.state::<SyncState>();
    let Ok(mut control) = state.control() else { return };
    if let Err(error) = state.service().and_then(Service::list) {
        control.listener = None;
        control.message = error;
        return;
    }
    if !control.configuration.enabled {
        control.listener = None;
        control.message = control.configuration_error.clone().unwrap_or_else(|| "iPhone Sync is paused.".into());
        return;
    }
    let result = current_address(&control.configuration)
        .map(|address| SocketAddrV4::new(address, control.configuration.port));
    match result {
        Ok(target) if control.listener.as_ref().is_some_and(|listener| {
            listener.address() == target && listener.is_running()
        }) => {}
        Ok(target) => {
            control.listener = None;
            let result = state.service().and_then(|service| begin_listener(app, service, target, &control.configuration.hostname));
            match result {
                Ok(listener) => {
                    control.listener = Some(listener);
                    control.message = "Listening for iPhone sync.".into();
                }
                Err(error) => control.message = error,
            }
        }
        Err(error) => {
            control.listener = None;
            control.message = error;
        }
    }
}

#[tauri::command]
pub(crate) fn sync_settings(app: AppHandle) -> Result<Settings, String> {
    let state = app.state::<SyncState>();
    let control = state.control()?;
    let listener = control.listener.as_ref();
    // An unavailable registry must not make retained lists look revoked.
    let sources = state.service()?.list()?.into_iter().map(|source| Source {
        id: source.source_id, name: source.list_name,
    }).collect();
    let last = app.state::<Assignments>().read(Store::sync_status)?.into_iter().map(|status| SyncResult {
        source_id: status.source_id, list_name: status.list_name,
        calendar_bound: status.calendar_bound,
        two_way: status.two_way,
        pending_count: status.pending_count,
        conflict_count: status.conflict_count,
        missing_count: status.missing_count,
        create_count: status.create_count,
        create_review_count: status.create_review_count,
        receipt: ReceiptView { value: status.receipt, committed_at: status.last_success.to_rfc3339() },
    }).collect();
    let pending = state.pending()?.values().map(|entry| {
        let preview = &entry.preview;
        let detail = preview.links.iter().map(|link| format!("{} → {}", link.title, link.incoming_title))
            .chain(preview.ambiguous.iter().cloned()).collect::<Vec<_>>().join("\n");
        PendingView { source_id: preview.source_id, list_name: preview.list_name.clone(),
            delivery_id: preview.delivery_id.clone(), revision: preview.revision,
            matches_count: if preview.ambiguous.is_empty() { preview.links.len() } else { 0 }, detail }
    }).collect();
    let message = match listener.and_then(Listener::last_error) {
        Some("listener_failed") => "The listener stopped. Schoolwork will try to reconnect.".into(),
        Some("certificate_renewal_failed") => "Schoolwork could not renew the server certificate. Check its signing key.".into(),
        Some("empty_list_unverified") => "The last list was empty. Windows kept its previous copy. Check the list on iPhone and retry.".into(),
        Some("link_review_required") => "Review the legacy matches before applying this sync.".into(),
        Some("unauthorized") => "The last request could not authenticate. Check the list on iPhone and pair it again if needed.".into(),
        Some(code) => format!("The last connection reported {}.", code.replace('_', " ")),
        None => control.message.clone(),
    };
    Ok(Settings {
        enabled: control.configuration.enabled,
        listening: listener.is_some_and(Listener::is_running),
        message,
        hostname: control.configuration.hostname.clone(),
        address: listener.map(|current| current.address().ip().to_string()).unwrap_or_else(|| control.configuration.address.clone()),
        port: control.configuration.port,
        certificate_path: listener.map(|current| current.certificate_path().to_string_lossy().into_owned()),
        sources, last, pending,
    })
}

#[tauri::command]
pub(crate) fn configure_sync(app: AppHandle, enabled: bool, hostname: String, address: String, port: u16) -> Result<Settings, String> {
    let state = app.state::<SyncState>();
    state.service()?.list()?;
    {
        let mut control = state.control()?;
        let mut configuration = control.configuration.clone();
        configuration.enabled = enabled;
        if enabled {
            let address: Ipv4Addr = address.trim().parse().map_err(|_| "Enter a private Wi-Fi IPv4 address.")?;
            if port == 0 || !eligible(address) {
                return Err("Use a private Wi-Fi IPv4 address and a port between 1 and 65535.".into());
            }
            let hostname = hostname.trim().to_ascii_lowercase();
            let host = hostname.strip_suffix(".local").unwrap_or("");
            if host.is_empty() || host.len() > 63 || host.starts_with('-') || host.ends_with('-')
                || !host.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            {
                return Err("Use the PC’s reachable .local hostname.".into());
            }
            let selected = if_addrs::get_if_addrs().map_err(|_| "Windows could not list network interfaces.")?
                .into_iter().find(|interface| interface.ip() == IpAddr::V4(address))
                .ok_or("That IPv4 address does not belong to an active PC interface.")?;
            configuration.hostname = hostname;
            configuration.address = address.to_string();
            configuration.interface = Some(selected.name);
            configuration.port = port;
        }
        write_configuration(&state.configuration_path, &configuration)?;
        let original = &control.configuration;
        if !enabled || original.hostname != configuration.hostname || original.port != configuration.port
            || original.address != configuration.address
        {
            control.listener = None;
        }
        control.configuration = configuration;
        control.configuration_error = None;
    }
    refresh_listener(&app);
    sync_settings(app)
}

#[tauri::command]
pub(crate) fn pair_source(app: AppHandle, state: State<'_, SyncState>, name: String) -> Result<Pair, String> {
    let pair = pairing_service(&app, state.service()?, Store::prepare_shortcut_replacement).pair(name.trim())?;
    Ok(Pair { id: pair.source_id, name: pair.list_name, token: pair.pairing_token })
}

#[tauri::command]
pub(crate) fn issue_companion_pairing(state: State<'_, SyncState>, name: String) -> Result<serde_json::Value, String> {
    let control = state.control()?;
    let listener = control.listener.as_ref().filter(|listener| listener.is_running())
        .ok_or("Enable iPhone Sync before generating a pairing code.")?;
    let certificate = std::fs::read(listener.certificate_path())
        .map_err(|_| "Could not read the Schoolwork receiver certificate.")?;
    let name = name.trim();
    let code = state.service()?.issue_pairing_code(name)?;
    Ok(serde_json::json!({
        "host": listener.address().ip().to_string(),
        "port": listener.address().port(),
        "list": name,
        "code": code,
        "certificate": certificate,
    }))
}

#[tauri::command]
pub(crate) fn revoke_source(app: AppHandle, state: State<'_, SyncState>, id: Uuid) -> Result<(), String> {
    state.service()?.revoke(id)?;
    let result = app.state::<Assignments>().write(|store| {
        let revoked = store.revoke_pairing(id);
        state.pending()?.remove(&id);
        revoked
    });
    after_change(&app);
    result
}

#[tauri::command]
pub(crate) fn accept_sync_links(app: AppHandle, id: Uuid, delivery_id: String, revision: Uuid) -> Result<(), String> {
    let state = app.state::<SyncState>();
    let assignments = app.state::<Assignments>();
    state.service()?.with_pending_delivery(id, &delivery_id, |active| {
        assignments.write(|store| {
            store.restrict_pairings(active)?;
            let mut pending = state.pending()?;
            let entry = pending.get(&id).ok_or("Sync again from the iPhone app or Shortcut to refresh this review.")?;
            if entry.preview.delivery_id != delivery_id || entry.preview.revision != revision {
                return Err("This review changed. Review the latest matches before approving.".into());
            }
            store.approve_sync_links(&entry.batch, revision, local_now()).map_err(|error| {
                if error == "link_preview_stale" {
                    "Your assignments changed. Sync again from the iPhone app or Shortcut to refresh this review.".into()
                } else {
                    error
                }
            })?;
            pending.remove(&id);
            Ok(())
        })
    })?;
    after_change(&app);
    Ok(())
}

#[tauri::command]
pub(crate) fn migrate_v2(app: AppHandle) -> Result<schoolwork_core::Snapshot, String> {
    let sync = app.state::<SyncState>();
    let assignments = app.state::<Assignments>();
    // Uploads acquire the registry before the assignment store.
    let active = sync.active_sources();
    let mut current = assignments.get()?;
    if !sync.v2_path.is_file() {
        return Err("No Schoolwork 2.4.2 assignment file was found.".into());
    }
    if sync.v3_path.exists() {
        return Err("Schoolwork 3 already has data. Rehearse the upgrade in a new test data folder.".into());
    }
    let mut migrated = Store::open_or_migrate(sync.v3_path.clone(), Some(&sync.v2_path))?;
    let now = local_now();
    if !sync.is_review_profile() {
        migrated.disable_field_review();
    }
    migrated.initialize_pairings(active)?;
    migrated.check_on_launch(now);
    let snapshot = migrated.snapshot(now);
    *current = Ok(migrated);
    drop(current);
    after_change(&app);
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_registry_is_not_an_empty_active_set() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let open = || SyncState::open(root.to_owned(), root.join("store.json"), root.join("legacy.json"), false);
        let registry = root.join("iphone-pairing").join("sources.json");
        assert!(open().active_sources().unwrap().is_empty());
        let empty = fs::read(&registry).unwrap();
        fs::write(&registry, b"invalid").unwrap();
        assert!(open().active_sources().is_err());
        assert_eq!(fs::read(&registry).unwrap(), b"invalid");
        fs::write(&registry, empty).unwrap();
        assert!(open().active_sources().unwrap().is_empty());
    }
}
