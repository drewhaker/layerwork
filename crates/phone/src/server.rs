use super::{Network, Purpose};
use anyhow::{anyhow, Result};
use futures_util::{stream::FuturesUnordered, StreamExt};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    body::{Bytes, Incoming},
    header,
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use std::{
    cell::Cell,
    convert::Infallible,
    net::SocketAddr,
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::timeout,
};

// The same 8 MiB ceiling applies to one image or an entire selection.
const MAX_BODY: usize = 8 * 1024 * 1024 + NONCE_LEN + 16;
const MAX_CONNECTIONS: usize = 6;
fn page(slots: usize, purpose: Purpose) -> Bytes {
    include_str!("../web/index.html")
        .replace(
            "<!--LOGO-->",
            include_str!("../../../packaging/layerwork.svg"),
        )
        .replace("<!--SLOTS-->", &slots.to_string())
        .replace(
            "<!--PURPOSE-->",
            match purpose {
                Purpose::Assistant => "assistant",
                Purpose::Label => "label",
            },
        )
        .replace("/*CIPHER*/", include_str!("../web/chacha20poly1305.min.js"))
        .replace("/*CAPTURE*/", include_str!("../web/capture.js"))
        .into()
}

pub(super) struct Server {
    network: Network,
    host: String,
    path: String,
    key: LessSafeKey,
    deadline: Instant,
    upload: Semaphore,
    page: Bytes,
}

impl Server {
    pub(super) fn new(
        network: Network,
        address: SocketAddr,
        path: String,
        secret: &[u8],
        deadline: Instant,
        slots: usize,
        purpose: Purpose,
    ) -> Result<Self> {
        let key = UnboundKey::new(&CHACHA20_POLY1305, secret)
            .map_err(|_| anyhow!("Cannot set up phone encryption"))?;
        Ok(Self {
            network,
            host: address.to_string(),
            path,
            key: LessSafeKey::new(key),
            deadline,
            upload: Semaphore::new(1),
            page: page(slots, purpose),
        })
    }

    pub(super) async fn receive<T>(
        &self,
        listener: TcpListener,
        decode: impl Fn(&[u8]) -> Result<T>,
    ) -> Result<T> {
        // Browsers can preconnect an idle socket before opening the one they
        // actually use. Bound the number, lifetime and buffers of both.
        let mut connections = FuturesUnordered::new();
        loop {
            tokio::select! {
                Some(result) = connections.next(), if !connections.is_empty() => {
                    if let Some(selection) = result {
                        return Ok(selection);
                    }
                }
                incoming = listener.accept(), if connections.len() < MAX_CONNECTIONS => {
                    let (stream, peer) = incoming?;
                    if self.network.permits(peer.ip()) {
                        connections.push(self.connection(stream, &decode));
                    }
                }
            }
        }
    }

    async fn connection<T>(
        &self,
        stream: TcpStream,
        decode: &impl Fn(&[u8]) -> Result<T>,
    ) -> Option<T> {
        let accepted = Cell::new(None);
        let service = service_fn(|request| async {
            let status = self.request(request, decode, &accepted).await;
            let body = if status == StatusCode::OK {
                self.page.clone()
            } else {
                Bytes::new()
            };
            let response = Response::builder()
                .status(status)
                .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
                .header(header::CACHE_CONTROL, "no-store")
                .header(header::REFERRER_POLICY, "same-origin")
                .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
                .header(header::CONTENT_SECURITY_POLICY, "default-src 'none'; img-src blob: data:; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'")
                .body(Full::new(body))
                .expect("fixed response headers");
            Ok::<_, Infallible>(response)
        });
        let mut http = http1::Builder::new();
        http.keep_alive(false)
            .max_headers(48)
            .max_buf_size(16 * 1024)
            .timer(TokioTimer::new())
            .header_read_timeout(Duration::from_secs(5));
        // Finish writing the acknowledgement before returning the selection.
        // A malformed, idle or disconnected peer cannot end the pairing.
        let _ = timeout(
            Duration::from_secs(30),
            http.serve_connection(TokioIo::new(stream), service),
        )
        .await;
        accepted.into_inner()
    }

    async fn request<T>(
        &self,
        request: Request<Incoming>,
        decode: &impl Fn(&[u8]) -> Result<T>,
        accepted: &Cell<Option<T>>,
    ) -> StatusCode {
        let headers = request.headers();
        let single = |name| {
            let mut values = headers.get_all(name).iter();
            let value = values.next()?.to_str().ok()?;
            values.next().is_none().then_some(value)
        };
        if single(header::HOST) != Some(self.host.as_str())
            || request.uri().scheme().is_some()
            || request.uri().authority().is_some()
            || request.uri().path() != self.path
            || request.uri().query().is_some()
        {
            return StatusCode::NOT_FOUND;
        }
        if request.method() == Method::GET {
            return StatusCode::OK;
        }
        if request.method() != Method::POST {
            return StatusCode::METHOD_NOT_ALLOWED;
        }
        if single(header::ORIGIN) != Some(format!("http://{}", self.host).as_str()) {
            return StatusCode::FORBIDDEN;
        }
        if single(header::CONTENT_TYPE) != Some("application/octet-stream")
            || headers.contains_key(header::CONTENT_ENCODING)
            || headers.contains_key(header::TRANSFER_ENCODING)
        {
            return StatusCode::UNSUPPORTED_MEDIA_TYPE;
        }
        let Some(len) = single(header::CONTENT_LENGTH).and_then(|s| s.parse::<usize>().ok()) else {
            return StatusCode::LENGTH_REQUIRED;
        };
        if !(NONCE_LEN + CHACHA20_POLY1305.tag_len() + 1..=MAX_BODY).contains(&len) {
            return StatusCode::PAYLOAD_TOO_LARGE;
        }
        let Ok(permit) = self.upload.try_acquire() else {
            return StatusCode::CONFLICT;
        };
        let Ok(body) = Limited::new(request.into_body(), len).collect().await else {
            return StatusCode::BAD_REQUEST;
        };
        let mut bytes = body.to_bytes().to_vec();
        if bytes.len() != len {
            return StatusCode::BAD_REQUEST;
        }
        let (nonce, encrypted) = bytes.split_at_mut(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).expect("fixed size nonce");
        let Ok(payload) = self.key.open_in_place(nonce, Aad::empty(), encrypted) else {
            return StatusCode::FORBIDDEN;
        };
        let Ok(selection) = decode(payload) else {
            return StatusCode::UNPROCESSABLE_ENTITY;
        };
        if Instant::now() >= self.deadline {
            return StatusCode::GONE;
        }
        // No other pending connection may win while Hyper flushes this 204.
        permit.forget();
        accepted.set(Some(selection));
        StatusCode::NO_CONTENT
    }
}
