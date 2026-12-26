//! Exercise the actual HTTP listener over loopback, with no LAN or camera.
use super::*;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
};

const WAIT: Duration = Duration::from_secs(3);

fn loopback() -> Network {
    Network {
        name: "test".into(),
        ip: Ipv4Addr::LOCALHOST,
        mask: Ipv4Addr::new(255, 0, 0, 0),
    }
}

fn listen() -> Session<Vec<u8>> {
    Session::start(&loopback(), |bytes, _| {
        ensure!(bytes == b"pixels", "invalid");
        Ok(bytes.to_vec())
    })
    .unwrap()
}

// Only the browser sees both parts of the QR code. Keep them out of logs.
struct Browser {
    address: SocketAddr,
    path: String,
    key: LessSafeKey,
}
impl Browser {
    fn scan<T: Send + 'static>(session: &Session<T>) -> Self {
        let (url, fragment) = session
            .pairing_url()
            .strip_prefix("http://")
            .unwrap()
            .split_once('#')
            .unwrap();
        let (address, token) = url.split_once('/').unwrap();
        let secret = URL_SAFE_NO_PAD.decode(fragment).unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(token).unwrap().len(), 16);
        Self {
            address: address.parse().unwrap(),
            path: format!("/{token}"),
            key: LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &secret).unwrap()),
        }
    }

    fn encrypt(&self, photo: &[u8]) -> Vec<u8> {
        let mut nonce = [0; NONCE_LEN];
        SystemRandom::new().fill(&mut nonce).unwrap();
        let mut encrypted = photo.to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::empty(),
                &mut encrypted,
            )
            .unwrap();
        [nonce.as_slice(), &encrypted].concat()
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect_timeout(&self.address, WAIT).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.set_write_timeout(Some(WAIT)).unwrap();
        stream
    }

    fn request(&self, headers: &str, body: &[u8]) -> String {
        let mut socket = self.connect();
        write!(socket, "{headers}\r\n\r\n").unwrap();
        socket.write_all(body).unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        response
    }

    fn headers(&self, length: usize) -> String {
        format!("POST {} HTTP/1.1\r\nHost: {}\r\nOrigin: http://{}\r\nContent-Type: application/octet-stream\r\nContent-Length: {length}", self.path, self.address, self.address)
    }

    fn post(&self, bytes: &[u8], expected: u16) {
        let reply = self.request(&self.headers(bytes.len()), bytes);
        assert!(
            reply.starts_with(&format!("HTTP/1.1 {expected} ")),
            "unexpected upload response"
        );
    }
}

#[test]
fn private_interface_restricts_peers_to_its_subnet() {
    let network = Network {
        name: "Wi-Fi".into(),
        ip: Ipv4Addr::new(192, 168, 12, 1),
        mask: Ipv4Addr::new(255, 255, 255, 0),
    };
    assert!(network.permits("192.168.12.99".parse().unwrap()));
    for wrong in [
        "192.168.1.99",
        "10.0.0.1",
        "127.0.0.1",
        "203.0.113.8",
        "::1",
    ] {
        assert!(!network.permits(wrong.parse().unwrap()));
    }
}

#[test]
fn only_the_qr_path_serves_a_self_contained_page() {
    let session = listen();
    let browser = Browser::scan(&session);
    let _preconnect = browser.connect();
    let get = format!("GET {} HTTP/1.1\r\nHost: {}", browser.path, browser.address);
    let page = browser.request(&get, &[]);
    assert!(page.starts_with("HTTP/1.1 200 "));
    assert!(page.contains("cache-control: no-store"));
    assert!(page.contains("connect-src 'self'"));
    assert!(page.contains("capture=\"environment\""));
    assert!(page.contains("data-purpose=\"assistant\""));
    assert!(page.contains("phoneCipher.chacha20poly1305"));
    assert!(!page.contains("<script src="));
    assert!(!page.contains(session.pairing_url().split_once('#').unwrap().1));
    for wrong in [
        get.replace(&browser.path, "/"),
        get.replace(&browser.path, "/different"),
        get.replace(&browser.path, &format!("{}?extra", browser.path)),
        get.replace(&browser.address.to_string(), "example.invalid"),
        format!("{get}\r\nHost: example.invalid"),
    ] {
        let response = browser.request(&wrong, &[]);
        assert!(response.starts_with("HTTP/1.1 4"));
        assert!(!response.contains("Layerwork"));
    }
    assert!(session.poll().is_none());
}

#[test]
fn phone_instructions_follow_the_selected_picker() {
    let session = Session::start_batch_for(&loopback(), 3, Purpose::Label, |_, _| Ok(())).unwrap();
    let browser = Browser::scan(&session);
    let get = format!("GET {} HTTP/1.1\r\nHost: {}", browser.path, browser.address);
    let page = browser.request(&get, &[]);
    assert!(page.contains("data-purpose=\"label\""));
    assert!(page.contains("data-slots=\"3\""));
}

