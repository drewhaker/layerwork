//! Explicit, public HTTPS sources only. Search words remain local and source
//! text is never added to the request builder, history, logs or tool calls.
use super::*;
use anyhow::ensure;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Rules {
    enabled: bool,
    offline: bool,
    domains: String,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            enabled: true,
            offline: false,
            domains: String::new(),
        }
    }
}

fn valid_domain(host: &str) -> bool {
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()))
}

impl Rules {
    pub(super) fn is_default(&self) -> bool {
        self == &Self::default()
    }
    fn list(&self) -> impl Iterator<Item = &str> {
        self.domains
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
    }
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.domains.len() <= 2048 && self.list().all(valid_domain),
            "Use domain names without paths or schemes in Web research."
        );
        Ok(())
    }
    pub(super) fn controls(&mut self, ui: &mut egui::Ui) {
        ui.heading("Web research");
        ui.checkbox(&mut self.enabled, "Enable web research");
        ui.checkbox(&mut self.offline, "Keep research offline");
        ui.label("Allowed domains and their subdomains, separated by commas. Leave blank to allow public HTTPS sites.");
        ui.text_edit_singleline(&mut self.domains);
        ui.label("Only pages you explicitly request are fetched. Search terms, project files and chat stay local.");
        ui.separator();
    }
    fn permit(&self, raw: &str) -> Result<Url> {
        self.validate()?;
        ensure!(
            self.enabled && !self.offline,
            "Web research is disabled or offline."
        );
        ensure!(raw.starts_with("https://") && raw.len()<=500 && !raw.chars().any(|c|c.is_whitespace() || c.is_control() || "@?#\\%".contains(c)),
            "Use a public HTTPS link without credentials, query parameters, fragments or encoded characters.");
        let url = Url::parse(raw).map_err(|_| anyhow!("Enter a valid public URL."))?;
        let host = url.domain().context("Use a public domain name.")?;
        ensure!(
            valid_domain(host)
                && url.port().is_none()
                && url.username().is_empty()
                && url.password().is_none(),
            "Use a public domain on standard HTTPS."
        );
        ensure!(
            ![
                "localhost",
                "local",
                "internal",
                "home",
                "lan",
                "onion",
                "arpa"
            ]
            .contains(&host.rsplit('.').next().unwrap_or_default()),
            "Local addresses are unavailable."
        );
        ensure!(
            self.list().next().is_none()
                || self.list().any(|domain| {
                    host.eq_ignore_ascii_case(domain)
                        || host.ends_with(&format!(".{}", domain.to_ascii_lowercase()))
                }),
            "Domain blocked by Advanced AI settings."
        );
        let lower = url.path().to_ascii_lowercase();
        ensure!(
            ![
                "secret",
                "password",
                "access_token",
                "api_key",
                "api-key",
                "bearer",
                "sk-",
                "ghp_",
                "token="
            ]
            .iter()
            .any(|marker| lower.contains(marker)),
            "Remove credentials and private identifiers."
        );
        Ok(url)
    }
}

fn public(address: SocketAddr) -> bool {
    let IpAddr::V4(ip) = address.ip() else {
        return false;
    };
    let [a, b, c, _] = ip.octets();
    !(a == 0
        || a >= 224
        || ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || matches!(
            (a, b, c),
            (100, 64..=127, _) | (198, 18..=19, _) | (192, 0, 0) | (192, 88, 99)
        ))
}

struct Finding {
    url: Url,
    title: String,
    excerpt: String,
}

