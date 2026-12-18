use super::*;
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use schoolwork_core::{local_now, Store};
use serde_json::{json, Value};
use std::io::Read;
use std::net::{Ipv4Addr, TcpStream};
use std::time::Duration;

const LIST: &str = "Test";
const EXPORT: &str = "Schoolwork export\n---\ntitle: Grocery\nlist: Test\ndue: 29 Nov 2026 at 12:00 AM\ncompleted: No\ncreated: 28/11/26, 3:53:33 PM GMT+9\nnotes:\nflag: Yes\npriority: Low\ntags: Schoolwork-midnight\nparent:\nsubtask: Milk\nWater";

fn start(service: &Service, folder: &Path, handler: BatchHandler) -> (Listener, ClientConfig) {
    let identity = identity::Identity::generate(folder.join("test-ca.cer"), "test", |_| Ok(())).unwrap();
    let der = fs::read(&identity.certificate_path).unwrap();
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from(der)).unwrap();
    let client = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions().unwrap()
        .with_root_certificates(roots).with_no_client_auth();
    let listener = https::start(service.clone(), SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0),
        "localhost", identity, handler).unwrap();
    assert!(listener.is_running());
    (listener, client)
}

fn request(listener: &Listener, client: &ClientConfig, path: &str, payload: Value) -> (u16, Value) {
    let tls = ClientConnection::new(Arc::new(client.clone()), ServerName::try_from("localhost").unwrap()).unwrap();
    let socket = TcpStream::connect(listener.address()).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let mut stream = StreamOwned::new(tls, socket);
    let data = serde_json::to_vec(&payload).unwrap();
    write!(stream, "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len()).unwrap();
    stream.write_all(&data).unwrap();
    stream.flush().unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (headers, body) = answer.split_once("\r\n\r\n").unwrap();
    let code = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
    (code, serde_json::from_str(body).unwrap())
}

#[test]
fn ticket_sequence_survives_reload_and_revocation_preserves_source() {
    let folder = tempfile::tempdir().unwrap();
    let mut service = Service::open(folder.path()).unwrap();
    let first = service.pair(LIST).unwrap();
    let request = serde_json::to_vec(&json!({ "list_name": LIST, "pairing_token": first.pairing_token })).unwrap();
    let ticket = service.ticket(&request).unwrap();
    assert_eq!(service.registry().unwrap().lists[0].sequence, 1);
    drop(service);
    service = Service::open(folder.path()).unwrap();
    assert_ne!(service.ticket(&request).unwrap(), ticket);
    assert_eq!(service.registry().unwrap().lists[0].sequence, 2);
    service.revoke(first.source_id).unwrap();
    assert!(service.list().unwrap().is_empty());
    assert_eq!(service.ticket(&request).unwrap_err().0, 401);
    let rotated = service.pair(LIST).unwrap();
    assert_eq!(rotated.source_id, first.source_id);
    assert_ne!(rotated.pairing_token, first.pairing_token);
    assert_eq!(service.registry().unwrap().lists[0].sequence, 2);
}

#[cfg(windows)]
#[test]
fn windows_start_restores_root_from_user_protected_key() {
    let folder = tempfile::tempdir().unwrap();
    let service = Service::open(folder.path()).unwrap();
    let handle: BatchHandler = Arc::new(|_| Err("No request expected.".into()));
    let bind = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
    let first = service.start(bind, "localhost", handle.clone()).unwrap();
    let root = fs::read(first.certificate_path()).unwrap();
    let encrypted = fs::read(folder.path().join("schoolwork-iphone-sync-key.dpapi")).unwrap();
    assert!(!encrypted.starts_with(b"-----BEGIN"));
    assert!(first.is_running());
    drop(first);
    drop(service);
    let service = Service::open(folder.path()).unwrap();
    let second = service.start(bind, "localhost", handle).unwrap();
    assert_eq!(fs::read(second.certificate_path()).unwrap(), root);
    assert!(second.is_running());
}

#[test]
fn pairing_code_is_single_use_and_expires_without_rotating_token() {
    let folder = tempfile::tempdir().unwrap();
    let service = Service::open(folder.path()).unwrap();
    let existing = service.pair(LIST).unwrap();
    let handle: BatchHandler = Arc::new(|_| panic!("No snapshot expected"));
    let (listener, client) = start(&service, folder.path(), handle);
    let redeem = |list: &str, code: &str| {
        request(&listener, &client, "/v1/pair", json!({ "list_name": list, "code": code }))
    };
    let ticket = |token: &str| {
        request(&listener, &client, "/v1/sync-ticket", json!({ "list_name": LIST, "pairing_token": token })).0
    };

    let expired = service.issue_pairing_code(LIST).unwrap();
    service.registry().unwrap().pairing_codes.get_mut(LIST).unwrap().expires_at = Instant::now();
    assert_eq!(redeem(LIST, &expired), (409, json!({ "ok": false, "error": "pairing_code_invalid_or_expired" })));
    assert_eq!(ticket(&existing.pairing_token), 200);

    let superseded = service.issue_pairing_code(LIST).unwrap();
    let code = service.issue_pairing_code(LIST).unwrap();
    assert_eq!(redeem(LIST, &superseded).0, 409);
    assert_eq!(redeem("Other", &code).0, 409);
    assert_eq!(ticket(&code), 401);
    let (status, reply) = redeem(LIST, &code);
    assert_eq!(status, 200);
    let token = reply["pairing_token"].as_str().unwrap();
    assert_ne!(token, code);
    assert_eq!(ticket(&existing.pairing_token), 401);
    assert_eq!(ticket(token), 200);
    assert_eq!(redeem(LIST, &code).0, 409);
    assert_eq!(ticket(token), 200);

    assert_eq!(service.list().unwrap()[0].source_id, existing.source_id);
    let pending = service.issue_pairing_code(LIST).unwrap();
    service.revoke(existing.source_id).unwrap();
    assert_eq!(redeem(LIST, &pending).0, 409);
    assert_eq!(ticket(token), 401);
}

#[test]
fn trusted_loopback_replay_stale_tickets_and_empty_gate() {
    let folder = tempfile::tempdir().unwrap();
    let service = Service::open(folder.path()).unwrap();
    let pair = service.pair(LIST).unwrap();
    let store_path = folder.path().join("phase3-store.json");
    let open_store = || -> BatchHandler {
        let store = Mutex::new(Store::open(store_path.clone()).unwrap());
        Arc::new(move |batch| store.lock().unwrap().apply_sync(batch, local_now()))
    };
    let (listener, client) = start(&service, folder.path(), open_store());
    let credentials = json!({ "list_name": LIST, "pairing_token": pair.pairing_token });
    let invalid = json!({ "list_name": "Other", "pairing_token": pair.pairing_token });
    assert_eq!(request(&listener, &client, "/v1/sync-ticket", invalid).0, 401);
    let next_ticket = || {
        let (status, body) = request(&listener, &client, "/v1/sync-ticket", credentials.clone());
        assert_eq!(status, 200, "{body}");
        body["delivery_id"].clone()
    };
    let old = next_ticket();
    let current = next_ticket();
    let payload = |ticket: Value, count, export: &str| json!({
        "list_name": LIST, "pairing_token": pair.pairing_token,
        "delivery_id": ticket, "count": count, "export": export,
    });
    let current = payload(current, 1, EXPORT);
    let (status, receipt) = request(&listener, &client, "/v1/sync-text", current.clone());
    assert_eq!(status, 200, "{receipt}");
    assert_eq!(receipt["added"], 1);
    let (status, error) = request(&listener, &client, "/v1/sync-text", payload(old, 1, EXPORT));
    assert_eq!(status, 409);
    assert_eq!(error["error"], "stale_delivery");
    let empty = payload(next_ticket(), 0, "Schoolwork export");
    let (status, error) = request(&listener, &client, "/v1/sync-text", empty);
    assert_eq!(status, 409);
    assert_eq!(error["error"], "empty_list_unverified");
    drop(listener);
    drop(service);
    let service = Service::open(folder.path()).unwrap();
    let (listener, client) = start(&service, folder.path(), open_store());
    assert_eq!(request(&listener, &client, "/v1/sync-text", current.clone()), (200, receipt.clone()));

    // Changing consent with the same delivery ID must produce a delivery conflict
    let mut changed_consent = current.clone();
    changed_consent["two_way"] = json!(true);
    let (status, error) = request(&listener, &client, "/v1/sync-text", changed_consent);
    assert_eq!(status, 409);
    assert_eq!(error["error"], "delivery_conflict");

    // Changing calendar ID with the same delivery ID must also produce a delivery conflict
    let mut changed_cal = current;
    changed_cal["calendar_id"] = json!("other-cal");
    let (status, error) = request(&listener, &client, "/v1/sync-text", changed_cal);
    assert_eq!(status, 409);
    assert_eq!(error["error"], "delivery_conflict");
}

fn paired_snapshot(
    listener: &Listener, client: &ClientConfig, token: &str, export: &str, outcomes: Option<Value>,
) -> Value {
    let credentials = json!({"list_name": LIST, "pairing_token": token});
    let (code, ticket) = request(listener, client, "/v1/sync-ticket", credentials.clone());
    assert_eq!(code, 200);
    let mut body = credentials;
    body["delivery_id"] = ticket["delivery_id"].clone();
    body["calendar_id"] = json!("bound-calendar");
    body["two_way"] = json!(true);
    body["writeback"] = json!(true);
    body["count"] = json!(export.lines().filter(|line| *line == "---").count());
    body["export"] = json!(export);
    if let Some(results) = outcomes { body["outcomes"] = results; }
    let (code, response) = request(listener, client, "/v1/sync-text", body);
    assert_eq!(code, 200, "{response}");
    response
}

#[test]
fn paired_https_writeback_delivers_then_confirms_edit_from_verified_phone_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(dir.path()).unwrap();
    let pair = service.pair(LIST).unwrap();
    let store = Arc::new(Mutex::new(Store::open(dir.path().join("store.json")).unwrap()));
    let shared = store.clone();
    let (listener, client) = start(&service, dir.path(), Arc::new(move |batch| {
        shared.lock().unwrap().apply_sync(batch, local_now())
    }));
    let sync = |export: &str, outcomes: Option<Value>|
        paired_snapshot(&listener, &client, &pair.pairing_token, export, outcomes);
    let original = EXPORT.replace("---\ntitle:", "---\nid: ek-test\ntitle:");
    assert_eq!(sync(&original, None)["added"], 1);
    {
        let mut state = store.lock().unwrap();
        let row = &serde_json::to_value(state.snapshot(local_now())).unwrap()["assignments"][0];
        let id = serde_json::from_value(row["id"].clone()).unwrap();
        let mut draft: schoolwork_core::Draft = serde_json::from_value(row["details"].clone()).unwrap();
        draft.title = "Shopping list".into();
        state.save(Some(id), draft, local_now()).unwrap();
    }
    let response = sync(&original, None);
    let proposal = &response["edits"][0];
    assert_eq!(proposal["externalId"], "ek-test");
    assert_eq!(proposal["calendarId"], "bound-calendar");
    assert_eq!(proposal["agreed"]["title"], "Grocery");
    let field = &proposal["pending"]["title"];
    assert_eq!(field["value"], "Shopping list");
    let op = field["opId"].as_str().unwrap();
    let saved = original.replace("title: Grocery", "title: Shopping list");
    let ack = sync(&saved, Some(json!({ (op): "applied" })));
    assert_eq!(ack["confirmed"], json!([op]));
    assert_eq!(sync(&saved, None)["edits"], json!([]));
}