#[test]
fn invalid_requests_cannot_consume_the_code_or_reach_the_decoder() {
    let session = Session::start(&loopback(), |_: &[u8], _| -> Result<()> {
        panic!("decoder called without a valid encrypted payload")
    })
    .unwrap();
    let browser = Browser::scan(&session);
    let headers = browser.headers(64);
    for wrong in [
        headers.replace("POST ", "OPTIONS "),
        headers.replace("POST ", "PUT "),
        headers.replace("Origin: http:", "Origin: https:"),
        headers.replace("Origin:", "Missing:"),
        headers.replace("application/octet-stream", "text/plain"),
        headers.replace("Content-Length:", "Extra:"),
        headers.replace("Content-Length: 64", "Transfer-Encoding: chunked"),
        format!("{headers}\r\nOrigin: http://example.invalid"),
        format!("{headers}\r\nContent-Encoding: gzip"),
    ] {
        let reply = browser.request(&wrong, &[]);
        assert!(reply.starts_with("HTTP/1.1 4"));
        assert!(!reply.contains("access-control-allow-origin"));
    }
    for len in [0, 28, 8 * 1024 * 1024 + 29] {
        let reply = browser.request(&browser.headers(len), &[]);
        assert!(reply.starts_with("HTTP/1.1 413 "));
    }
    let mut modified = browser.encrypt(b"pixels");
    modified[NONCE_LEN] ^= 1;
    browser.post(&modified, 403);
    assert!(session.poll().is_none());
}

#[test]
fn one_decoded_photo_then_shutdown_even_with_other_open_connections() {
    let session = listen();
    let browser = Browser::scan(&session);
    let _idle = browser.connect();
    let other = listen();
    let other_browser = Browser::scan(&other);
    assert_ne!(browser.path, other_browser.path);
    browser.post(&other_browser.encrypt(b"pixels"), 403);
    browser.post(&browser.encrypt(b"invalid"), 422);
    let sent = browser.encrypt(b"pixels");
    browser.post(&sent, 204);
    assert_eq!(
        session.result.recv_timeout(WAIT).unwrap().unwrap(),
        b"pixels"
    );
    assert!(TcpStream::connect_timeout(&browser.address, WAIT).is_err());
    other_browser.post(&sent, 403);
    assert!(other.poll().is_none());
}

fn envelope(photos: &[&[u8]]) -> Vec<u8> {
    let mut bytes = b"LP\x01".to_vec();
    bytes.push(photos.len() as u8);
    for photo in photos {
        bytes.extend_from_slice(&(photo.len() as u32).to_be_bytes());
        bytes.extend_from_slice(photo);
    }
    bytes
}

#[test]
fn batch_rejects_bad_counts_incomplete_entries_and_unframed_data() {
    let jpg: &[u8] = b"\xff\xd8\xffexample";
    let good = envelope(&[jpg, jpg]);
    assert_eq!(photos(jpg, 1).unwrap(), vec![jpg]);
    for i in 0..good.len() {
        assert!(photos(&good[..i], MAX_PHOTOS).is_err());
    }
    for bytes in [
        &b"LP\x01\x02\xff\xff\xff\xff"[..],
        &envelope(&[]),
        &envelope(&[jpg]),
        &envelope(&[jpg, b""]),
        &envelope(&[jpg, b"wrong"]),
        &[good.as_slice(), jpg].concat(),
        &envelope(&[jpg; MAX_PHOTOS + 1]),
    ] {
        assert!(photos(bytes, MAX_PHOTOS).is_err());
    }
    assert_eq!(
        photos(&envelope(&[jpg; MAX_PHOTOS]), MAX_PHOTOS)
            .unwrap()
            .len(),
        MAX_PHOTOS
    );
    assert!(Session::start_batch(&loopback(), 0, |_, _| Ok(())).is_err());
    assert!(Session::start_batch(&loopback(), MAX_PHOTOS + 1, |_, _| Ok(())).is_err());
}

#[test]
fn only_one_complete_selection_is_delivered_in_order() -> Result<()> {
    let session = Session::start_batch(&loopback(), 2, |photos, _| {
        ensure!(photos.iter().all(|p| p.ends_with(&[0xff, 0xd9])));
        Ok(photos.iter().map(|p| p.to_vec()).collect::<Vec<_>>())
    })?;
    let browser = Browser::scan(&session);
    let get = format!("GET {} HTTP/1.1\r\nHost: {}", browser.path, browser.address);
    assert!(browser.request(&get, &[]).contains("data-slots=\"2\""));
    let a = b"\xff\xd8\xffA\xff\xd9";
    let b = b"\xff\xd8\xffB\xff\xd9";
    for invalid in [envelope(&[a, b, a]), envelope(&[a, &b[..4]])] {
        browser.post(&browser.encrypt(&invalid), 422);
        assert!(session.poll().is_none());
    }
    browser.post(&browser.encrypt(&envelope(&[b, a])), 204);
    assert_eq!(session.result.recv_timeout(WAIT)??, vec![b, a]);
    assert!(TcpStream::connect_timeout(&browser.address, WAIT).is_err());
    Ok(())
}