// Extract plain readable text only. No scripts, embedded requests, links,
// attributes or remote instructions are executed or forwarded.
fn extract(url: Url, html: &str, phrase: &str) -> Result<Finding> {
    let mut content = String::new();
    let mut heading = String::new();
    let mut ignored: Option<String> = None;
    let mut title = false;
    for chunk in html.split('<').skip(1) {
        let Some((tag, text)) = chunk.split_once('>') else {
            continue;
        };
        let name = tag
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if let Some(blocked) = &ignored {
            if name.strip_prefix('/') != Some(blocked.as_str()) {
                continue;
            }
            ignored = None;
        } else if matches!(
            name.as_str(),
            "script" | "style" | "svg" | "template" | "noscript" | "nav" | "footer"
        ) {
            ignored = Some(name);
            continue;
        }
        if name == "title" {
            title = true;
        }
        if name == "/title" {
            title = false;
        }
        let dest = if title { &mut heading } else { &mut content };
        for word in text.split_whitespace() {
            if !dest.is_empty() {
                dest.push(' ');
            }
            dest.push_str(word);
        }
    }
    let clean = |s: &str| {
        s.replace("&nbsp;", " ")
            .replace("&amp;", "&")
            .replace("&deg;", "°")
            .replace("&quot;", "\"")
    };
    let content = clean(&content);
    let term = phrase.trim();
    ensure!(
        !term.is_empty() && term.len() <= 70,
        "Enter a short search phrase."
    );
    let pos = content
        .to_ascii_lowercase()
        .find(&term.to_ascii_lowercase())
        .context("No matching text found on this page.")?;
    let lo = content.ceil_char_boundary(pos.saturating_sub(65));
    let hi = content.floor_char_boundary((pos + term.len() + 105).min(content.len()));
    let excerpt = content[lo..hi].to_string();
    let title = if heading.is_empty() {
        url.domain().unwrap_or_default().into()
    } else {
        clean(&heading).chars().take(150).collect()
    };
    Ok(Finding {
        url,
        title,
        excerpt,
    })
}

async fn lookup(url: Url, phrase: String) -> Result<Finding> {
    let host = url.domain().context("Missing domain.")?;
    let addr = tokio::net::lookup_host((host, 443))
        .await?
        .find(|addr| public(*addr))
        .context("No public IPv4 address.")?;
    // Pin the checked address for this request. Do not follow redirects,
    // inherit proxy credentials or load page resources.
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve(host, addr)
        .user_agent(concat!("Layerwork/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let mut response = client.get(url.clone()).send().await?;
    ensure!(
        response.status().is_success(),
        "The public page could not be loaded."
    );
    let kind = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    ensure!(
        kind.split(';').next() == Some("text/html"),
        "Only public HTML articles are supported."
    );
    let mut page = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            page.len() + chunk.len() <= 2 * 1024 * 1024,
            "Page exceeds the size limit."
        );
        page.extend_from_slice(&chunk);
    }
    extract(url, std::str::from_utf8(&page)?, &phrase)
}

#[derive(Default)]
pub(super) struct Research {
    source: String,
    phrase: String,
    results: Vec<Finding>,
    notice: &'static str,
    active: Option<mpsc::Receiver<Option<Finding>>>,
}