#[test]
fn paired_https_distinguishes_midnight_all_day_and_no_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(dir.path()).unwrap();
    let pair = service.pair(LIST).unwrap();
    let store = Arc::new(Mutex::new(Store::open(dir.path().join("store.json")).unwrap()));
    let shared = store.clone();
    let (listener, client) = start(&service, dir.path(), Arc::new(move |batch| {
        shared.lock().unwrap().apply_sync(batch, local_now())
    }));
    let sync = |export: &str, outcomes: Option<Value>|
        paired_snapshot(&listener, &client, &pair.pairing_token, export, outcomes);
    let midnight = EXPORT.replace("---\ntitle:", "---\nid: lab\ntitle:");
    let all_day = midnight.replace("tags: Schoolwork-midnight", "tags:");
    let undated = all_day.replace("due: 29 Nov 2026 at 12:00 AM", "due:");
    let day = json!("2026-11-29");
    let mut phone = &all_day;
    assert_eq!(sync(phone, None)["added"], 1);

    for (date, time, next) in [
        (day.clone(), json!("00:00:00"), &midnight),
        (day, Value::Null, &all_day),
        (Value::Null, Value::Null, &undated),
    ] {
        {
            let mut state = store.lock().unwrap();
            let row = &serde_json::to_value(state.snapshot(local_now())).unwrap()["assignments"][0];
            let id = serde_json::from_value(row["id"].clone()).unwrap();
            let mut draft = row["details"].clone();
            draft["dueDate"] = date.clone();
            draft["dueTime"] = time.clone();
            state.save(Some(id), serde_json::from_value(draft).unwrap(), local_now()).unwrap();
        }
        let proposal = sync(phone, None);
        let field = &proposal["edits"][0]["pending"]["deadline"];
        assert_eq!(field["value"], json!([date, time]));
        let op = field["opId"].as_str().unwrap();
        let outcome = Some(json!({ (op): "applied" }));
        assert_eq!(sync(phone, outcome.clone())["confirmed"], json!([]));
        assert_eq!(sync(next, outcome)["confirmed"], json!([op]));
        assert_eq!(sync(next, None)["edits"], json!([]));
        phone = next;
    }
}

