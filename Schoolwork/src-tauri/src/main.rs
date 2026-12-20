#![forbid(unsafe_code)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use schoolwork_core::{local_now, AssignmentExtra, ConflictChoice, MissingChoice, Draft, EditContext, ImportChoice, ImportPreview, OrganizeAction, ReminderToken, Snapshot, Store};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, State, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use uuid::Uuid;
mod sync_integration;
use sync_integration::{accept_sync_links, configure_sync, migrate_v2, pair_source, issue_companion_pairing, revoke_source, sync_settings};

struct Assignments(Mutex<Result<Store, String>>);

impl Assignments {
    fn get(&self) -> Result<MutexGuard<'_, Result<Store, String>>, String> {
        self.0.lock().map_err(|_| "The assignment store is unavailable. Reopen Schoolwork.".into())
    }

    fn read<T>(&self, action: impl FnOnce(&Store) -> T) -> Result<T, String> {
        let guard = self.get()?;
        guard.as_ref().map(action).map_err(String::clone)
    }

    fn write<T>(&self, action: impl FnOnce(&mut Store) -> Result<T, String>) -> Result<T, String> {
        let mut guard = self.get()?;
        let store = guard.as_mut().map_err(|error| error.clone())?;
        action(store)
    }
}

#[tauri::command]
fn snapshot(state: State<'_, Assignments>) -> Result<Snapshot, String> {
    state.read(|store| store.snapshot(local_now()))
}

