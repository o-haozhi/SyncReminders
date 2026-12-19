use crate::{identity::Identity, BatchHandler, Reject, Service};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::net::{SocketAddrV4, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering}, Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const MAX_HEADERS: usize = 16 * 1024;
pub(super) const MAX_SNAPSHOT_BODY: usize = 256 * 1024;
// A verification snapshot can carry one compact outcome per edited field.
pub(super) const MAX_FIELD_OUTCOMES: usize = 5_000 * 5;
const MAX_BODY: usize = MAX_SNAPSHOT_BODY + MAX_FIELD_OUTCOMES * 64;
const MAX_TICKET_BODY: usize = 4 * 1024;
const MAX_CLIENTS: usize = 8;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);
const RENEW_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

pub struct Listener {
    address: SocketAddrV4,
    certificate: PathBuf,
    shutdown: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    last_error: Arc<Mutex<Option<&'static str>>>,
}

impl Listener {
    pub fn address(&self) -> SocketAddrV4 {
        self.address
    }

    pub fn certificate_path(&self) -> &Path {
        &self.certificate
    }

    pub fn last_error(&self) -> Option<&'static str> {
        self.last_error.lock().ok().and_then(|error| *error)
    }

    pub fn is_running(&self) -> bool {
        !self.shutdown.load(Ordering::Acquire) && self.worker.as_ref().is_some_and(|worker| !worker.is_finished())
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub(crate) fn start(
    service: Service,
    bind: SocketAddrV4,
    hostname: &str,
    identity: Identity,
    handle: BatchHandler,
) -> Result<Listener, String> {
    if !bind.ip().is_private() && !bind.ip().is_loopback() {
        return Err("Choose a private Wi-Fi IPv4 address.".into());
    }
    let labels = hostname.split('.').collect::<Vec<_>>();
    if hostname.len() > 253 || labels.iter().any(|label| {
        label.is_empty() || label.len() > 63 || label.starts_with('-') || label.ends_with('-')
            || !label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }) || (hostname.parse::<std::net::Ipv4Addr>().is_ok() && hostname != bind.ip().to_string()) {
        return Err("Use a hostname or the selected private IPv4 address for iPhone Sync.".into());
    }
    let listener = TcpListener::bind(bind).map_err(|error| format!("Could not listen on {bind}. {error}"))?;
    listener.set_nonblocking(true).map_err(|_| "Could not start the HTTPS listener.")?;
    let std::net::SocketAddr::V4(address) = listener.local_addr().map_err(|_| "Could not find the listener address.")?
        else { return Err("The listener requires IPv4.".into()) };
    let mut tls = identity.server_tls(hostname, *address.ip())?;
    let mut renewal = Instant::now() + RENEW_AFTER;
    let hostname = hostname.to_owned();
    let certificate = identity.certificate_path.clone();
    let shutdown = Arc::new(AtomicBool::new(false));
    let stop = shutdown.clone();
    let last_error = Arc::new(Mutex::new(None));
    let error_status = last_error.clone();
    let active_clients = Arc::new(AtomicUsize::new(0));
    let worker = thread::Builder::new().name("schoolwork-https".into()).spawn(move || {
        while !stop.load(Ordering::Acquire) {
            if Instant::now() >= renewal {
                match identity.server_tls(&hostname, *address.ip()) {
                    Ok(config) => {
                        tls = config;
                        renewal = Instant::now() + RENEW_AFTER;
                    }
                    Err(_) => {
                        report(&error_status, Some("certificate_renewal_failed"));
                        renewal = Instant::now() + Duration::from_secs(60);
                    }
                }
            }
            match listener.accept() {
                Ok((socket, _)) if active_clients.load(Ordering::Acquire) < MAX_CLIENTS => {
                    active_clients.fetch_add(1, Ordering::AcqRel);
                    let slot = ClientSlot(active_clients.clone());
                    let tls = tls.clone();
                    let service = service.clone();
                    let handle = handle.clone();
                    let stop = stop.clone();
                    let error_status = error_status.clone();
                    let _ = thread::Builder::new().name("schoolwork-sync-request".into()).spawn(move || {
                        let _slot = slot;
                        handle_client(socket, tls, &service, &handle, &stop, &error_status);
                    });
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(40));
                }
                Err(_) => {
                    report(&error_status, Some("listener_failed"));
                    break;
                }
            }
        }
    }).map_err(|_| "Could not start the HTTPS listener.")?;
    Ok(Listener { address, certificate, shutdown, worker: Some(worker), last_error })
}

fn report(status: &Mutex<Option<&'static str>>, error: Option<&'static str>) {
    if let Ok(mut status) = status.lock() {
        *status = error;
    }
}

struct ClientSlot(Arc<AtomicUsize>);

impl Drop for ClientSlot {
    fn drop(&mut self) { self.0.fetch_sub(1, Ordering::AcqRel); }
}

struct DeadlineSocket {
    socket: TcpStream,
    deadline: Instant,
}

impl DeadlineSocket {
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline.checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "sync request timed out"))
    }
}

impl Read for DeadlineSocket {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(buffer)
    }
}

impl Write for DeadlineSocket {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(buffer)
    }

    fn flush(&mut self) -> io::Result<()> { self.socket.flush() }
}

#[derive(Clone, Copy)]
enum Route {
    Pair,
    Ticket,
    Sync,
}