#[test]
fn paired_snapshot_isolates_replacement_and_preserves_retained_pc_copy() {
    use schoolwork_core::MissingChoice;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store.json");
    let service = Service::open(dir.path()).unwrap();
    let pair = service.pair(LIST).unwrap();
    let store = Arc::new(Mutex::new(Store::open(path.clone()).unwrap()));
    let shared = store.clone();
    let (listener, client) = start(&service, dir.path(), Arc::new(move |batch| {
        shared.lock().unwrap().apply_sync(batch, local_now())
    }));
    let sync = |export: &str| paired_snapshot(&listener, &client, &pair.pairing_token, export, None);
    let original = EXPORT.replace("---\ntitle:", "---\nid: original\ntitle:");
    assert_eq!(sync(&original)["added"], 1);
    let id = {
        let mut state = store.lock().unwrap();
        let row = &serde_json::to_value(state.snapshot(local_now())).unwrap()["assignments"][0];
        let id = serde_json::from_value(row["id"].clone()).unwrap();
        state.set_submitted(id, true).unwrap();
        id
    };
    let replacement = original.replace("id: original", "id: replacement");
    let receipt = sync(&replacement);
    assert_eq!(receipt["added"], 1);
    assert_eq!(receipt["edits"], json!([]));
    {
        let mut state = store.lock().unwrap();
        *state = Store::open(path).unwrap();
        let view = serde_json::to_value(state.snapshot(local_now())).unwrap();
        let kept = view["assignments"].as_array().unwrap().iter().find(|r| r["id"] == json!(id)).unwrap();
        let review = serde_json::from_value(kept["apple"]["missingReview"].clone()).unwrap();
        state.resolve_missing_reminder(id, review, MissingChoice::KeepCopy).unwrap();
    }
    let repeat = sync(&replacement);
    assert_eq!(repeat["unchanged"], 1);
    assert_eq!(repeat["edits"], json!([]));
    let view = serde_json::to_value(store.lock().unwrap().snapshot(local_now())).unwrap();
    let rows = view["assignments"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r["id"] == json!(id) && r["apple"].is_null() && r["status"] == "submitted"));
    assert!(rows.iter().any(|r| r["id"] != json!(id) && r["status"] != "submitted"));
}

