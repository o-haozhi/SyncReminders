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

fn store_handler(store: Arc<Mutex<Store>>) -> BatchHandler {
    Arc::new(move |batch, active| {
        let mut store = store.lock().unwrap();
        store.restrict_pairings(active)?;
        store.apply_sync(batch, local_now())
    })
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
    let handle: BatchHandler = Arc::new(|_, _| Err("No request expected.".into()));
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
    let handle: BatchHandler = Arc::new(|_, _| panic!("No snapshot expected"));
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
        store_handler(Arc::new(store))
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
    let (listener, client) = start(&service, dir.path(), store_handler(store.clone()));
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
    let (listener, client) = start(&service, dir.path(), store_handler(store.clone()));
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
    let (listener, client) = start(&service, dir.path(), store_handler(store.clone()));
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
    let (listener, client) = start(&service, dir.path(), store_handler(store.clone()));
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

struct Phone {
    listener: Listener,
    client: ClientConfig,
    service: Service,
    store: Arc<Mutex<Store>>,
}

impl Phone {
    fn new(dir: &Path) -> Self {
        let service = Service::open(dir).unwrap();
        let store = Arc::new(Mutex::new(Store::open(dir.join("store.json")).unwrap()));
        let (listener, client) = start(&service, dir, store_handler(store.clone()));
        Self { listener, client, service, store }
    }

    fn pair(&self, list: &str) -> Pairing {
        let code = self.service.issue_pairing_code(list).unwrap();
        let (status, body) = request(&self.listener, &self.client, "/v1/pair", json!({
            "list_name": list, "code": code,
        }));
        assert_eq!(status, 200);
        let source = self.service.list().unwrap().into_iter().find(|s| s.list_name == list).unwrap();
        Pairing {
            source_id: source.source_id, list_name: source.list_name,
            pairing_token: body["pairing_token"].as_str().unwrap().to_owned(),
        }
    }

    fn packet(&self, pair: &Pairing, rows: &[(&str, &str)], two_way: bool) -> Value {
        let body = json!({"list_name": pair.list_name, "pairing_token": pair.pairing_token});
        let (status, ticket) = request(&self.listener, &self.client, "/v1/sync-ticket", body.clone());
        assert_eq!(status, 200, "{ticket}");
        snapshot_packet(pair, rows, two_way, body, ticket)
    }

    fn send(&self, packet: Value, expected: u16) -> Value {
        let (status, response) = request(&self.listener, &self.client, "/v1/sync-text", packet);
        assert_eq!(status, expected, "{response}");
        response
    }

    fn rows(&self) -> Vec<Value> {
        let view = serde_json::to_value(self.store.lock().unwrap().snapshot(local_now())).unwrap();
        view["assignments"].as_array().unwrap().clone()
    }

    fn customize(&self, row: &Value, title: &str) {
        let id = serde_json::from_value(row["id"].clone()).unwrap();
        let mut draft: schoolwork_core::Draft = serde_json::from_value(row["details"].clone()).unwrap();
        draft.course = "Math".into();
        draft.reminders = schoolwork_core::ReminderChoice::None;
        draft.title = title.into();
        self.store.lock().unwrap().save(Some(id), draft, local_now()).unwrap();
    }
}

#[test]
fn https_failed_list_does_not_change_another_lists_receipt_or_pending_edit() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Phone::new(dir.path());
    let a = phone.pair("Schoolwork");
    let b = phone.pair("Personal");
    let school = || phone.packet(&a, &[("a", "Study")], true);
    let personal = || phone.packet(&b, &[("b", "Study")], false);
    let first = phone.send(school(), 200);
    phone.customize(&phone.rows()[0], "PC");
    assert_eq!(phone.send(personal(), 200)["added"], 1);
    let before = phone.rows();
    assert_eq!(before.len(), 2);
    let mut wrong = personal();
    wrong["calendar_id"] = json!("cal-Schoolwork");
    assert_eq!(phone.send(wrong, 409)["error"], "calendar_mismatch");
    let mut wrong = personal();
    wrong["export"] = school()["export"].clone();
    assert_eq!(phone.send(wrong, 422)["error"], "wrong_list_or_missing_title");
    let mut wrong = personal();
    wrong["delivery_id"] = school()["delivery_id"].clone();
    assert_eq!(phone.send(wrong, 409)["error"], "expired_or_unknown_ticket");
    assert_eq!(phone.send(phone.packet(&b, &[], false), 409)["error"], "empty_list_unverified");
    let revoked = personal();
    phone.service.revoke(b.source_id).unwrap();
    assert_eq!(phone.send(revoked, 401)["error"], "unauthorized");
    assert_eq!(phone.rows(), before);
    let statuses = phone.store.lock().unwrap().sync_status();
    assert_eq!(json!(statuses[0].receipt.receipt), first["receipt"]);
    let response = phone.send(school(), 200);
    assert_eq!(response["edits"][0]["pending"]["title"]["value"], "PC");
    assert_eq!(response["conflicts"], 0);
    let b = phone.pair("Personal");
    let retry = phone.send(phone.packet(&b, &[("b", "Study")], false), 200);
    assert_eq!(retry["unchanged"], 1);
    assert_eq!(retry["edits"], json!([]));
    assert_eq!(phone.rows().len(), 2);
}