#[tauri::command]
fn save(
    app: AppHandle, state: State<'_, Assignments>, id: Option<Uuid>, details: Draft,
    extra: Option<AssignmentExtra>, context: Option<EditContext>,
) -> Result<Snapshot, String> {
    state.write(|store| store.save_edit(id, details, extra, context, local_now()))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn queue_remote_action(
    app: AppHandle, state: State<'_, Assignments>, id: Uuid, revision: Uuid,
    kind: String, destination_id: Option<Uuid>, keep_copy: bool,
) -> Result<Snapshot, String> {
    let sync = app.state::<sync_integration::SyncState>();
    if !sync.is_review_profile() {
        return Err("Apple deletes and moves require an isolated review profile.".into());
    }
    // The store verifies the revision captured when the confirmation opened.
    state.write(|store| store.queue_remote_action(id, revision, &kind, destination_id, keep_copy))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn resolve_remote_action(
    app: AppHandle, state: State<'_, Assignments>, id: Uuid, op_id: Uuid, choice: String,
) -> Result<Snapshot, String> {
    // Local recovery cannot issue an EventKit operation.
    state.write(|store| store.resolve_remote_action(id, op_id, &choice))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn queue_creation(
    app: AppHandle, state: State<'_, Assignments>, details: Draft, extra: AssignmentExtra,
) -> Result<Snapshot, String> {
    state.write(|store| store.queue_creation(details, extra, local_now()))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn resolve_creation(
    app: AppHandle, state: State<'_, Assignments>, id: Uuid, op_id: Uuid,
    choice: String, target_id: Option<Uuid>,
) -> Result<Snapshot, String> {
    state.write(|store| store.resolve_creation(id, op_id, &choice, target_id, local_now()))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn organize(state: State<'_, Assignments>, action: OrganizeAction) -> Result<Snapshot, String> {
    state.write(|store| store.organize(action))?;
    snapshot(state)
}

#[tauri::command]
fn set_submitted(app: AppHandle, state: State<'_, Assignments>, id: Uuid, submitted: bool) -> Result<Snapshot, String> {
    state.write(|store| store.set_submitted(id, submitted))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn resolve_sync_conflict(
    app: AppHandle, state: State<'_, Assignments>, id: Uuid, conflict_id: Uuid, choice: ConflictChoice,
) -> Result<Snapshot, String> {
    state.write(|store| store.resolve_sync_conflict(id, conflict_id, choice, local_now()))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn resolve_missing_reminder(
    app: AppHandle, state: State<'_, Assignments>, id: Uuid, review_id: Uuid, choice: MissingChoice,
) -> Result<Snapshot, String> {
    state.write(|store| store.resolve_missing_reminder(id, review_id, choice))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn delete_assignment(app: AppHandle, state: State<'_, Assignments>, id: Uuid) -> Result<Snapshot, String> {
    state.write(|store| store.delete(id))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn preview_apple_reminders(state: State<'_, Assignments>, list: String, content: String) -> Result<ImportPreview, String> {
    state.read(|store| store.preview_reminders(&list, &content))?
}

#[tauri::command]
fn import_apple_reminders(
    app: AppHandle,
    state: State<'_, Assignments>,
    list: String,
    content: String,
    revision: Uuid,
    choices: Vec<ImportChoice>,
) -> Result<Snapshot, String> {
    state.write(|store| store.import_reminders(&list, &content, revision, choices, local_now()))?;
    sync_reminders(&app);
    snapshot(state)
}

#[tauri::command]
fn dismiss_reminders(app: AppHandle, state: State<'_, Assignments>, tokens: Vec<ReminderToken>, open: bool) -> Result<Snapshot, String> {
    state.write(|store| store.dismiss(&tokens, local_now()))?;
    sync_reminders(&app);
    if open {
        show_main(&app);
    }
    snapshot(state)
}

#[tauri::command]
fn autostart_status(app: AppHandle) -> Result<bool, String> {
    app.autolaunch().is_enabled().map_err(|error| error.to_string())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let settings = app.autolaunch();
    if enabled {
        settings.enable()
    } else {
        settings.disable()
    }.map_err(|error| format!("Could not change reminders at sign-in. {error}"))?;
    autostart_status(app)
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn sync_reminders(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || update_reminder_window(&handle));
}

fn update_reminder_window(app: &AppHandle) {
    let Ok(due) = app.state::<Assignments>().read(|store| store.has_due(local_now())) else { return };
    let Some(window) = app.get_webview_window("reminder") else { return };
    match (due, window.is_visible()) {
        (true, Ok(false)) => {
            let _ = window.show();
        }
        (false, Ok(true)) => {
            let _ = window.hide();
        }
        _ => {}
    }
}

// The review switch must never enable writes for the normal profile,
// including when a test path aliases it through a junction or "..".
fn separate_profile(test: Option<&std::path::Path>, normal: &std::path::Path) -> bool {
    let Some(test) = test.filter(|path| path.is_absolute()) else { return false; };
    let Ok(test) = test.canonicalize() else { return false; };
    if !test.is_dir() { return false; }
    match normal.canonicalize() {
        Ok(normal) => normal != test,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

#[test]
fn review_requires_an_existing_separate_profile() {
    let temp = tempfile::tempdir().unwrap();
    let normal = temp.path();
    let profile = normal.join("test");
    assert!(!separate_profile(None, normal));
    assert!(!separate_profile(Some(normal), normal));
    assert!(!separate_profile(Some(&profile), normal));
    std::fs::create_dir(&profile).unwrap();
    assert!(separate_profile(Some(&profile), normal));
    assert!(!separate_profile(Some(&profile.join("..")), normal));
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|arg| arg == "--background") {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .invoke_handler(tauri::generate_handler![
            snapshot, save, organize, set_submitted, resolve_sync_conflict, resolve_missing_reminder, delete_assignment, preview_apple_reminders, import_apple_reminders,
            queue_remote_action, resolve_remote_action, queue_creation, resolve_creation, dismiss_reminders, autostart_status, set_autostart,
            accept_sync_links, configure_sync, migrate_v2, pair_source, issue_companion_pairing, revoke_source, sync_settings
        ])
        .setup(|app| {
            let local_data = app.path().local_data_dir()?;
            let test_folder = std::env::var_os("SCHOOLWORK_TEST_DATA_DIR").map(std::path::PathBuf::from);
            let v2_path = std::env::var_os("SCHOOLWORK_V2_DATA_FILE").map(std::path::PathBuf::from)
                .unwrap_or_else(|| match &test_folder {
                    Some(path) => path.join("v2-copy.json"),
                    None => local_data.join("app.schoolwork.desktop").join("assignments.json"),
                });
            let app_folder = app.path().app_local_data_dir()?;
            let review = std::env::var("SCHOOLWORK_FIELD_REVIEW").as_deref() == Ok("1")
                && separate_profile(test_folder.as_deref(), &app_folder);
            let folder = test_folder.unwrap_or(app_folder);
            let v3_path = folder.join("assignments-v3.json");
            let sync = sync_integration::SyncState::open(folder, v3_path.clone(), v2_path, review);
            let store = Store::open_or_migrate(v3_path, None).and_then(|mut store| {
                if !review {
                    store.disable_field_review();
                }
                store.initialize_pairings(sync.active_sources())?;
                store.check_on_launch(local_now());
                Ok(store)
            })
                .map_err(|error| format!("Could not open the assignment data. {error}"));
            app.manage(Assignments(Mutex::new(store)));
            app.manage(sync);
            sync_integration::refresh_listener(app.handle());

            let open = MenuItem::with_id(app, "open", "Open Schoolwork", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit Schoolwork", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            TrayIconBuilder::new()
                .icon(app.default_window_icon().expect("application icon").clone())
                .menu(&menu)
                .tooltip("Schoolwork")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show_main(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;

            if !std::env::args().any(|arg| arg == "--background") {
                show_main(app.handle());
            }
            update_reminder_window(app.handle());
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut interval = tokio::time::interval(Duration::from_secs(5));
                loop {
                    interval.tick().await;
                    sync_reminders(&handle);
                    let app = handle.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || sync_integration::refresh_listener(&app)).await;
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "main" {
                    let _ = window.hide();
                } else if window.label() == "reminder" {
                    let result = window.state::<Assignments>().write(|store| {
                        let now = local_now();
                        let tokens: Vec<_> = store.snapshot(now).notices.into_iter().map(|notice| notice.token).collect();
                        store.dismiss(&tokens, now)
                    });
                    if result.is_ok() {
                        let _ = window.hide();
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("Could not start Schoolwork");

    app.run(|_app, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _event {
            show_main(_app);
        }
    });
}