#[test]
fn native_quoted_notes_and_same_second_ids_round_trip_over_https() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(dir.path()).unwrap();
    let pair = service.pair(LIST).unwrap();
    let store = Arc::new(Mutex::new(Store::open(dir.path().join("store.json")).unwrap()));
    let shared = store.clone();
    let (listener, client) = start(&service, dir.path(), Arc::new(move |batch| {
        shared.lock().unwrap().apply_sync(batch, local_now())
    }));
    let notes = "Check \"sources\"\ndue: see rubric\r\n---\nflag: Yes\n   title: Extra\n\\end\n";
    let row = |id: &str, title: &str| format!(
        "---\n   id: {id}\n   title: {}\n   list: Test\n   due: 20 Dec 2030 at 12:00 AM\n   completed: No\n   created: 29/11/26, 7:15:23 AM GMT+9\n   notes: {}\n   flag: No\n   priority: none\n   tags: \n   parent: \n   subtask: \"\"\n   recurring: No",
        json!(title), json!(notes)
    );
    let export = format!("Schoolwork export v2\n{}\n{}", row("a", "A"), row("b", "B"));
    let send = || paired_snapshot(&listener, &client, &pair.pairing_token, &export, None);
    assert_eq!(send()["added"], 2);
    assert_eq!(send()["unchanged"], 2);
    let view = serde_json::to_value(store.lock().unwrap().snapshot(local_now())).unwrap();
    assert_eq!(view["assignments"].as_array().unwrap().len(), 2);
    for item in view["assignments"].as_array().unwrap() {
        assert_eq!(item["apple"]["notes"], notes);
        assert_eq!(item["apple"]["flagged"], false);
    }
}