#[test]
fn https_move_to_just_paired_list_preserves_settings_in_both_orders() {
    for destination_first in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let phone = Phone::new(dir.path());
        let a = phone.pair("Schoolwork");
        let item = ("stable-id", "Study");
        let anchor = ("anchor", "Lab");
        phone.send(phone.packet(&a, &[item, anchor], true), 200);
        let original = phone.rows().into_iter().find(|r| r["details"]["title"] == "Study").unwrap();
        phone.customize(&original, "Study");
        let b = phone.pair("Personal");
        let mut packets = [phone.packet(&a, &[anchor], true), phone.packet(&b, &[item], false)];
        if destination_first { packets.reverse(); }
        for packet in &packets {
            let response = phone.send(packet.clone(), 200);
            assert_eq!(response["conflicts"], 0);
            assert_eq!(response["edits"], json!([]));
        }
        for packet in [phone.packet(&a, &[anchor], true), phone.packet(&b, &[item], false)] {
            assert_eq!(phone.send(packet, 200)["unchanged"], 1);
        }
        let rows = phone.rows();
        assert_eq!(rows.len(), 2);
        let moved = rows.iter().find(|r| r["apple"]["listName"] == "Personal").unwrap();
        assert_ne!(moved["id"], original["id"]);
        assert_eq!(moved["details"]["course"], "Math");
        assert_eq!(moved["details"]["reminders"], "none");
        assert_eq!(moved["apple"]["editable"], false);
    }
}

#[test]
fn https_lost_confirmation_retry_respects_newer_phone_value_and_other_list() {
    for newer in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let phone = Phone::new(dir.path());
        let a = phone.pair("Schoolwork");
        let b = phone.pair("Personal");
        let school = |title: &str| phone.packet(&a, &[("a", title)], true);
        phone.send(school("Original"), 200);
        phone.customize(&phone.rows()[0], "PC");
        let proposal = phone.send(school("Original"), 200);
        assert_eq!(proposal["edits"][0]["pending"]["title"]["value"], "PC");
        // Model a successful phone save with the confirmation request lost before delivery.
        let personal = || phone.packet(&b, &[("b", "Original")], false);
        assert_eq!(phone.send(personal(), 200)["conflicts"], 0);
        let latest = if newer { "Newer phone edit" } else { "PC" };
        let retry = school(latest);
        let receipt = phone.send(retry.clone(), 200);
        assert_eq!(receipt["edits"], json!([]));
        assert_eq!(receipt["conflicts"], usize::from(newer));
        assert_eq!(phone.send(retry, 200), receipt);
        let repeat = phone.send(personal(), 200);
        assert_eq!(repeat["unchanged"], 1);
        assert_eq!(repeat["conflicts"], 0);
        assert_eq!(repeat["edits"], json!([]));
        let rows = phone.rows();
        let school = rows.iter().find(|r| r["apple"]["listName"] == "Schoolwork").unwrap();
        assert_eq!(school["details"]["title"], "PC");
        let statuses = phone.store.lock().unwrap().sync_status();
        let status = statuses.iter().find(|s| s.source_id == a.source_id).unwrap();
        assert_eq!(status.pending_count, usize::from(newer));
        assert_eq!(status.conflict_count, usize::from(newer));
    }
}

