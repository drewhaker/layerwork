//! Local project checkpoints and the user's material and export library.
pub mod health;
use anyhow::{anyhow, ensure, Context, Result};
use layerwork_fs::{is_plain_dir, open_regular, sync_directory, EditorLock};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Stdio,
};
use tempfile::NamedTempFile;
use uuid::Uuid;

/// Test the linked SQLite library without opening or altering any user data.
pub fn check_search_runtime() -> Result<&'static str> {
    let db = rusqlite::Connection::open_in_memory()?;
    db.execute_batch(
        "CREATE VIRTUAL TABLE check_fts USING fts5(note);
                       INSERT INTO check_fts(note) VALUES('sample');",
    )?;
    let count: i64 = db.query_row(
        "SELECT count(*) FROM check_fts WHERE check_fts MATCH 'sample'",
        [],
        |r| r.get(0),
    )?;
    ensure!(count == 1, "SQLite full-text search is unavailable");
    Ok(rusqlite::version())
}

const MAX_SOURCE_BYTES: u64 = 64 * 1024 * 1024;

fn check_asset_hash(hash: &str) -> Result<()> {
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid source asset hash"
    );
    Ok(())
}

fn is_git_oid(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn canonical(bytes: &[u8]) -> Result<Vec<u8>> {
    Ok(serde_json::to_vec_pretty(&serde_json::from_slice::<
        serde_json::Value,
    >(bytes)?)?)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("missing parent directory")?;
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    sync_directory(dir)?;
    Ok(())
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    git_index(root, args, None)
}
fn git_index(root: &Path, args: &[&str], index: Option<&Path>) -> Result<Vec<u8>> {
    run_git(root, args, index, Stdio::null())
}
fn git_path(root: &Path, before: &[&str], path: &Path, after: &[&str]) -> Result<Vec<u8>> {
    let path = layerwork_fs::command_path(path);
    let mut args: Vec<_> = before.iter().map(OsStr::new).collect();
    args.push(path.as_os_str());
    args.extend(after.iter().map(OsStr::new));
    run_git(root, &args, None, Stdio::null())
}

fn hash_file(root: &Path, path: &Path) -> Result<String> {
    let output = run_git(
        root,
        &["hash-object", "-w", "--no-filters", "--stdin"],
        None,
        Stdio::from(layerwork_fs::open_regular(path)?),
    )?;
    Ok(String::from_utf8(output)?.trim().to_owned())
}

fn run_git(
    root: &Path,
    args: &[impl AsRef<OsStr>],
    index: Option<&Path>,
    input: Stdio,
) -> Result<Vec<u8>> {
    let mut command = layerwork_fs::console_command("git");
    #[cfg(windows)]
    command.args(["-c", "core.longpaths=true"]);
    if let Some(index) = index {
        command.env(
            "GIT_INDEX_FILE",
            layerwork_fs::command_path(index).as_os_str(),
        );
    }
    let result = command
        .current_dir(layerwork_fs::command_path(root))
        .stdin(input)
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            // A Git for Windows installation may default to converting LF to
            // CRLF. Content-addressed sources must keep their original bytes.
            "-c",
            "core.autocrlf=false",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "tag.gpgSign=false",
            "-c",
            "user.name=Layerwork",
            "-c",
            "user.email=layerwork@localhost",
        ])
        .args(args)
        .output()
        .context("install Git to work with local projects")?;
    ensure!(
        result.status.success(),
        "Git: {}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(result.stdout)
}
fn line(root: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8(git(root, args)?)?.trim().to_owned())
}
#[derive(Serialize, Deserialize)]
struct Metadata {
    schema_version: u32,
    project_id: String,
    display_name: String,
    units: String,
    scene: String,
}

#[derive(Deserialize, Serialize)]
struct PendingCommit {
    branch: String,
    old: String,
    new: String,
    paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    pub title: String,
    pub committed_at: u64,
}

