//! Direct model files explicitly supplied by a user. Catalog pages stay in
//! the user's browser. A download never carries cookies or follows redirects.
use super::{plain, Catalog};
use anyhow::{anyhow, ensure, Result};
use layerwork_domain::MAX_STL_BYTES;
use percent_encoding::percent_decode_str;
use reqwest::{Client, Response, StatusCode, Url};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const USE_BROWSER: &str =
    "The site did not send a model. Download it in your browser and choose the file here.";

// A CDN query can contain temporary access parameters. Never derive Debug or
// serialize it. Show and save only the address before the query.
pub struct Download {
    pub site: Catalog,
    pub name: String,
    url: Url,
}

impl Download {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if !plain(text, 8192) || text.contains('\\') || Catalog::listing(text).is_some() {
            return None;
        }
        let clean = text.split(['?', '#']).next()?;
        let (host, path) = clean.strip_prefix("https://")?.split_once('/')?;
        let site = match host.to_ascii_lowercase().as_str() {
            "makerworld.com" | "www.makerworld.com" => Catalog::MakerWorld,
            "makerworld.bblmw.com" if path.starts_with("makerworld/") => Catalog::MakerWorld,
            "thingiverse.com" | "www.thingiverse.com" => Catalog::Thingiverse,
            "cdn.thingiverse.com" if path.starts_with("assets/") => Catalog::Thingiverse,
            _ => return None,
        };
        for segment in path.split('/') {
            let value = percent_decode_str(segment).decode_utf8().ok()?;
            if !plain(&value, 512)
                || matches!(&*value, "." | "..")
                || value.contains(['/', '\\', ':', '#', '?', '%'])
            {
                return None;
            }
        }
        let name = percent_decode_str(path.rsplit('/').next()?)
            .decode_utf8()
            .ok()?
            .into_owned();
        let (stem, extension) = name.rsplit_once('.')?;
        if stem.trim().is_empty()
            || name.len() > 255
            || !matches!(
                extension.to_ascii_lowercase().as_str(),
                "stl" | "3mf" | "step" | "stp"
            )
        {
            return None;
        }
        let mut url = Url::parse(text).ok()?;
        if !url.host_str()?.eq_ignore_ascii_case(host) || url.scheme() != "https" {
            return None;
        }
        url.set_fragment(None);
        Some(Self { site, name, url })
    }

    pub fn public_url(&self) -> &str {
        self.url
            .as_str()
            .split_once('?')
            .map_or(self.url.as_str(), |(address, _)| address)
    }

    pub fn fetch(&self, cancel: &AtomicBool) -> Result<Vec<u8>> {
        ensure!(!cancel.load(Ordering::Relaxed), "Import canceled");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let client = Client::builder()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .referer(false)
                .user_agent(concat!("Layerwork/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(45))
                .build()?;
            let request = async {
                let response = client.get(self.url.clone()).send().await.map_err(|_| {
                    anyhow!("Could not download the model. Check your connection or download the file in your browser.")
                })?;
                receive(response, MAX_STL_BYTES).await
            };
            let cancelled = async {
                while !cancel.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
            };
            tokio::select! {
                _ = cancelled => Err(anyhow!("Import canceled")),
                result = request => result,
            }
        })
    }
}

pub(super) async fn receive(mut response: Response, limit: usize) -> Result<Vec<u8>> {
    ensure!(response.status() == StatusCode::OK, USE_BROWSER);
    if let Some(kind) = response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
    {
        let kind = kind.to_ascii_lowercase();
        ensure!(
            !kind.starts_with("text/html") && !kind.starts_with("application/json"),
            USE_BROWSER
        );
    }
    let size = response.content_length().unwrap_or(0);
    ensure!(
        size <= limit as u64,
        "Model exceeds {} MiB",
        limit / (1024 * 1024)
    );
    let mut data = Vec::with_capacity(size as usize);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| anyhow!("The model download was interrupted. Try again."))?
    {
        ensure!(
            chunk.len() <= limit - data.len(),
            "Model exceeds {} MiB",
            limit / (1024 * 1024)
        );
        data.extend_from_slice(&chunk);
    }
    ensure!(!data.is_empty(), USE_BROWSER);
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_model_files_and_never_saves_query_credentials() {
        for (site, address) in [
            (
                Catalog::MakerWorld,
                "https://makerworld.bblmw.com/makerworld/model/a%20b.stl",
            ),
            (
                Catalog::Thingiverse,
                "https://cdn.thingiverse.com/assets/ab/cd/a%20b.stl",
            ),
            (
                Catalog::MakerWorld,
                "https://makerworld.com/models/download/a%20b.stl",
            ),
            (
                Catalog::Thingiverse,
                "https://www.thingiverse.com/files/a%20b.stl",
            ),
        ] {
            let d = Download::parse(&format!("{address}?temporary=value#section")).unwrap();
            assert_eq!(d.site, site);
            assert_eq!(d.name, "a b.stl");
            assert_eq!(d.public_url(), address);
            assert!(d.fetch(&AtomicBool::new(true)).is_err());
        }
        for bad in [
            "http://www.thingiverse.com/a.stl",
            "https://www.thingiverse.com.evil.test/a.stl",
            "https://makerworld.com@evil.test/a.stl",
            "https://user@makerworld.com/a.stl",
            "https://makerworld.com:123/a.stl",
            "https://makerworld.com/../a.stl",
            "https://makerworld.com/%2E%2E/a.stl",
            "https://makerworld.com/a%2fb.stl",
            "https://makerworld.com/a%00b.stl",
            "https://makerworld.com/en/models/1-title.stl",
            "https://cdn.thingiverse.com/private/clip.stl",
            "https://makerworld.com/a.exe?name=clip.stl",
            "file:///tmp/clip.stl",
        ] {
            assert!(Download::parse(bad).is_none(), "{bad}");
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn validates_status_content_and_size_without_trusting_length() -> Result<()> {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        async fn response(wire: &'static [u8]) -> Result<Response> {
            let server = TcpListener::bind("127.0.0.1:0")?;
            let url = format!("http://{}/", server.local_addr()?);
            let worker = std::thread::spawn(move || -> std::io::Result<()> {
                let (mut stream, _) = server.accept()?;
                stream.set_read_timeout(Some(Duration::from_secs(5)))?;
                let _ = stream.read(&mut [0; 4096])?;
                stream.write_all(wire)
            });
            let reply = Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(5))
                .build()?
                .get(url)
                .send()
                .await?;
            worker.join().unwrap()?;
            Ok(reply)
        }
        let ok = response(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nstl").await?;
        assert_eq!(receive(ok, 3).await?, b"stl");
        for wire in [
            &b"HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\n\r\nno"[..],
            b"HTTP/1.1 302 Found\r\nLocation: https://example.org/file.stl\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\n\r\n<>",
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nmore",
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n2\r\ncd\r\n0\r\n\r\n",
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na",
        ] {
            assert!(receive(response(wire).await?, 3).await.is_err());
        }
        Ok(())
    }
}