#[test]
fn shortcut_rechecks_binding_under_registry_lock_and_keeps_the_companion_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::open(dir.path()).unwrap();
    let store = Arc::new(Mutex::new(Store::open(dir.path().join("store.json")).unwrap()));
    let guarded_store = store.clone();
    let registry = service.clone();
    let manual = service.with_replacement_guard(move |id| {
        assert!(registry.inner.registry.try_lock().is_err());
        guarded_store.lock().unwrap().prepare_shortcut_replacement(id)
    });
    let first = manual.pair(LIST).unwrap();
    let legacy = manual.pair(LIST).unwrap();
    let id = first.source_id;
    assert_eq!(legacy.source_id, id);
    assert_ne!(legacy.pairing_token, first.pairing_token);
    let redeem = |code: &str| service.redeem_pairing_code(&serde_json::to_vec(&json!({
        "list_name": LIST, "code": code
    })).unwrap()).unwrap();
    let companion = redeem(&service.issue_pairing_code(LIST).unwrap());
    let auth = json!({"list_name": LIST, "pairing_token": companion["pairing_token"]});
    let ticket = || service.ticket(&serde_json::to_vec(&auth).unwrap()).unwrap();
    // The first calendar snapshot arrives after the dialog saw an unbound source.
    let mut body = auth.clone();
    body["delivery_id"] = ticket()["delivery_id"].clone();
    body["calendar_id"] = json!("calendar");
    body["two_way"] = json!(true);
    body["writeback"] = json!(true);
    body["count"] = json!(1);
    body["export"] = json!(EXPORT.replace("---\ntitle:", "---\nid: ek-test\ntitle:"));
    service.sync(&serde_json::to_vec(&body).unwrap(), &store_handler(store.clone()), &AtomicBool::new(false)).unwrap();
    let pending = ticket();
    let code = service.issue_pairing_code(LIST).unwrap();
    let before = fs::read(service.path()).unwrap();
    assert!(manual.pair(LIST).err().unwrap().contains("QR"));
    assert_eq!(fs::read(service.path()).unwrap(), before);
    assert!(store.lock().unwrap().sync_status()[0].two_way);
    service.with_pending_delivery(id, pending["delivery_id"].as_str().unwrap(), |_| Ok(())).unwrap();
    assert!(ticket()["delivery_id"].is_string());
    assert_eq!(redeem(&code)["ok"], true);
    service.revoke(id).unwrap();
    store.lock().unwrap().revoke_pairing(id).unwrap();
    assert!(manual.pair(LIST).is_err());
    assert!(redeem(&service.issue_pairing_code(LIST).unwrap())["ok"].as_bool().unwrap());
    assert_eq!(service.list().unwrap()[0].source_id, id);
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
    let (listener, client) = start(&guarded, folder.path(), Arc::new(|_, _| panic!("No snapshot expected")));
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

fn snapshot_packet(pair: &Pairing, rows: &[(&str, &str)], two_way: bool, mut body: Value, ticket: Value) -> Value {
    let mut export = String::from("Schoolwork export v2");
    for (id, title) in rows {
        export.push_str(&format!(
            "\n---\n   id: {id}\n   title: {}\n   list: {}\n   due: 20 Dec 2030 at 12:00 AM\n   completed: No\n   created: 29/11/26, 7:15:23 AM GMT+9\n   notes: \"\"\n   flag: No\n   priority: none\n   tags: \n   parent: \n   subtask: \"\"\n   recurring: No",
            json!(title), pair.list_name
        ));
    }
    body["delivery_id"] = ticket["delivery_id"].clone();
    body["calendar_id"] = json!(format!("cal-{}", pair.list_name));
    body["two_way"] = json!(two_way);
    body["writeback"] = json!(two_way);
    body["count"] = json!(rows.len());
    body["export"] = json!(export);
    body
}
struct DirectPhone {
    service: Service,
    store: Arc<Mutex<Store>>,
}

impl DirectPhone {
    fn new(dir: &Path) -> Self {
        Self {
            service: Service::open(dir).unwrap(),
            store: Arc::new(Mutex::new(Store::open(dir.join("store.json")).unwrap())),
        }
    }

