//! Bring-your-own-download catalog adapters. Only a user-entered query ever
//! reaches the browser. Listing URLs and attribution stay inert project data.
use crate::document::Source;
use anyhow::{ensure, Context, Result};
use std::{
    fmt::Write,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Catalog {
    MakerWorld,
    Thingiverse,
}

impl Catalog {
    pub fn name(self) -> &'static str {
        match self {
            Self::MakerWorld => "MakerWorld",
            Self::Thingiverse => "Thingiverse",
        }
    }

    pub fn search_url(self, q: &str) -> Result<String> {
        ensure!(plain(q, 256), "Enter a search up to 256 bytes on one line");
        let mut url = match self {
            Self::MakerWorld => String::from("https://makerworld.com/en/search/models?keyword="),
            Self::Thingiverse => String::from("https://www.thingiverse.com/search?q="),
        };
        // Encode UTF-8 as one query value. A pasted '&', '#', '%', or link
        // cannot change the destination or supply other query fields.
        for byte in q.trim().bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                url.push(byte as char);
            } else {
                write!(url, "%{byte:02X}")?;
            }
        }
        Ok(url)
    }

    fn browser(self, q: &str) -> Result<Command> {
        let mut command = Command::new("/usr/bin/gio");
        command
            .arg("open")
            .arg(self.search_url(q)?)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        Ok(command)
    }

    pub fn open_search(self, q: &str) -> Result<()> {
        let status = self
            .browser(q)?
            .status()
            .context("Cannot launch the browser. Install libglib2.0-bin or copy the search URL.")?;
        ensure!(
            status.success(),
            "Set your default browser or copy the search URL"
        );
        Ok(())
    }

    /// Check the supplied record before presenting an import for approval.
    /// A matching URL establishes neither authorship nor a grant of rights.
    pub fn validate(self, source: &Source) -> Result<()> {
        let listing = source
            .url
            .strip_prefix("https://")
            .and_then(|url| url.split_once('/'))
            .is_some_and(|(host, path)| match self {
                Self::MakerWorld => domain(host, "makerworld.com") && makerworld(path),
                Self::Thingiverse => domain(host, "thingiverse.com") && thingiverse(path),
            });
        ensure!(
            source.url.len() <= 2048 && listing,
            "Enter a direct HTTPS {} model page without query parameters",
            self.name()
        );
        ensure!(
            entry(&source.author, 256) && !placeholder(&source.author),
            "Enter the creator shown on the listing"
        );
        ensure!(
            entry(&source.license, 512) && !placeholder(&source.license),
            "Check the listing and record its exact license before importing"
        );
        ensure!(
            entry(&source.restrictions, 2048),
            "Record how the model may be modified and shared. Enter None only if verified."
        );
        ensure!(
            valid_date(&source.retrieved) && source.retrieved <= today(),
            "Enter the retrieval date as YYYY-MM-DD in UTC, no later than today"
        );
        Ok(())
    }
}

fn plain(text: &str, max: usize) -> bool {
    text.len() <= max
        && !text.trim().is_empty()
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

fn entry(text: &str, max: usize) -> bool {
    plain(text, max)
        && text.chars().any(char::is_alphanumeric)
        && !matches!(
            text.trim().to_ascii_lowercase().as_str(),
            "unknown" | "unsure" | "tbd" | "unverified" | "pending" | "not specified"
        )
}

fn placeholder(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "none" | "n/a" | "not available"
    )
}

fn domain(host: &str, name: &str) -> bool {
    host.eq_ignore_ascii_case(name)
        || host
            .strip_prefix("www.")
            .is_some_and(|h| h.eq_ignore_ascii_case(name))
}

fn identifier(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u64>().is_ok_and(|id| id > 0)
}

fn makerworld(path: &str) -> bool {
    let page = match path.split_once('#') {
        None => path,
        Some((page, fragment)) if fragment.strip_prefix("profileId-").is_some_and(identifier) => {
            page
        }
        _ => return false,
    };
    // Shared links can omit the language or contain a regional locale.
    let slug = if let Some(rest) = page.strip_prefix("models/") {
        rest
    } else if let Some((locale, rest)) = page.split_once("/models/") {
        let mut fields = locale.splitn(2, '-');
        let lang = fields.next().unwrap_or_default();
        let letters = |s: &str| s.bytes().all(|b| b.is_ascii_alphabetic());
        if !(2..=3).contains(&lang.len())
            || !letters(lang)
            || fields
                .next()
                .is_some_and(|r| !(2..=4).contains(&r.len()) || !letters(r))
        {
            return false;
        }
        rest
    } else {
        return false;
    };
    let slug = slug.strip_suffix('/').unwrap_or(slug);
    match slug.split_once('-') {
        None => identifier(slug),
        Some((id, name)) => {
            identifier(id)
                && !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_.".contains(c))
        }
    }
}

fn thingiverse(path: &str) -> bool {
    let page = match path.split_once('#') {
        None => path,
        Some((page, "Summary" | "Files" | "Makes" | "Remixes" | "Comments" | "Apps")) => page,
        _ => return false,
    };
    page.strip_suffix('/')
        .unwrap_or(page)
        .strip_prefix("thing:")
        .is_some_and(identifier)
}

fn month_days(year: u32) -> [u32; 12] {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    [
        31,
        28 + u32::from(leap),
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ]
}

