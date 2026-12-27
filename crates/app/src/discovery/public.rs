//! Versioned public Contents indexes. Search and filtering never go to GitHub.
//! Keep source URLs and hashes in lockstep with docs/catalogs.md.
use super::*;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatalogIndex {
    pub label: &'static str,
    repo: &'static str,
    version: &'static str,
    directory: &'static str,
    entries: &'static [Entry],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub file: &'static str,
    pub title: &'static str,
    pub author: &'static str,
    pub license: &'static str,
    sha256: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listing {
    pub index: &'static CatalogIndex,
    pub entry: &'static Entry,
}

impl std::ops::Deref for Listing {
    type Target = Entry;
    fn deref(&self) -> &Entry {
        self.entry
    }
}

const CONSORTIUM: &str = "3MF Consortium";
const BSD: &str = "BSD-2-Clause";
const PRUSA: &str = "PrusaSlicer contributors";
const AGPL: &str = "AGPL-3.0";

pub static INDEXES: &[CatalogIndex] = &[
    CatalogIndex {
        label: "PrusaSlicer",
        repo: "prusa3d/PrusaSlicer",
        version: "e45e1e9d08781ef3aac1bfaed6af4be1e14b23fb",
        directory: "src/slic3r-shared/test/data",
        entries: &[
            Entry {
                file: "wipe_tower.3mf",
                title: "Wipe tower · MK4 MMU3 · PLA",
                author: PRUSA,
                license: AGPL,
                sha256: "e29ae5594879dd90388aa4db40b42867c9cb6ceaf6d93270f9c1cff19ce3a072",
            },
            Entry {
                file: "fdm_roundtrip1.3mf",
                title: "Dual object · XL 5T · BVOH",
                author: PRUSA,
                license: AGPL,
                sha256: "b5d27c590f33c662a1b36f440669c347835bcab2a66eb9f8056072a66aadfbb3",
            },
            Entry {
                file: "fdm_roundtrip2.3mf",
                title: "Dual object variant · XL 5T · BVOH",
                author: PRUSA,
                license: AGPL,
                sha256: "c3c51baf4bad5fe7b122e608909e5025b6d9ed664237fcffd21ba1b3b4d3dbf7",
            },
        ],
    },
    CatalogIndex {
        label: "3MF samples",
        repo: "3MFConsortium/3mf-samples",
        version: "665e20dc4d7777fd4c9702bca86a2d4028440337",
        directory: "examples/core",
        entries: &[
            Entry {
                file: "dodeca_chain_loop.3mf",
                title: "Dodeca Chain Loop",
                author: "Emmett Lalish",
                license: "CC BY-SA",
                sha256: "b568f94139bc70d8995c646039563833dd1395a6e443fb3e29d38cab068df7d7",
            },
            Entry {
                file: "cylinder.3mf",
                title: "Cylinder",
                author: CONSORTIUM,
                license: BSD,
                sha256: "2a263ec8c0e35a677b3a3fc97941f4596a8df3c071bac94551a4512ae95ca086",
            },
            Entry {
                file: "sphere.3mf",
                title: "Sphere",
                author: CONSORTIUM,
                license: BSD,
                sha256: "6039ea72ed7822ff1441f556fea88b865078e6bd1937887735bf2d42007d8d74",
            },
            Entry {
                file: "box.3mf",
                title: "Box",
                author: CONSORTIUM,
                license: BSD,
                sha256: "d45d18cbbc4f189c2951b5c8c400333c0de633c4b88608dc6f5416b8f7677524",
            },
            Entry {
                file: "torus.3mf",
                title: "Torus",
                author: CONSORTIUM,
                license: BSD,
                sha256: "4072eb3a90d53679e7460269402eacb7652078c4acdca331351e0dc5ccf975c5",
            },
        ],
    },
    CatalogIndex {
        label: "lib3mf",
        repo: "3MFConsortium/lib3mf",
        version: "bfb5df00057fae7e306c511fa7c6ff476dfaad28",
        directory: "SDK/Examples/Files",
        entries: &[
            Entry {
                file: "Helix.3mf",
                title: "Helix",
                author: CONSORTIUM,
                license: BSD,
                sha256: "7f9cbc99f7efc78b076f187e85ffee4cd62baf6761bf85321271a4e6667c96cb",
            },
            Entry {
                file: "Helix.stl",
                title: "Helix",
                author: CONSORTIUM,
                license: BSD,
                sha256: "ea7d113102f14257ca7288334c0562df6e48877780e6ada5d0ae5857d731b8dd",
            },
        ],
    },
];

pub fn all() -> impl Iterator<Item = Listing> {
    INDEXES.iter().flat_map(|index| {
        index
            .entries
            .iter()
            .map(move |entry| Listing { index, entry })
    })
}

pub fn verified_source(url: &str) -> Option<&'static str> {
    all()
        .find(|item| item.url() == url)
        .map(|item| item.index.label)
}