    fn packet(&self, pair: &Pairing, rows: &[(&str, &str)], two_way: bool) -> Value {
        let body = json!({"list_name": pair.list_name, "pairing_token": pair.pairing_token});
        let ticket = self.service.ticket(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(ticket["create_capable"], true);
        assert_eq!(ticket.get("action_capable"), self.service.field_review.then_some(&json!(true)));
        assert_eq!(ticket.get("field_capable"), self.service.field_review.then_some(&json!(true)));
        snapshot_packet(pair, rows, two_way, body, ticket)
    }

    fn send(&self, packet: Value, expected: u16) -> Value {
        let result = self.service.sync(&serde_json::to_vec(&packet).unwrap(),
            &store_handler(self.store.clone()), &AtomicBool::new(false));
        match result {
            Ok(value) => { assert_eq!(expected, 200, "{value}"); value }
            Err(Reject(status, error)) => { assert_eq!(expected, status, "{error}"); json!({"error":error}) }
        }
    }

    fn rows(&self) -> Vec<Value> {
        let view = serde_json::to_value(self.store.lock().unwrap().snapshot(local_now())).unwrap();
        view["assignments"].as_array().unwrap().clone()
    }
}

#[test]
fn create_requires_consent_and_unique_verified_results() {
    let dir = tempfile::tempdir().unwrap();
    let phone = DirectPhone::new(dir.path());
    let pair = phone.service.pair(LIST).unwrap();
    let mut body = phone.packet(&pair, &[("a", "A"), ("b", "B")], true);
    let legacy = phone.send(body.clone(), 200);
    assert!(legacy.get("creates").is_none());
    body["create_capable"] = json!(true);
    assert_eq!(phone.send(body.clone(), 409)["error"], "delivery_conflict");
    for (field, value) in [("writeback", json!(false)), ("two_way", json!(false)), ("calendar_id", Value::Null)] {
        let mut disabled = body.clone();
        disabled[field] = value;
        phone.send(disabled, 422);
    }
    let op = "ac51ffdc-3dbc-4ef1-9a23-222222222222".to_owned();
    for results in [
        json!({(op.clone()): "missing"}),
        json!({(op.clone()): "a", (Uuid::new_v4().to_string()): "a"}),
        json!({(op.clone()): "a", (op.to_uppercase()): "b"}),
        json!({(Uuid::nil().to_string()): "a"}),
    ] {
        body["create_results"] = results;
        phone.send(body.clone(), 422);
    }
    body["create_capable"] = json!(false);
    body["create_results"] = json!({(op): "a"});
    phone.send(body, 422);
}

#[test]
fn create_receipt_replay_never_reissues_a_write_and_mapping_preserves_origin() {
    let dir = tempfile::tempdir().unwrap();
    let phone = DirectPhone::new(dir.path());
    let pair = phone.service.pair(LIST).unwrap();
    let packet = |rows: &[(&str, &str)]| {
        let mut body = phone.packet(&pair, rows, true);
        body["create_capable"] = json!(true);
        body
    };
    let initial = [("a", "A")];
    phone.send(packet(&initial), 200);
    let mut draft: schoolwork_core::Draft = serde_json::from_value(phone.rows()[0]["details"].clone()).unwrap();
    draft.title = "Lab report".into();
    let mut extra = schoolwork_core::AssignmentExtra::default();
    extra.list_id = Some(pair.source_id);
    phone.store.lock().unwrap().queue_creation(draft, extra, local_now()).unwrap();
    let delivery = packet(&initial);
    let sent = phone.send(delivery.clone(), 200);
    assert_eq!(sent["creates"].as_array().unwrap().len(), 1);
    let create = &sent["creates"][0];
    let op = create["opId"].as_str().unwrap();
    assert_eq!(phone.send(delivery, 200)["creates"], json!([]));
    let mut verified = packet(&[("a", "A"), ("b", "Lab report")]);
    verified["create_results"] = json!({(op): "b"});
    let linked = phone.send(verified.clone(), 200);
    assert_eq!(linked["created"], json!([op]));
    assert_eq!(linked["create_reviews"], 0);
    assert_eq!(phone.send(verified.clone(), 200), linked);
    verified["create_results"] = json!({});
    assert_eq!(phone.send(verified, 409)["error"], "delivery_conflict");
    let rows = phone.rows();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().any(|r| r["id"] == create["originId"]));
}

#[test]
fn field_capable_requires_native_consent_and_valid_fields() {
    let dir = tempfile::tempdir().unwrap();
    let mut phone = DirectPhone::new(dir.path());
    phone.service = phone.service.with_field_review(true);
    let pair = phone.service.pair(LIST).unwrap();
    let mut body = phone.packet(&pair, &[("a", "A")], true);
    body["field_capable"] = json!(true);
    for (key, value) in [
        ("writeback", json!(false)), ("two_way", json!(false)),
        ("calendar_id", Value::Null), ("calendar_id", json!(" ")),
        ("field_capable", Value::Null), ("field_capable", json!("true")),
    ] {
        let mut bad = body.clone();
        bad[key] = value;
        phone.send(bad, 422);
    }
    for (old, new) in [
        ("export v2", "export"), ("id: a", "id:"), ("id: a", "id: a "), ("id: a", "id: a\0b"),
        ("priority: none", "priority: urgent"), ("notes: \"\"", "notes: null"),
        ("notes: \"\"", "notes: \"\\u0000\""),
        ("notes: \"\"", &format!("notes: \"{}\"", "x".repeat(32769))),
    ] {
        let mut bad = body.clone();
        bad["export"] = json!(body["export"].as_str().unwrap().replace(old, new));
        phone.send(bad, 422);
    }
    assert!(phone.rows().is_empty());
    let notes = " \tfirst\r\n---\nflag: Yes\n  ";
    body["export"] = json!(body["export"].as_str().unwrap()
        .replace("notes: \"\"", &format!("notes: {}", json!(notes)))
        .replace("priority: none", "priority: high"));
    let handler = store_handler(phone.store.clone());
    let verify: BatchHandler = Arc::new(move |batch, active| {
        assert!(batch.field_capable);
        assert_eq!(batch.items[0].notes, notes);
        assert_eq!(batch.items[0].priority, "high");
        handler(batch, active)
    });
    phone.service.sync(&serde_json::to_vec(&body).unwrap(), &verify, &AtomicBool::new(false)).unwrap();
    phone.send(body.clone(), 200);
    body["field_capable"] = json!(false);
    assert_eq!(phone.send(body, 409)["error"], "delivery_conflict");
}