#[test]
fn failed_consent_reset_does_not_rotate_existing_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(dir.path()).unwrap();
    let first = service.pair(LIST).unwrap();
    let id = first.source_id;
    let guarded = service.with_replacement_guard(move |source| {
        assert_eq!(source, id);
        Err("Cannot save".into())
    });
    assert!(guarded.pair(LIST).is_err());
    let body = serde_json::to_vec(&json!({
        "list_name": LIST, "pairing_token": first.pairing_token,
    })).unwrap();
    assert!(service.ticket(&body).is_ok());
    assert!(guarded.pair("Personal").is_ok());
    assert_eq!(service.pair(LIST).unwrap().source_id, id);
    assert!(service.ticket(&body).is_err());
}

#[test]
fn pending_approval_requires_original_active_delivery_even_after_repairing() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(dir.path()).unwrap();
    let a = service.pair(LIST).unwrap();
    let ticket = service.ticket(&serde_json::to_vec(&json!({
        "list_name": LIST, "pairing_token": a.pairing_token,
    })).unwrap()).unwrap();
    let b = service.pair("Personal").unwrap();
    let approve = |id| service.with_pending_delivery(id, ticket["delivery_id"].as_str().unwrap(), |active| {
        assert!(service.inner.registry.try_lock().is_err());
        Ok(active.clone())
    });
    assert_eq!(approve(a.source_id).unwrap(), HashSet::from([a.source_id, b.source_id]));
    assert!(approve(b.source_id).is_err());
    service.revoke(a.source_id).unwrap();
    assert!(approve(a.source_id).is_err());
    assert_eq!(service.pair(LIST).unwrap().source_id, a.source_id);
    assert!(approve(a.source_id).is_err());
}

#[test]
fn direct_qr_replacement_invalidates_the_review_even_when_the_source_id_stays_the_same() {
    let folder = tempfile::tempdir().unwrap();
    let service = Service::open(folder.path()).unwrap();
    let first = service.pair(LIST).unwrap();
    let id = first.source_id;
    let resets = Arc::new(Mutex::new(Vec::new()));
    let recorded = resets.clone();
    let guarded = service.with_replacement_guard(move |source| {
        recorded.lock().unwrap().push(source);
        Ok(())
    });
    let (listener, client) = start(&guarded, folder.path(), Arc::new(|_| panic!("No snapshot expected")));
    let ticket = |token: &str| {
        request(&listener, &client, "/v1/sync-ticket", json!({ "list_name": LIST, "pairing_token": token }))
    };
    let (status, prior) = ticket(&first.pairing_token);
    assert_eq!(status, 200);
    let approve = |receipt: &Value| service.with_pending_delivery(
        id, receipt["delivery_id"].as_str().unwrap(), |_| Ok(())
    );
    let code = service.issue_pairing_code(LIST).unwrap();
    let redeem = |value: &str| request(
        &listener, &client, "/v1/pair", json!({ "list_name": LIST, "code": value })
    );
    assert_eq!(redeem("invalid").0, 409);
    assert!(resets.lock().unwrap().is_empty());
    assert!(approve(&prior).is_ok());
    let (status, replacement) = redeem(&code);
    assert_eq!(status, 200);
    assert_eq!(redeem(&code).0, 409);
    assert_eq!(*resets.lock().unwrap(), vec![id]);
    assert_eq!(ticket(&first.pairing_token).0, 401);
    assert!(approve(&prior).is_err());
    let (status, current) = ticket(replacement["pairing_token"].as_str().unwrap());
    assert_eq!(status, 200);
    assert!(approve(&current).is_ok());
    assert!(approve(&prior).is_err());
}