pub struct Project {
    metadata_commit: Option<String>,
    root: PathBuf,
    meta: Metadata,
    editor_lock: Option<EditorLock>,
    expected: RefCell<String>,
    expected_branch: RefCell<String>,
}

impl Project {
    pub fn create(path: &Path, name: &str, scene: &[u8]) -> Result<Self> {
        Self::initialize(path, name, scene, std::iter::empty())?;
        Self::open(path)
    }
    fn initialize(
        path: &Path,
        name: &str,
        scene: &[u8],
        assets: impl Iterator<Item = Result<(String, Vec<u8>)>>,
    ) -> Result<()> {
        let bytes = canonical(scene)?;
        let name = management::valid_name(name)?;
        fs::create_dir_all(path)?;
        ensure!(
            is_plain_dir(path) && fs::read_dir(path)?.next().is_none(),
            "choose an empty project directory"
        );
        git(path, &["init", "-b", "main"])?;
        let meta = Metadata {
            schema_version: 1,
            project_id: Uuid::new_v4().to_string(),
            display_name: name.into(),
            units: "mm".into(),
            scene: "models/scene.json".into(),
        };
        write_atomic(
            &path.join("project.json"),
            &serde_json::to_vec_pretty(&meta)?,
        )?;
        write_atomic(&path.join("models/scene.json"), &bytes)?;
        fs::create_dir_all(path.join("assets"))?;
        let mut files = vec!["add", "--force", "--", "project.json", "models/scene.json"];
        let mut assets = assets.peekable();
        if assets.peek().is_some() {
            files.push("assets");
        }
        for asset in assets {
            let (hash, bytes) = asset?;
            write_atomic(&path.join("assets").join(hash), &bytes)?;
        }
        git(path, &files)?;
        git(path, &["commit", "-m", "Create project"])?;
        Ok(())
    }
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_expected(path, None)
    }
    /// A path from the project picker can go stale. Check the identity before
    /// taking ownership of an editor lock or recovering any pending writes.
    pub fn open_listed(entry: &ProjectRecord) -> Result<Self> {
        Self::open_expected(&entry.root, Some(&entry.id))
            .context("Cannot open the selected project. Refresh Projects and choose it again.")
    }
    fn open_expected(path: &Path, expected: Option<&str>) -> Result<Self> {
        if expected.is_some() {
            ensure!(is_plain_dir(path), "Project folder was replaced");
        }
        let root = path.canonicalize()?;
        ensure!(
            is_plain_dir(&root.join(".git")),
            "select a Layerwork project root"
        );
        let read_metadata = || -> Result<Metadata> {
            let file = open_regular(&root.join("project.json"))?;
            Ok(serde_json::from_reader(std::io::BufReader::new(file))?)
        };
        let meta = read_metadata()?;
        ensure!(meta.schema_version > 0, "invalid project schema version");
        Uuid::parse_str(&meta.project_id)?;
        ensure!(
            expected.is_none_or(|id| id == meta.project_id),
            "Another project now occupies that folder"
        );
        // A newer project's journal and draft layout may be incompatible.
        // Leave even its private Git directory untouched while inspecting it.
        let editor_lock = if meta.schema_version == 1 {
            let dir = root.join(".git/layerwork");
            fs::create_dir_all(&dir)?;
            ensure!(is_plain_dir(&dir), "Invalid local project directory");
            let path = dir.join("editor.lock");
            let lock = EditorLock::acquire(&path).map_err(|error| {
                if error.kind() == std::io::ErrorKind::WouldBlock {
                    anyhow!("project is open in another editor")
                } else {
                    anyhow!(error).context("Could not lock project for editing")
                }
            })?;
            ensure!(lock.matches(&path)?, "Project moved while opening");
            if expected.is_some() {
                let current = read_metadata()?;
                ensure!(
                    current.project_id == meta.project_id,
                    "Project moved while opening"
                );
            }
            Some(lock)
        } else {
            None
        };
        let head = line(&root, &["rev-parse", "--verify", "HEAD"])?;
        let branch = current_branch(&root)?;
        let mut project = Self {
            metadata_commit: None,
            root,
            meta,
            editor_lock,
            expected: RefCell::new(head),
            expected_branch: RefCell::new(branch),
        };
        if !project.is_read_only() {
            project.recover_pending()?;
            project.load_metadata()?;
        }
        Ok(project)
    }
    pub fn is_read_only(&self) -> bool {
        self.editor_lock.is_none()
    }
    fn check_writable(&self) -> Result<()> {
        ensure!(
            !self.is_read_only(),
            "Project schema {} is read-only. Use a newer Layerwork to edit it.",
            self.meta.schema_version
        );
        Ok(())
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn id(&self) -> &str {
        &self.meta.project_id
    }
    pub fn name(&self) -> &str {
        &self.meta.display_name
    }
    pub fn head(&self) -> Result<String> {
        self.resolve("HEAD")
    }
    fn matching_refs(&self, name: &str) -> Result<usize> {
        let branch = format!("refs/heads/{name}");
        let tag = format!("refs/tags/{name}");
        let refs = line(
            &self.root,
            &["for-each-ref", "--format=%(refname)", "--", &branch, &tag],
        )?;
        // for-each-ref can also return children such as "pin/left" for "pin".
        Ok(refs.lines().filter(|r| *r == branch || *r == tag).count())
    }
    pub fn resolve(&self, revision: &str) -> Result<String> {
        // Git normally succeeds and prefers the tag when a short name matches
        // both a branch and a tag. Check the name even with ancestry suffixes.
        let base = revision.split(['^', '~', ':']).next().unwrap_or_default();
        let name = base.split_once("@{").map_or(base, |(name, _)| name);
        if name != "HEAD" && !name.starts_with("refs/") && !is_git_oid(name) {
            ensure!(
                self.matching_refs(name)? < 2,
                "Ambiguous revision '{name}'. Choose refs/heads/{name} or refs/tags/{name}."
            );
        }
        line(
            &self.root,
            &[
                "rev-parse",
                "--verify",
                "--end-of-options",
                &format!("{revision}^{{commit}}"),
            ],
        )
    }
    pub fn branch(&self) -> Result<String> {
        current_branch(&self.root)
    }
    fn refs(&self, prefix: &str) -> Result<Vec<String>> {
        Ok(line(
            &self.root,
            &["for-each-ref", "--format=%(refname:strip=2)", prefix],
        )?
        .lines()
        .map(str::to_owned)
        .collect())
    }
    pub fn branches(&self) -> Result<Vec<String>> {
        self.refs("refs/heads")
    }
    pub fn tags(&self) -> Result<Vec<String>> {
        self.refs("refs/tags")
    }
    /// Names that point into this checkpoint's history, excluding later
    /// checkpoints and unrelated branches.
    pub fn history_names(&self, revision: &str) -> Result<(Vec<String>, Vec<String>)> {
        let merged = format!("--merged={}", self.resolve(revision)?);
        let refs = line(
            &self.root,
            &[
                "for-each-ref",
                "--format=%(refname)",
                &merged,
                "refs/heads",
                "refs/tags",
            ],
        )?;
        let names = |prefix: &str| {
            refs.lines()
                .filter_map(|r| r.strip_prefix(prefix).map(String::from))
                .collect()
        };
        Ok((names("refs/heads/"), names("refs/tags/")))
    }

    pub fn scene(&self, revision: &str) -> Result<Vec<u8>> {
        git(
            &self.root,
            &[
                "show",
                &format!("{}:models/scene.json", self.resolve(revision)?),
            ],
        )
    }
    fn draft_path(&self) -> PathBuf {
        self.root
            .join(".git/layerwork/drafts")
            .join(digest(self.expected_branch.borrow().as_bytes()))
    }
    fn has_local_work(&self, key: &str) -> Result<bool> {
        let local = self.root.join(".git/layerwork");
        let draft = local.join("drafts").join(key);
        let queue = local.join("imports").join(key);
        Ok(draft.try_exists()?
            || queue.try_exists()? && fs::read_dir(&queue)?.next().transpose()?.is_some())
    }
    // External Git operations can remove or rename a branch while its private
    // draft and source queue still belong to the old name. Never inherit them
    // on a fresh fork or leave them out of a successful backup.
    fn check_unowned_work(&self, key: &str) -> Result<()> {
        if !self.has_local_work(key)? {
            return Ok(());
        }
        let local = self.root.join(".git/layerwork");
        let draft = local.join("drafts").join(key);
        #[derive(Deserialize)]
        struct DraftBase {
            base: String,
        }
        let base = open_regular(&draft)
            .ok()
            .map(std::io::BufReader::new)
            .and_then(|file| serde_json::from_reader::<_, DraftBase>(file).ok())
            .map(|d| d.base)
            .filter(|id| is_git_oid(id));
        anyhow::bail!(
            "A deleted or renamed branch still has local work. Close Layerwork and use Git to restore its original branch name at {}. \
             If the name is unknown, move the matching draft and imports to a safe recovery folder before retrying. \
             Look under .git/layerwork in drafts/{key} and imports/{key}.",
            base.as_deref().unwrap_or("its original checkpoint")
        )
    }
    pub fn save_draft(&self, scene: &[u8]) -> Result<()> {
        self.check_head()?;
        let scene = serde_json::from_slice::<serde_json::Value>(scene)?;
        let head = self.expected.borrow().clone();
        self.commit_paths(&scene, &head)?;
        self.write_draft(&scene, &head)
    }
    fn write_draft(&self, scene: &serde_json::Value, head: &str) -> Result<()> {
        #[derive(Serialize)]
        struct Draft<'a> {
            base: &'a str,
            scene: &'a serde_json::Value,
        }
        write_atomic(
            &self.draft_path(),
            &serde_json::to_vec(&Draft { base: head, scene })?,
        )
    }
    /// Write immutable payloads first. Only the atomic draft publication makes
    /// them part of the design. Keep the others available until discard/commit
    /// so an undo or redo can refer to earlier source bytes.
    pub fn put_draft_with_assets(&self, scene: &[u8], assets: &[Vec<u8>]) -> Result<()> {
        self.check_head()?;
        let document = serde_json::from_slice::<serde_json::Value>(scene)?;
        let referenced = source_hashes(&document)?;
        for bytes in assets {
            ensure!(
                bytes.len() as u64 <= MAX_SOURCE_BYTES,
                "Source exceeds 64 MiB"
            );
            if let Some(hashes) = &referenced {
                ensure!(
                    hashes.contains(digest(bytes).as_str()),
                    "Source is absent from draft"
                );
            }
        }
        for bytes in assets {
            self.put_asset(bytes)?;
        }
        let head = self.expected.borrow().clone();
        self.commit_paths(&document, &head)?;
        self.write_draft(&document, &head)
    }
    pub fn draft(&self) -> Result<Option<Vec<u8>>> {
        let path = self.draft_path();
        match fs::read(&path) {
            Ok(bytes) => {
                let v: serde_json::Value = serde_json::from_slice(&bytes)?;
                ensure!(
                    v["base"].as_str() == Some(&self.head()?),
                    "draft was saved against another checkpoint; recover it from {}",
                    path.display()
                );
                Ok(Some(serde_json::to_vec_pretty(
                    v.get("scene").context("damaged draft")?,
                )?))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub fn discard_draft(&self) -> Result<()> {
        self.check_head()?;
        let imports = self.asset_queue();
        if imports.exists() {
            fs::remove_dir_all(imports)?;
        }
        match fs::remove_file(self.draft_path()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
    fn check_head(&self) -> Result<()> {
        self.check_writable()?;
        ensure!(
            self.head()? == *self.expected.borrow()
                && self.branch()? == *self.expected_branch.borrow(),
            "branch or checkpoint changed externally; reopen the project"
        );
        Ok(())
    }
    pub fn put_asset(&self, bytes: &[u8]) -> Result<String> {
        self.check_writable()?;
        ensure!(
            bytes.len() as u64 <= MAX_SOURCE_BYTES,
            "Source exceeds 64 MiB"
        );
        let hash = digest(bytes);
        write_atomic(&self.asset_queue().join(&hash), bytes)?;
        Ok(hash)
    }
    /// Read original bytes from a pinned revision, independent of the active
    /// checkout and its possibly newer draft.
    pub fn asset(&self, revision: &str, hash: &str) -> Result<Vec<u8>> {
        check_asset_hash(hash)?;
        let commit = self.resolve(revision)?;
        let object = format!("{commit}:assets/{hash}");
        let size: u64 = line(&self.root, &["cat-file", "-s", &object])
            .context("Source asset is missing from this checkpoint")?
            .parse()?;
        ensure!(size <= MAX_SOURCE_BYTES, "Source exceeds 64 MiB");
        let bytes = git(&self.root, &["cat-file", "blob", &object])?;
        ensure!(digest(&bytes) == hash, "Source asset checksum mismatch");
        Ok(bytes)
    }
    fn asset_keys(&self, commit: &str) -> Result<BTreeSet<String>> {
        let names = git(
            &self.root,
            &["ls-tree", "-r", "-z", "--name-only", commit, "--", "assets"],
        )?;
        std::str::from_utf8(&names)?
            .split_terminator('\0')
            .map(|path| {
                let hash = path
                    .strip_prefix("assets/")
                    .context("Invalid source path")?;
                check_asset_hash(hash)?;
                Ok(hash.to_owned())
            })
            .collect()
    }
    fn asset_queue(&self) -> PathBuf {
        self.root
            .join(".git/layerwork/imports")
            .join(digest(self.expected_branch.borrow().as_bytes()))
    }
    // Early drafts used empty queue markers with the payload in the worktree.
    fn queued_asset(&self, queue: &Path, hash: &str) -> Result<PathBuf> {
        let pending = queue.join(hash);
        let content = fs::read(&pending)?;
        if digest(&content) == hash {
            return Ok(pending);
        }
        ensure!(content.is_empty(), "Draft asset checksum mismatch");
        let legacy = self.root.join("assets").join(hash);
        ensure!(
            digest(&fs::read(&legacy)?) == hash,
            "Draft asset checksum mismatch"
        );
        Ok(legacy)
    }
    fn commit_paths(&self, scene: &serde_json::Value, parent: &str) -> Result<Vec<String>> {
        let queue = self.asset_queue();
        let mut paths = vec!["models/scene.json".to_string()];
        if let Some(referenced) = source_hashes(scene)? {
            if !referenced.is_empty() {
                let inherited = self.asset_keys(parent)?;
                for hash in referenced {
                    if !inherited.contains(hash) {
                        ensure!(queue.join(hash).is_file(), "Missing original source {hash}");
                        paths.push(format!("assets/{hash}"));
                    }
                }
            }
            return Ok(paths);
        }
        // Legacy opaque documents have no source map. Preserve their queue.
        if queue.exists() {
            for entry in fs::read_dir(&queue)? {
                let hash = entry?
                    .file_name()
                    .into_string()
                    .map_err(|_| anyhow!("invalid import hash"))?;
                check_asset_hash(&hash)?;
                let path = format!("assets/{hash}");
                paths.push(path);
            }
        }
        Ok(paths)
    }
    pub fn history(&self, revision: &str) -> Result<Vec<(String, String)>> {
        Ok(self
            .timeline(revision)?
            .into_iter()
            .map(|c| (c.id, c.title))
            .collect())
    }
    /// Keep the persisted commit time alongside its immutable hash. Selecting
    /// an older version or reopening a project never resets its displayed age.
    pub fn timeline(&self, revision: &str) -> Result<Vec<Checkpoint>> {
        let revision = self.resolve(revision)?;
        let output = line(&self.root, &["log", "--format=%H%x09%ct%x09%s", &revision])?;
        output
            .lines()
            .map(|row| {
                let (id, rest) = row.split_once('\t').context("invalid git log")?;
                let (when, title) = rest.split_once('\t').unwrap_or((rest, ""));
                Ok(Checkpoint {
                    id: id.into(),
                    title: title.into(),
                    committed_at: when.parse()?,
                })
            })
            .collect()
    }
    /// Retain an exportable draft as a private commit without touching the
    /// current branch, index, or editable scene.
    pub fn snapshot(&self, scene: &[u8]) -> Result<String> {
        self.check_head()?;
        let parent = self.expected.borrow().clone();
        let scene = serde_json::from_slice(scene)?;
        let paths = self.commit_paths(&scene, &parent)?;
        let commit = self.prepare_commit(&scene, "Export draft snapshot", &parent, &paths, None)?;
        git(
            &self.root,
            &[
                "update-ref",
                &format!("refs/layerwork/snapshots/{commit}"),
                &commit,
            ],
        )?;
        Ok(commit)
    }
    fn prepare_commit(
        &self,
        scene: &serde_json::Value,
        message: &str,
        parent: &str,
        paths: &[String],
        second_parent: Option<&str>,
    ) -> Result<String> {
        let temp = tempfile::tempdir_in(self.root.join(".git/layerwork"))?;
        let index = temp.path().join("index");
        let source = temp.path().join("scene");
        write_atomic(&source, &serde_json::to_vec_pretty(scene)?)?;

        git_index(&self.root, &["read-tree", parent], Some(&index))?;
        for path in paths {
            let oid = if path == "models/scene.json" {
                hash_file(self.root(), &source)?
            } else {
                let hash = path
                    .strip_prefix("assets/")
                    .context("Invalid import path")?;
                if let Some(incoming) = second_parent {
                    // Only import blobs referenced by the resolved design.
                    // Validate them without writing to either draft queue.
                    self.asset(incoming, hash)?;
                    line(
                        self.root(),
                        &["rev-parse", "--verify", &format!("{incoming}:{path}")],
                    )?
                } else {
                    hash_file(self.root(), &self.queued_asset(&self.asset_queue(), hash)?)?
                }
            };
            git_index(
                &self.root,
                &["update-index", "--add", "--cacheinfo", "100644", &oid, path],
                Some(&index),
            )?;
        }
        let tree = String::from_utf8(git_index(&self.root, &["write-tree"], Some(&index))?)?;
        let mut args = vec!["commit-tree", tree.trim(), "-p", parent];
        if let Some(other) = second_parent {
            args.extend(["-p", other]);
        }
        args.extend(["-m", message]);
        line(&self.root, &args)
    }
    // Private metadata and evidence records live outside the design history.
    fn prepare_record(
        &self,
        files: Vec<(&str, Vec<u8>)>,
        parent: Option<&str>,
        message: &str,
    ) -> Result<String> {
        let temp = tempfile::tempdir_in(self.root().join(".git/layerwork"))?;
        let index = temp.path().join("index");
        for (name, bytes) in files {
            let path = temp.path().join(name);
            write_atomic(&path, &bytes)?;
            let object = hash_file(self.root(), &path)?;
            git_index(
                self.root(),
                &[
                    "update-index",
                    "--add",
                    "--cacheinfo",
                    "100644",
                    &object,
                    name,
                ],
                Some(&index),
            )?;
        }
        let tree = String::from_utf8(git_index(self.root(), &["write-tree"], Some(&index))?)?;
        let mut args = vec!["commit-tree", tree.trim(), "-m", message];
        if let Some(parent) = parent {
            args.extend(["-p", parent]);
        }
        line(self.root(), &args)
    }
    /// Pin the exact source commit before recording the generated artifact.
    pub fn pin_export(&self, id: &str, revision: &str) -> Result<()> {
        self.check_writable()?;
        let name = format!("refs/layerwork/exports/{}", digest(id.as_bytes()));
        let commit = self.resolve(revision)?;
        if let Ok(existing) = self.resolve(&name) {
            ensure!(
                existing == commit,
                "export already references another commit"
            );
            return Ok(());
        }
        git(&self.root, &["update-ref", &name, &commit, ""])?;
        Ok(())
    }
    fn journal(&self) -> PathBuf {
        self.root.join(".git/layerwork/pending.json")
    }
    fn recover_pending(&self) -> Result<()> {
        let journal = self.journal();
        if !journal.exists() {
            return Ok(());
        }
        let op: PendingCommit = serde_json::from_slice(&fs::read(&journal)?)?;
        ensure!(
            self.branch()? == op.branch,
            "pending checkpoint on branch {}; return to it before reopening",
            op.branch
        );
        let head = self.head()?;
        if head == op.new {
            ensure!(
                op.paths.iter().all(|p| {
                    p == "models/scene.json"
                        || p.strip_prefix("assets/").is_some_and(|s| {
                            s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                }),
                "invalid pending checkpoint paths"
            );
            let mut restore = vec![
                "restore",
                "--staged",
                "--worktree",
                "--source",
                &op.new,
                "--",
            ];
            restore.extend(op.paths.iter().map(String::as_str));
            git(&self.root, &restore)?;
            self.discard_draft()?;
        } else {
            ensure!(
                head == op.old,
                "pending checkpoint diverged; recover draft from .git/layerwork"
            );
        }
        fs::remove_file(&journal)?;
        sync_directory(journal.parent().unwrap())?;
        Ok(())
    }
    pub fn commit(&self, scene: &[u8], message: &str) -> Result<String> {
        ensure!(!message.trim().is_empty(), "enter a checkpoint message");
        self.check_head()?;
        self.recover_pending()?;
        let old = self.expected.borrow().clone();
        let scene = serde_json::from_slice(scene)?;
        let paths = self.commit_paths(&scene, &old)?;
        self.write_draft(&scene, &old)?;
        let new = self.prepare_commit(&scene, message, &old, &paths, None)?;
        let op = PendingCommit {
            branch: self.expected_branch.borrow().clone(),
            old,
            new: new.clone(),
            paths,
        };
        write_atomic(&self.journal(), &serde_json::to_vec(&op)?)?;
        git(
            &self.root,
            &[
                "update-ref",
                &format!("refs/heads/{}", op.branch),
                &new,
                &op.old,
            ],
        )?;
        self.expected.replace(new.clone());
        self.recover_pending()?;
        Ok(new)
    }
    fn check_name(&self, name: &str, kind: &str) -> Result<()> {
        ensure!(
            !name.starts_with('-') && name != "HEAD",
            "invalid revision name"
        );
        git(
            &self.root,
            &["check-ref-format", &format!("refs/{kind}/{name}")],
        )?;
        Ok(())
    }
    fn check_new_name(&self, name: &str, kind: &str) -> Result<()> {
        self.check_name(name, kind)?;
        ensure!(
            self.matching_refs(name)? == 0,
            "A branch or tag named '{name}' already exists. Choose a different name."
        );
        Ok(())
    }
    /// Validate before presenting a proposal. Recheck on approval because
    /// external Git commands can add a name without moving the active HEAD.
    pub fn check_new_refs(&self, branch: Option<&str>, tag: Option<&str>) -> Result<()> {
        self.check_head()?;
        ensure!(branch != tag, "Choose distinct branch and tag names");
        if let Some(name) = branch {
            self.check_new_name(name, "heads")?;
            self.check_unowned_work(&digest(name.as_bytes()))
                .with_context(|| format!("Cannot create branch '{name}'"))?;
        }
        if let Some(name) = tag {
            self.check_new_name(name, "tags")?;
        }
        Ok(())
    }

    /// Create references at one checkpoint without switching the checkout,
    /// inheriting a removed branch's draft, or publishing half a pair.
    pub fn create_refs(
        &self,
        revision: &str,
        branch: Option<&str>,
        tag: Option<&str>,
    ) -> Result<()> {
        self.check_new_refs(branch, tag)?;
        let commit = self.resolve(revision)?;
        self.publish_refs(&self.create_ref_commands(&commit, branch, tag)?)
    }

    fn create_ref_commands(
        &self,
        commit: &str,
        branch: Option<&str>,
        tag: Option<&str>,
    ) -> Result<String> {
        use std::fmt::Write;
        // Git locks every creation and verification before publishing.
        // Verify the opposite namespace too so an external tag cannot race
        // a new branch of that name into existence (or vice versa).
        let mut commands = String::new();
        for (kind, name, opposite, other) in [
            ("heads", branch, "tags", tag),
            ("tags", tag, "heads", branch),
        ] {
            let Some(name) = name else { continue };
            write!(commands, "create refs/{kind}/{name}\0{commit}\0")?;
            // "test" can coexist with "test/base" across namespaces.
            // Git cannot lock a missing ref if a parent or child occupies
            // that path. Such a ref already precludes an exact name clash.
            let overlaps = |n: &str| {
                name.strip_prefix(n).is_some_and(|s| s.starts_with('/'))
                    || n.strip_prefix(name).is_some_and(|s| s.starts_with('/'))
            };
            if !other.is_some_and(overlaps)
                && !self
                    .refs(&format!("refs/{opposite}"))?
                    .iter()
                    .any(|n| overlaps(n))
            {
                write!(commands, "verify refs/{opposite}/{name}\0\0")?;
            }
        }
        Ok(commands)
    }
    pub fn fork(&self, name: &str, from: &str) -> Result<()> {
        self.check_new_refs(Some(name), None)?;
        let commit = self.resolve(from)?;
        git(&self.root, &["switch", "-c", name, &commit])?;
        self.expected.replace(commit);
        self.expected_branch.replace(name.to_owned());
        Ok(())
    }
    pub fn switch(&self, branch: &str) -> Result<()> {
        self.check_head()?;
        self.check_name(branch, "heads")?;
        ensure!(
            self.branches()?.iter().any(|b| b == branch),
            "unknown branch"
        );
        git(&self.root, &["switch", "--no-guess", "--", branch])?;
        self.expected.replace(self.head()?);
        self.expected_branch.replace(branch.to_owned());
        Ok(())
    }
    pub fn tag(&self, name: &str, revision: &str) -> Result<()> {
        self.check_new_refs(None, Some(name))?;
        git(&self.root, &["tag", "--", name, &self.resolve(revision)?])?;
        Ok(())
    }
}

fn current_branch(root: &Path) -> Result<String> {
    let reference = line(root, &["symbolic-ref", "HEAD"])?;
    let branch = reference
        .strip_prefix("refs/heads/")
        .context("Select a local project branch")?;
    Ok(branch.to_owned())
}

fn source_hashes(scene: &serde_json::Value) -> Result<Option<BTreeSet<&str>>> {
    let Some(sources) = scene.get("sources") else {
        return Ok(None);
    };
    let map = sources.as_object().context("Malformed source map")?;
    let mut hashes = BTreeSet::new();
    for hash in map.values() {
        let hash = hash.as_str().context("Invalid source reference")?;
        check_asset_hash(hash)?;
        hashes.insert(hash);
    }
    Ok(Some(hashes))
}

mod library;
mod migration;
mod paths;
pub use library::{ExportRecord, Library, ProjectRecord};

mod backup;
pub use backup::restore;

mod branches;
mod graph;
pub use branches::{BranchDeletion, DeletedBranch, MergeHeads};
pub use graph::{request_id, HistoryNode};

mod evidence;
pub use evidence::TestObservation;

mod managed;
mod management;

mod material_import;
mod materials;
pub use materials::{LinkedRecord, ProfileRecord};

mod inventory;
pub use inventory::FilamentStock;

mod material_evidence;
pub use material_evidence::{MaterialObservation, MaterialTest};

mod publication;

mod printers;
pub use printers::{PrinterRecord, PrinterRevision, SlotAssignment, SlotConfirmation};

mod recovery;
pub use recovery::AssistantGuard;
pub mod knowledge;