#[test]
fn field_capable_false_preserves_legacy_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let mut phone = DirectPhone::new(dir.path());
    phone.service = phone.service.with_field_review(true);
    let pair = phone.service.pair(LIST).unwrap();
    let mut body = phone.packet(&pair, &[("a", "A")], true);
    let initial = phone.send(body.clone(), 200);
    body["field_capable"] = json!(false);
    assert_eq!(phone.send(body.clone(), 200)["receipt"], initial["receipt"]);
    body["field_capable"] = json!(true);
    assert_eq!(phone.send(body, 409)["error"], "delivery_conflict");
}

#[test]
fn default_service_does_not_offer_or_accept_field_writeback() {
    let dir = tempfile::tempdir().unwrap();
    let phone = DirectPhone::new(dir.path());
    let pair = phone.service.pair(LIST).unwrap();
    let mut body = phone.packet(&pair, &[("a", "A")], true);
    body["field_capable"] = json!(true);
    assert_eq!(phone.send(body, 422)["error"], "invalid_field_capability");
    assert!(phone.rows().is_empty());
}

#[test]
fn action_negotiation_requires_review_fields_and_unique_snapshot_versions() {
    let dir = tempfile::tempdir().unwrap();
    let mut phone = DirectPhone::new(dir.path());
    let pair = phone.service.pair(LIST).unwrap();
    let mut body = phone.packet(&pair, &[("a", "A"), ("b", "B")], true);
    body["field_capable"] = json!(true);
    body["action_capable"] = json!(true);
    phone.send(body.clone(), 422);
    phone.service = phone.service.with_field_review(true);
    body["action_versions"] = json!({"a":"A9-_.:1"});
    let op = Uuid::new_v4();
    for (key, value) in [
        ("field_capable", json!(false)), ("action_capable", json!(false)),
        ("action_capable", Value::Null), ("action_versions", json!({"c":"1"})),
        ("action_versions", json!({"a":""})), ("action_versions", json!({"a":"1 2"})),
        ("action_versions", json!({"a":"x".repeat(129)})),
        ("action_results", json!({(op.to_string()):"delete"})),
        ("action_results", json!({(Uuid::nil().to_string()):"review"})),
    ] {
        let mut bad = body.clone();
        bad[key] = value;
        phone.send(bad, 422);
    }
    let raw = body.to_string();
    for duplicate in [
        raw.replace(r#""a":"A9-_.:1""#, r#""a":"1","a":"2""#),
        format!(r#"{{"action_results":{{"{op}":"review","{op}":"moved"}},{}"#, &raw[1..]),
    ] {
        assert!(serde_json::from_str::<SyncRequest>(&duplicate).is_err());
    }
    assert!(phone.rows().is_empty());
    let first = phone.send(body.clone(), 200);
    assert_eq!(first.get("action"), Some(&Value::Null));
    assert_eq!(first["action_confirmed"], json!([]));
    assert_eq!(first["action_unmatched"], json!([]));
    assert_eq!(phone.send(body.clone(), 200), first);
    body["action_versions"]["a"] = json!("changed");
    assert_eq!(phone.send(body, 409)["error"], "delivery_conflict");

    let mut fields = phone.packet(&pair, &[("a", "A"), ("b", "B")], true);
    fields["field_capable"] = json!(true);
    let legacy = phone.send(fields.clone(), 200);
    assert!(legacy.get("action").is_none() && legacy.get("action_confirmed").is_none());
    fields["action_capable"] = json!(false);
    fields["action_versions"] = json!({});
    fields["action_results"] = json!({});
    assert_eq!(phone.send(fields.clone(), 200), legacy);
    fields["action_results"] = json!({(op.to_string()):"review"});
    phone.send(fields.clone(), 422);
    fields["action_results"] = json!({});
    fields["action_capable"] = json!(true);
    assert_eq!(phone.send(fields, 409)["error"], "delivery_conflict");
}