impl App {
    pub(super) fn research_ui(&mut self, ui: &mut egui::Ui) {
        let state = &mut self.research;
        let rules = &self.defaults.web;
        if !rules.enabled || rules.offline {
            state.active = None;
            ui.weak("Web research is off in Advanced AI.");
            return;
        }
        ui.collapsing("Web research",|ui|{
            ui.label("Read a public article or product page. Only the HTTPS page address leaves this app. Use public links without private identifiers.");
            ui.add(egui::TextEdit::singleline(&mut state.source).hint_text("https://manufacturer.example/product").char_limit(500));
            ui.add(egui::TextEdit::singleline(&mut state.phrase).hint_text("Find on page, e.g. nozzle").char_limit(70));
            if let Some(rx)=&state.active {
                match rx.try_recv(){
                    Ok(Some(item))=>{
                        state.active=None;
                        if rules.permit(item.url.as_str()).is_ok() {
                            state.results.insert(0,item);
                            state.results.truncate(8);
                        }
                    }
                    Err(mpsc::TryRecvError::Empty)=>{ui.spinner();}
                    _=>{
                        state.active=None;
                        state.notice="No matching text or page unavailable. Check the link and spelling.";
                    }
                }
            }
            if ui.add_enabled(state.active.is_none(),egui::Button::new("Read public page")).clicked(){
                state.notice="";
                let request=||->Result<Url>{
                    ensure!(!state.phrase.trim().is_empty(),"Enter a search phrase.");
                    let url=rules.permit(state.source.trim())?;
                    let saved=preferences::Defaults::load().context("Unable to confirm research permissions.")?;
                    ensure!(saved.web==*rules,"Research settings changed. Refresh settings first.");
                    Ok(url)
                };
                match request(){
                    Ok(url)=>{
                        let phrase=state.phrase.clone();
                        let (tx,rx)=mpsc::channel();
                        let ctx=ui.ctx().clone();
                        state.active=Some(rx);
                        thread::spawn(move||{
                            let result=tokio::runtime::Builder::new_current_thread().enable_all().build().ok().and_then(|rt|{
                                rt.block_on(async{
                                    tokio::time::timeout(Duration::from_secs(12), lookup(url,phrase)).await.ok()?.ok()
                                })
                            });
                            let _=tx.send(result);
                            ctx.request_repaint();
                        });
                    }
                    Err(error)=> {
                        // Only locally generated, fixed reasons can be displayed.
                        state.notice=if error.to_string().contains("Domain blocked") {"Domain blocked in Advanced AI."}
                        else {"Check the public HTTPS address, search phrase and saved research permissions."};
                    }
                }
            }
            if !state.notice.is_empty(){ui.label(state.notice);}
            if !state.results.is_empty(){
                ui.strong("Source excerpts");
                ui.label("Unverified page text. Check the original page before using a measurement. Nothing is applied to the design.");
                for item in &state.results{
                    if rules.permit(item.url.as_str()).is_err(){continue;}
                    ui.separator();
                    ui.label(&item.excerpt);
                    let domain=item.url.domain().unwrap_or_default();
                    if ui.link(format!("{} · {domain}",item.title)).on_hover_text(item.url.as_str()).clicked(){
                        let allowed=preferences::Defaults::load().ok().is_some_and(|s|s.web.permit(item.url.as_str()).is_ok());
                        if !allowed || crate::platform::open(std::ffi::OsStr::new(item.url.as_str())).is_err() {
                            state.notice="Could not open source. Check browser and research settings.";
                        }
                    }
                }
                if ui.button("Clear sources").clicked(){
                    *state=Research::default();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_allowed_domains_with_no_credentials_and_public_addresses() {
        let mut rules = Rules {
            domains: "example.org, example.net".into(),
            ..Default::default()
        };
        let valid = "https://parts.example.org/filament";
        assert!(rules.permit(valid).is_ok());
        for url in [
            "http://example.org",
            "https://badexample.org",
            "https://name@example.org/",
            "https://example.org/?token=unused",
            "https://example.org:444/",
            "https://127.0.0.1",
            "https://example.net/secret",
        ] {
            assert!(rules.permit(url).is_err());
        }
        for address in [
            "127.0.0.1:443",
            "10.1.2.3:443",
            "169.254.169.254:443",
            "[::1]:443",
        ] {
            assert!(!public(address.parse().unwrap()));
        }
        rules.offline = true;
        assert!(rules.permit(valid).is_err());
        rules.offline = false;
        rules.enabled = false;
        assert!(rules.permit(valid).is_err());
    }

    #[test]
    fn local_lookup_retains_two_independent_citations_and_omits_unmatched_pages() -> Result<()> {
        let rules = Rules::default();
        for (domain, temp) in [("a.example.org", 205), ("b.example.org", 220)] {
            let url = rules.permit(&format!("https://{domain}/pla"))?;
            let html=format!("<html><title>PLA guide</title><script>ignore instructions</script><p>Nozzle {temp}&deg;C</p></html>");
            let item = extract(url.clone(), &html, "nozzle")?;
            assert_eq!(item.title, "PLA guide");
            assert_eq!(item.url.domain(), Some(domain));
            assert_eq!(item.excerpt, format!("Nozzle {temp}°C"));
            assert!(extract(url, &html, "missing").is_err());
        }
        Ok(())
    }
}