fn handle_client(
    socket: TcpStream,
    tls: Arc<ServerConfig>,
    service: &Service,
    handle: &BatchHandler,
    stop: &AtomicBool,
    status: &Mutex<Option<&'static str>>,
) {
    // Winsock's accepted socket can inherit the listener's nonblocking mode.
    // The TLS stream below uses blocking reads with a per-request deadline.
    if socket.set_nonblocking(false).is_err() {
        report(status, Some("connection_setup_failed"));
        return;
    }
    let Ok(tls) = ServerConnection::new(tls) else { return };
    let mut stream = StreamOwned::new(tls, DeadlineSocket { socket, deadline: Instant::now() + CONNECTION_TIMEOUT });
    let result = match read_request(&mut stream) {
        Ok(_) if stop.load(Ordering::Acquire) => Err(Reject(503, "sync_paused")),
        Ok((Route::Pair, body)) => service.redeem_pairing_code(&body),
        Ok((Route::Ticket, body)) => service.ticket(&body),
        Ok((Route::Sync, body)) => service.sync(&body, handle, stop),
        Err(error) => Err(error),
    };
    match result {
        Ok(payload) => {
            report(status, None);
            let _ = reply(&mut stream, 200, payload);
        }
        Err(Reject(code, reason)) => {
            if reason != "post_required" {
                report(status, Some(reason));
            }
            let _ = reply(&mut stream, code, json!({ "ok": false, "error": reason }));
        }
    }
    stream.conn.send_close_notify();
    let _ = stream.flush();
}

fn read_request(stream: &mut impl Read) -> Result<(Route, Vec<u8>), Reject> {
    let mut bytes = Vec::with_capacity(4096);
    let mut buffer = [0; 2048];
    let header_end = loop {
        let previous = bytes.len().saturating_sub(3);
        let count = stream.read(&mut buffer).map_err(|_| Reject(408, "connection_or_tls_failed"))?;
        if count == 0 {
            return Err(Reject(400, "incomplete_request"));
        }
        bytes.extend_from_slice(&buffer[..count]);
        if let Some(position) = bytes[previous..].windows(4).position(|value| value == b"\r\n\r\n") {
            let header_end = previous + position + 4;
            if header_end > MAX_HEADERS {
                return Err(Reject(431, "headers_too_large"));
            }
            break header_end;
        }
        if bytes.len() >= MAX_HEADERS {
            return Err(Reject(431, "headers_too_large"));
        }
    };
    let mut slots = [httparse::EMPTY_HEADER; 48];
    let mut request = httparse::Request::new(&mut slots);
    if request.parse(&bytes[..header_end]).ok() != Some(httparse::Status::Complete(header_end)) {
        return Err(Reject(400, "invalid_request"));
    }
    let (route, limit) = match request.path {
        Some("/v1/pair") => (Route::Pair, MAX_TICKET_BODY),
        Some("/v1/sync-ticket") => (Route::Ticket, MAX_TICKET_BODY),
        Some("/v1/sync-text") => (Route::Sync, MAX_BODY),
        _ => return Err(Reject(404, "unknown_path")),
    };
    if request.method != Some("POST") {
        return Err(Reject(405, "post_required"));
    }
    let mut content_length = None;
    let mut content_type = None;
    for header in request.headers.iter() {
        if header.name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(Reject(400, "unsupported_request_framing"));
        }
        if header.name.eq_ignore_ascii_case("expect") {
            return Err(Reject(417, "unsupported_expectation"));
        }
        if header.name.eq_ignore_ascii_case("content-length") {
            if content_length.replace(header.value.trim_ascii()).is_some() {
                return Err(Reject(400, "invalid_body_length"));
            }
        } else if header.name.eq_ignore_ascii_case("content-type")
            && content_type.replace(header.value.trim_ascii()).is_some() {
            return Err(Reject(415, "json_required"));
        }
    }
    let media_type = content_type.and_then(|value| value.split(|byte| *byte == b';').next());
    if !media_type.is_some_and(|kind| kind.trim_ascii().eq_ignore_ascii_case(b"application/json")) {
        return Err(Reject(415, "json_required"));
    }
    let count = content_length
        .filter(|value| !value.is_empty() && value.iter().all(u8::is_ascii_digit))
        .and_then(|value| std::str::from_utf8(value).ok())
        .and_then(|value| value.parse::<usize>().ok())
        .ok_or(Reject(400, "invalid_body_length"))?;
    if count > limit {
        return Err(Reject(413, "body_too_large"));
    }
    let already_read = (bytes.len() - header_end).min(count);
    let mut body = vec![0; count];
    body[..already_read].copy_from_slice(&bytes[header_end..header_end + already_read]);
    stream.read_exact(&mut body[already_read..]).map_err(|_| Reject(400, "incomplete_body"))?;
    Ok((route, body))
}

fn reply(stream: &mut impl Write, status: u16, body: Value) -> io::Result<()> {
    let reason = match status {
        200 => "OK", 400 => "Bad Request", 401 => "Unauthorized", 404 => "Not Found",
        405 => "Method Not Allowed", 408 => "Request Timeout", 409 => "Conflict", 413 => "Content Too Large",
        415 => "Unsupported Media Type", 417 => "Expectation Failed", 422 => "Unprocessable Content",
        429 => "Too Many Requests", 431 => "Request Header Fields Too Large", 503 => "Service Unavailable",
        _ => "Internal Server Error",
    };
    let body = serde_json::to_vec(&body)?;
    let allow = if status == 405 { "Allow: POST\r\n" } else { "" };
    write!(stream, "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{allow}Connection: close\r\nCache-Control: no-store\r\n\r\n", body.len())?;
    stream.write_all(&body)?;
    stream.flush()
}