pub(crate) fn valid_date(text: &str) -> bool {
    if text.len() != 10
        || !text.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
    {
        return false;
    }
    let year = text[0..4].parse().unwrap_or_default();
    let month = text[5..7].parse::<usize>().unwrap_or_default();
    let day = text[8..10].parse().unwrap_or_default();
    (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=month_days(year)[month - 1]).contains(&day)
}

fn date_from_epoch_days(mut days: u64) -> String {
    for year in 1970..=9999 {
        let months = month_days(year);
        let total = u64::from(months.iter().sum::<u32>());
        if days >= total {
            days -= total;
            continue;
        }
        for (month, count) in months.into_iter().enumerate() {
            if days < u64::from(count) {
                return format!("{year:04}-{:02}-{:02}", month + 1, days + 1);
            }
            days -= u64::from(count);
        }
    }
    String::new()
}

pub fn today() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| date_from_epoch_days(elapsed.as_secs() / 86_400))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(url: &str) -> Source {
        Source {
            url: url.into(),
            author: "Prints by Éva".into(),
            license: "CC BY 4.0".into(),
            restrictions: "Credit the creator and indicate changes".into(),
            retrieved: "2024-02-29".into(),
            ..Source::default()
        }
    }

    #[test]
    fn searches_pass_one_encoded_value_to_gio_without_a_shell() -> Result<()> {
        for (catalog, base) in [
            (
                Catalog::MakerWorld,
                "https://makerworld.com/en/search/models?keyword=",
            ),
            (
                Catalog::Thingiverse,
                "https://www.thingiverse.com/search?q=",
            ),
        ] {
            let command = catalog.browser(" M3 & Ø?#=+% $() ")?;
            assert_eq!(command.get_program(), "/usr/bin/gio");
            let expected = format!("{base}M3%20%26%20%C3%98%3F%23%3D%2B%25%20%24%28%29");
            let arguments = command.get_args().collect::<Vec<_>>();
            assert_eq!(arguments, ["open", expected.as_str()]);
            for q in [" ", "a\nb", "a\u{202e}b", &"z".repeat(257)] {
                assert!(catalog.search_url(q).is_err());
            }
            assert!(catalog.open_search("").is_err());
        }
        Ok(())
    }

    #[test]
    fn each_site_accepts_only_its_own_listing_urls() {
        for (site, other, links) in [
            (
                Catalog::MakerWorld,
                Catalog::Thingiverse,
                [
                    "https://makerworld.com/en/models/12345-widget#profileId-234",
                    "https://makerworld.com/models/12345",
                    "https://www.makerworld.com/zh-CN/models/12345-配件/",
                ],
            ),
            (
                Catalog::Thingiverse,
                Catalog::MakerWorld,
                [
                    "https://www.thingiverse.com/thing:12345",
                    "https://thingiverse.com/thing:12345/",
                    "https://www.thingiverse.com/thing:12345#Files",
                ],
            ),
        ] {
            for url in links {
                assert!(site.validate(&source(url)).is_ok());
                assert!(other.validate(&source(url)).is_err());
            }
        }
        for url in [
            "https://makerworld.com.evil.test/en/models/1",
            "https://makerworld.com@evil.test/en/models/1",
            "https://makerworld.com/en/search/models?keyword=test",
            "https://makerworld.com/en/models/1/../../file",
            "https://makerworld.com/download/models/1",
            "https://makerworld.com/en/models/1-%2Foutside",
            "https://makerworld.com/en/models/1#profileId-evil",
            "https://www.thingiverse.com/thing:0",
            "https://www.thingiverse.com/thing:123/download",
            "https://www.thingiverse.com/thing:123?session=test",
            "http://www.thingiverse.com/thing:123",
            "file:///tmp/thing:123",
            "javascript:alert(1)",
        ] {
            for site in [Catalog::MakerWorld, Catalog::Thingiverse] {
                assert!(site.validate(&source(url)).is_err(), "{url}");
            }
        }
    }

    #[test]
    fn review_requires_usable_attribution_and_checked_terms() {
        let site = Catalog::MakerWorld;
        let valid = source("https://makerworld.com/en/models/10");
        for bad in [
            Source {
                author: String::new(),
                ..valid.clone()
            },
            Source {
                author: "a\u{202e}b".into(),
                ..valid.clone()
            },
            Source {
                license: "unknown".into(),
                ..valid.clone()
            },
            Source {
                license: "N/A".into(),
                ..valid.clone()
            },
            Source {
                retrieved: "9999-12-31".into(),
                ..valid.clone()
            },
            Source {
                restrictions: "   ".into(),
                ..valid.clone()
            },
            Source {
                restrictions: "short\ncommand".into(),
                ..valid.clone()
            },
        ] {
            assert!(site.validate(&bad).is_err());
        }
        let free = Source {
            license: "CC0".into(),
            restrictions: "None".into(),
            ..valid
        };
        assert!(site.validate(&free).is_ok());
    }

    #[test]
    fn utc_dates_validate_days_months_and_leap_years() {
        assert_eq!(date_from_epoch_days(0), "1970-01-01");
        assert_eq!(date_from_epoch_days(11_016), "2000-02-29");
        assert_eq!(date_from_epoch_days(20_089), "2025-01-01");
        assert!(valid_date(&today()));
        for invalid in [
            "",
            "2024-1-01",
            "2024-00-01",
            "2024-13-01",
            "2024-01-00",
            "2024-04-31",
            "2023-02-29",
            "2100-02-29",
            "2024-01-０",
        ] {
            assert!(!valid_date(invalid));
        }
    }
}