impl Listing {
    pub fn format(self) -> &'static str {
        if self.file.ends_with(".3mf") {
            "3MF"
        } else {
            "STL"
        }
    }
    fn url(self) -> String {
        let index = self.index;
        format!(
            "https://github.com/{}/blob/{}/{}/{}",
            index.repo, index.version, index.directory, self.file
        )
    }
    pub fn source(self) -> Source {
        Source {
            version: self.index.version.into(),
            author: self.author.into(),
            license: self.license.into(),
            url: self.url(),
            retrieved: today(),
            restrictions: format!("{} · revision {}", self.index.label, self.index.version),
            ..Default::default()
        }
    }
    fn verified(self, bytes: Vec<u8>, cancel: &AtomicBool) -> Result<layerwork_import::Imported> {
        ensure!(
            layerwork_storage::digest(&bytes) == self.sha256,
            "The downloaded model changed. Import canceled."
        );
        layerwork_import::read_bytes(Path::new(self.file), bytes, 1., cancel)
    }
    pub fn download(self, cancel: &AtomicBool) -> Result<layerwork_import::Imported> {
        ensure!(!cancel.load(Ordering::Relaxed), "Import canceled");
        let index = self.index;
        let url = format!(
            "https://api.github.com/repos/{}/contents/{}/{}?ref={}",
            index.repo, index.directory, self.file, index.version
        );
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let bytes = rt.block_on(async {
            let client = reqwest::Client::builder()
                .no_proxy()
                .https_only(true)
                .redirect(reqwest::redirect::Policy::none())
                .user_agent(concat!("Layerwork/", env!("CARGO_PKG_VERSION")))
                .timeout(Duration::from_secs(20))
                .build()?;
            let request = async {
                let response = client
                    .get(url)
                    .header(reqwest::header::ACCEPT, "application/vnd.github.raw+json")
                    .send()
                    .await?;
                ensure!(response.status().is_success(), "Source unavailable");
                super::download::receive(response, 1024 * 1024).await
            };
            let stopped = async {
                while !cancel.load(Ordering::Relaxed) {
                    tokio::time::sleep(Duration::from_millis(70)).await;
                }
            };
            tokio::select! {
                _ = stopped => Err(anyhow::anyhow!("Import canceled")),
                result = request => result,
            }
        })?;
        self.verified(bytes, cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_links_are_exact_and_downloads_fail_closed() {
        let stop = AtomicBool::new(true);
        for item in all() {
            assert_eq!(verified_source(&item.url()), Some(item.index.label));
            assert!(verified_source(&(item.url() + "?key=other")).is_none());
            assert!(item.download(&stop).is_err());
            assert!(item.verified(vec![0; 16], &AtomicBool::new(false)).is_err());
        }
    }
    #[test]
    #[ignore = "Manual release verification of public GitHub Contents URLs"]
    fn verify_live_downloads() {
        for item in all() {
            let result = item.download(&AtomicBool::new(false)).unwrap();
            assert!(!result.parts.is_empty(), "{}", item.file);
            if item.index.repo == "prusa3d/PrusaSlicer" {
                assert!(
                    !result.metadata.printer.is_empty()
                        && !result.metadata.filament.is_empty()
                        && !result.metadata.process.is_empty()
                );
            }
        }
    }
}
