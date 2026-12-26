//! A temporary, one-transfer inbox. The desktop chooses one private interface and
//! supplies its own image decoder. No camera drivers or OS-specific media APIs.
use anyhow::{anyhow, ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use if_addrs::IfAddr;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    net::{IpAddr, Ipv4Addr, TcpListener},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

mod server;
#[cfg(test)]
mod tests;

const LIFETIME: Duration = Duration::from_secs(3 * 60);
pub const MAX_PHOTOS: usize = 8;

/// Only the type of photo being requested reaches the mobile page. Project
/// names, prompts and other user content never enter the HTML template.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Purpose {
    #[default]
    Assistant,
    Label,
}

// One still is sent as a JPEG. A selection uses the LP v1 envelope, followed
// by a count and a big-endian byte length before each JPEG. Validate the
// entire envelope before any image decoding or attachment takes place.
fn photos(mut bytes: &[u8], slots: usize) -> Result<Vec<&[u8]>> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Ok(vec![bytes]);
    }
    let (&count, payload) = bytes
        .strip_prefix(b"LP\x01")
        .and_then(<[u8]>::split_first)
        .context("Invalid photo selection")?;
    ensure!((2..=slots).contains(&usize::from(count)), "Too many photos");
    let mut result = Vec::with_capacity(usize::from(count));
    bytes = payload;
    for _ in 0..count {
        let (header, payload) = bytes
            .split_first_chunk::<4>()
            .context("Missing photo size")?;
        let (photo, rest) = payload
            .split_at_checked(u32::from_be_bytes(*header) as usize)
            .context("Incomplete photo")?;
        ensure!(
            photo.starts_with(&[0xff, 0xd8, 0xff]),
            "Expected a JPEG photo"
        );
        result.push(photo);
        bytes = rest;
    }
    ensure!(bytes.is_empty(), "Unexpected extra photos");
    Ok(result)
}

#[derive(Clone)]
pub struct Network {
    name: String,
    ip: Ipv4Addr,
    mask: Ipv4Addr,
}

impl Network {
    // Names are hints for presentation only. Never infer reachability or
    // quietly bind to a different adapter based on a naming convention.
    fn kind(&self) -> Option<&'static str> {
        if cfg!(target_os = "linux") && self.name.starts_with("wl") {
            Some("Wi-Fi")
        } else if cfg!(target_os = "linux")
            && (self.name.starts_with("en") || self.name.starts_with("eth"))
        {
            Some("Ethernet")
        } else {
            None
        }
    }

    pub fn label(&self) -> String {
        match self.kind() {
            Some(kind) => format!("{kind} · {} ({})", self.ip, self.name),
            None => format!("{} · {}", self.name, self.ip),
        }
    }

    fn permits(&self, peer: IpAddr) -> bool {
        let IpAddr::V4(ip) = peer else { return false };
        (ip.is_private() || (self.ip.is_loopback() && ip.is_loopback()))
            && (ip & self.mask) == (self.ip & self.mask)
    }
}

/// Inspect active interfaces locally. In particular, do not contact an
/// external IP discovery service or open listeners on every adapter.
pub fn networks() -> Result<Vec<Network>> {
    let mut options = Vec::new();
    for interface in if_addrs::get_if_addrs().context("Cannot list local networks")? {
        if !interface.is_oper_up() || interface.is_p2p() {
            continue;
        }
        if let IfAddr::V4(addr) = interface.addr {
            if addr.ip.is_private() && (1..32).contains(&addr.prefixlen) {
                options.push(Network {
                    name: interface.name,
                    ip: addr.ip,
                    mask: addr.netmask,
                });
            }
        }
    }
    options.sort_by_key(|n| n.ip);
    options.dedup_by_key(|n| n.ip);
    options.sort_by_key(|n| n.kind().is_none());
    ensure!(
        !options.is_empty(),
        "Connect to a private IPv4 network shared with your phone, then try again."
    );
    Ok(options)
}

/// Dropping this handle wakes the listener, cancels any decode and discards
/// uncollected results. There is no background service between transfers.
pub struct Session<T> {
    url: String,
    deadline: Instant,
    cancel: Arc<AtomicBool>,
    _stop: oneshot::Sender<()>,
    result: mpsc::Receiver<Result<T>>,
}

impl<T> Drop for Session<T> {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl<T: Send + 'static> Session<T> {
    /// The decoder runs on the receiver thread. An invalid image can be
    /// retried until the original deadline. Only a successful decode consumes
    /// the code, and only the decoded value is returned to the desktop.
    pub fn start(
        network: &Network,
        decode: impl Fn(&[u8], &AtomicBool) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        Self::listen(network.clone(), LIFETIME, 1, Purpose::Assistant, decode)
    }

    /// Accept a single, authenticated selection. The receiver enforces the
    /// advertised attachment budget even if the page is out of date. A
    /// rejected selection can be corrected and sent again using the same code.
    pub fn start_batch(
        network: &Network,
        slots: usize,
        decode: impl Fn(&[&[u8]], &AtomicBool) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        Self::start_batch_for(network, slots, Purpose::Assistant, decode)
    }

    /// Tailor the on-device instructions to the active desktop picker.
    pub fn start_batch_for(
        network: &Network,
        slots: usize,
        purpose: Purpose,
        decode: impl Fn(&[&[u8]], &AtomicBool) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        ensure!((1..=MAX_PHOTOS).contains(&slots), "Invalid photo limit");
        Self::listen(
            network.clone(),
            LIFETIME,
            slots,
            purpose,
            move |bytes, flag| decode(&photos(bytes, slots)?, flag),
        )
    }

    fn listen(
        network: Network,
        lifetime: Duration,
        slots: usize,
        purpose: Purpose,
        decode: impl Fn(&[u8], &AtomicBool) -> Result<T> + Send + 'static,
    ) -> Result<Self> {
        let listener = TcpListener::bind((network.ip, 0))
            .context("Cannot open phone camera on this network. Choose another connection.")?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let mut random = [0u8; 48];
        SystemRandom::new()
            .fill(&mut random)
            .map_err(|_| anyhow!("Cannot create a pairing code"))?;
        let (token, secret) = random.split_at(16);
        let path = format!("/{}", URL_SAFE_NO_PAD.encode(token));
        let url = format!("http://{address}{path}#{}", URL_SAFE_NO_PAD.encode(secret));
        let deadline = Instant::now() + lifetime;
        let server = server::Server::new(network, address, path, secret, deadline, slots, purpose)?;
        let (stop, stopped) = oneshot::channel();
        let (tx, result) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let run = move || -> Result<T> {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener)?;
                tokio::select! {
                    biased;
                    _ = stopped => Err(anyhow!("Phone camera stopped")),
                    _ = tokio::time::sleep_until(deadline.into()) => {
                        Err(anyhow!("Phone camera expired. Start again for a new code."))
                    }
                    result = server.receive(listener, |bytes| decode(bytes, &flag)) => result,
                }
            })
        };
        thread::Builder::new()
            .name("phone-camera".into())
            .spawn(move || {
                let _ = tx.send(run());
            })
            .context("Cannot start phone camera")?;
        Ok(Self {
            url,
            deadline,
            cancel,
            _stop: stop,
            result,
        })
    }

    /// Secret, for local QR rendering only. Never log or persist this URL.
    pub fn pairing_url(&self) -> &str {
        &self.url
    }

    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    pub fn poll(&self) -> Option<Result<T>> {
        match self.result.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Some(Err(anyhow!("Phone camera stopped. Try again.")))
            }
        }
    }
}