#[test]
fn a_second_upload_cannot_replace_the_first() {
    let session = listen();
    let browser = Browser::scan(&session);
    let photo = browser.encrypt(b"pixels");
    let mut first = browser.connect();
    write!(
        first,
        "{}\r\nExpect: 100-continue\r\n\r\n",
        browser.headers(photo.len())
    )
    .unwrap();
    let mut interim = [0; 25];
    first.read_exact(&mut interim).unwrap();
    assert_eq!(&interim, b"HTTP/1.1 100 Continue\r\n\r\n");
    let reply = browser.request(&browser.headers(photo.len()), &[]);
    assert!(reply.starts_with("HTTP/1.1 409 "));
    first.write_all(&photo).unwrap();
    let mut reply = String::new();
    first.read_to_string(&mut reply).unwrap();
    assert!(reply.starts_with("HTTP/1.1 204 "));
    assert_eq!(
        session.result.recv_timeout(WAIT).unwrap().unwrap(),
        b"pixels"
    );
}

#[test]
fn closing_picker_wakes_an_idle_receiver_and_cancels_partial_uploads() {
    let mut session = listen();
    let browser = Browser::scan(&session);
    let mut pending = browser.connect();
    write!(pending, "{}\r\n\r\npartial", browser.headers(200)).unwrap();
    // Drop signals the receiver without blocking the desktop. On Windows
    // an accepted connection can close before the listener is released.
    // Keep the completion channel so we check both sockets after teardown.
    let completed = std::mem::replace(&mut session.result, mpsc::channel().1);
    drop(session);
    let stopped = completed.recv_timeout(WAIT).unwrap().unwrap_err();
    assert_eq!(stopped.to_string(), "Phone camera stopped");
    let read = pending.read(&mut [0; 1]);
    assert!(
        matches!(read, Ok(0))
            || read.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset)
    );
    assert!(TcpStream::connect_timeout(&browser.address, WAIT).is_err());
}

#[test]
fn deadline_closes_idle_sockets_without_waiting_for_another_frame() {
    let session = Session::listen(
        loopback(),
        Duration::from_millis(100),
        1,
        Purpose::Assistant,
        |_, _| Ok(()),
    )
    .unwrap();
    let browser = Browser::scan(&session);
    let _idle = browser.connect();
    let error = session.result.recv_timeout(WAIT).unwrap().unwrap_err();
    assert!(error.to_string().contains("expired"));
    assert!(session.remaining().is_zero());
    assert!(TcpStream::connect_timeout(&browser.address, WAIT).is_err());
}

#[test]
#[ignore = "optional Playwright Chromium integration, see web/README.md"]
fn browser_sends_one_jpeg_over_loopback_and_multiple_from_one_code() -> Result<()> {
    browser_check(1)?;
    browser_check(4)?;
    browser_check(MAX_PHOTOS)
}

fn browser_check(slots: usize) -> Result<()> {
    use std::process::{Command, Stdio};
    let purpose = if slots == 4 {
        Purpose::Label
    } else {
        Purpose::Assistant
    };
    let session = Session::start_batch_for(&loopback(), slots, purpose, |images, _| {
        let mut sizes = Vec::new();
        for bytes in images {
            ensure!(bytes.starts_with(&[0xff, 0xd8, 0xff]) && bytes.ends_with(&[0xff, 0xd9]));
            sizes.push(bytes.len());
        }
        Ok(sizes)
    })?;
    let mut child = Command::new("node")
        .arg("web/check-browser.cjs")
        .arg(slots.to_string())
        .stdin(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(session.pairing_url().as_bytes())?;
    ensure!(child.wait()?.success(), "Browser check failed");
    let sizes = session.result.recv_timeout(WAIT)??;
    assert!(sizes.iter().sum::<usize>() <= 8 * 1024 * 1024);
    if slots == 4 {
        // Two full-size logos with a 2x2 image between them, preserving the
        // order on the phone after replacement and removal.
        assert_eq!(sizes.len(), 3);
        assert_eq!(sizes[0], sizes[2]);
        assert!(sizes[0] > sizes[1]);
    } else {
        assert_eq!(sizes.len(), slots);
    }
    Ok(())
}
