//! History mutations only accept exact, direct local branches. Pin reviewed
//! heads and publish the archive/ref changes in a single Git transaction.
use super::{digest, git, is_git_oid, line, run_git, Project};
use anyhow::{ensure, Context, Result};
use std::io::{Seek, Write};
use uuid::Uuid;

const DELETED: &str = "refs/layerwork/deleted/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BranchDeletion {
    pub name: String,
    pub tip: String,
    pub unmerged: u64,
    main: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletedBranch {
    pub name: String,
    pub tip: String,
    archive: String,
}

impl Project {
    fn local_head(&self, name: &str) -> Result<String> {
        ensure!(!name.starts_with("refs/"), "Choose a local branch by name");
        self.check_name(name, "heads")?;
        let reference = format!("refs/heads/{name}");
        // for-each-ref also lists children. Symbolic branches cannot stand
        // in for another branch, even when they point at the same commit.
        let rows = line(
            self.root(),
            &[
                "for-each-ref",
                "--format=%(refname) %(objecttype) %(objectname) %(symref)",
                "--",
                &reference,
            ],
        )?;
        rows.lines()
            .find_map(|row| {
                let mut fields = row.split_ascii_whitespace();
                let direct =
                    fields.next() == Some(reference.as_str()) && fields.next() == Some("commit");
                let tip = fields.next()?;
                (direct && is_git_oid(tip) && fields.next().is_none()).then(|| tip.to_owned())
            })
            .with_context(|| format!("Choose an existing local branch. Cannot use '{name}'."))
    }

    fn check_saved(&self, name: &str) -> Result<()> {
        ensure!(
            !self.has_local_work(&digest(name.as_bytes()))?,
            "'{name}' has a draft or pending imports. Save a checkpoint on that branch first."
        );
        Ok(())
    }

    fn check_not_checked_out(&self, name: &str) -> Result<()> {
        let listing = git(self.root(), &["worktree", "list", "--porcelain", "-z"])?;
        let reference = format!("branch refs/heads/{name}");
        ensure!(!listing.split(|b|*b==0).any(|line|line==reference.as_bytes()),
            "'{name}' is open in another worktree. Switch that worktree to a different branch first.");
        Ok(())
    }

    pub(super) fn publish_refs(&self, text: &str) -> Result<()> {
        let mut commands = tempfile::tempfile()?;
        commands.write_all(text.as_bytes())?;
        commands.rewind()?;
        run_git(
            self.root(),
            &["update-ref", "--no-deref", "--stdin", "-z"],
            None,
            commands.into(),
        )?;
        Ok(())
    }

    /// Check the active checkout and pending imports before offering removal.
    /// A tag or arbitrary revision expression never resolves as the input.
    pub fn preview_delete_branch(&self, name: &str) -> Result<BranchDeletion> {
        self.check_head()?;
        ensure!(name != "main", "The main branch cannot be deleted");
        ensure!(
            name != self.branch()?,
            "Switch to another branch before deleting '{name}'"
        );
        let main = self.local_head("main")?;
        let tip = self.local_head(name)?;
        self.check_not_checked_out(name)?;
        self.check_saved(name)?;
        let unmerged = line(
            self.root(),
            &["rev-list", "--count", &format!("{main}..{tip}")],
        )?
        .parse()?;
        Ok(BranchDeletion {
            name: name.into(),
            tip,
            main,
            unmerged,
        })
    }

    /// Keep an independent ref to every removed tip so even unmerged work
    /// remains reachable after Git maintenance and Layerwork backup/restore.
    pub fn delete_branch(&self, reviewed: &BranchDeletion, typed_name: &str) -> Result<()> {
        ensure!(
            self.preview_delete_branch(&reviewed.name)? == *reviewed,
            "The branches changed. Review the deletion again."
        );
        let BranchDeletion {
            name,
            tip,
            main,
            unmerged,
        } = reviewed;
        ensure!(
            *unmerged == 0 || typed_name == name,
            "Type the branch name to confirm unmerged changes"
        );
        let archive = format!("{DELETED}{}/{name}", Uuid::new_v4());
        self.publish_refs(&format!(
            "verify refs/heads/main\0{main}\0create {archive}\0{tip}\0delete refs/heads/{name}\0{tip}\0"
        ))
    }

    pub fn deleted_branches(&self) -> Result<Vec<DeletedBranch>> {
        let rows = line(
            self.root(),
            &[
                "for-each-ref",
                "--sort=-creatordate",
                "--format=%(refname) %(objectname) %(objecttype) %(symref)",
                DELETED,
            ],
        )?;
        let mut result = vec![];
        for row in rows.lines() {
            let mut fields = row.split_ascii_whitespace();
            let Some((archive, tip)) = fields.next().zip(fields.next()) else {
                continue;
            };
            let Some((id, name)) = archive
                .strip_prefix(DELETED)
                .and_then(|s| s.split_once('/'))
            else {
                continue;
            };
            if Uuid::parse_str(id).is_ok()
                && !name.is_empty()
                && is_git_oid(tip)
                && fields.next() == Some("commit")
                && fields.next().is_none()
            {
                result.push(DeletedBranch {
                    name: name.into(),
                    tip: tip.into(),
                    archive: archive.into(),
                });
            }
        }
        Ok(result)
    }

    pub fn restore_branch(&self, deleted: &DeletedBranch, name: &str) -> Result<()> {
        self.check_new_refs(Some(name), None)?;
        ensure!(!name.starts_with("refs/"), "Choose a local branch name");
        ensure!(
            self.deleted_branches()?.contains(deleted),
            "This branch was already restored or changed. Refresh history."
        );
        let DeletedBranch { archive, tip, .. } = deleted;
        let create = self.create_ref_commands(tip, Some(name), None)?;
        self.publish_refs(&format!("{create}delete {archive}\0{tip}\0"))
    }
}

/// The actual commit graph is authoritative. No revision expressions or
/// arbitrary refs enter a history operation from the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeHeads {
    pub source: String,
    pub incoming: String,
    pub main: String,
    pub base: String,
    project: String,
    checkout: String,
}

impl Project {
    fn clean_checkout(&self) -> Result<()> {
        self.check_head()?;
        ensure!(
            git(
                self.root(),
                &["status", "--porcelain=v1", "-z", "--untracked-files=no"]
            )?
            .is_empty(),
            "The project has external file changes. Save them before merging."
        );
        Ok(())
    }

    pub fn preview_merge_into_main(&self, name: &str) -> Result<MergeHeads> {
        self.clean_checkout()?;
        ensure!(name != "main", "Select a branch other than main");
        let main = self.local_head("main")?;
        let incoming = self.local_head(name)?;
        let checkout = self.branch()?;
        if checkout != "main" {
            self.check_not_checked_out("main")?;
        }
        if checkout != name && checkout != "main" {
            self.check_saved(&checkout)?;
        }
        self.check_saved("main")?;
        self.check_saved(name)?;
        let bases = line(self.root(), &["merge-base", "--all", &main, &incoming])
            .context("These branches have no common checkpoint")?;
        ensure!(
            is_git_oid(&bases),
            "The branches have multiple common bases. Choose a branch with a single merge base."
        );
        ensure!(
            bases != incoming,
            "All checkpoints from '{name}' are already part of main"
        );
        Ok(MergeHeads {
            source: name.into(),
            incoming,
            main,
            base: bases,
            project: self.id().into(),
            checkout,
        })
    }

    /// Prepare a two-parent commit in an isolated index. Until both reviewed
    /// branch refs are locked and verified the checkout stays at its old tip.
    pub fn merge_into_main(&self, reviewed: &MergeHeads, scene: &[u8]) -> Result<String> {
        self.check_head()?;
        self.recover_pending()?;
        ensure!(
            self.preview_merge_into_main(&reviewed.source)? == *reviewed,
            "The branches changed. Preview the merge again."
        );
        self.merge_to(reviewed, scene, "main")
    }

    /// Only integrate the exact reviewed checkpoint into its unchanged base.
    /// Both refs are checked again under the same transaction as publication.
    pub fn merge_assistant_review(&self, source: &str, base: &str, tip: &str) -> Result<String> {
        self.check_head()?;
        self.clean_checkout()?;
        let checkout = self.branch()?;
        ensure!(
            source.starts_with("ai-")
                && source != checkout
                && self.local_head(source)? == tip
                && self.head()? == base,
            "The review branches changed. Request a fresh review."
        );
        self.check_saved(&checkout)?;
        self.check_saved(source)?;
        ensure!(
            line(self.root(), &["merge-base", "--all", base, tip])? == base,
            "The review no longer starts from this checkpoint."
        );
        let reviewed = MergeHeads {
            source: source.into(),
            incoming: tip.into(),
            main: base.into(),
            base: base.into(),
            project: self.id().into(),
            checkout: checkout.clone(),
        };
        self.merge_to(&reviewed, &self.scene(tip)?, &checkout)
    }
    fn merge_to(&self, reviewed: &MergeHeads, scene: &[u8], destination: &str) -> Result<String> {
        let scene = serde_json::from_slice(scene)?;
        let mut paths = vec!["models/scene.json".to_owned()];
        if let Some(sources) = super::source_hashes(&scene)? {
            let existing = self.asset_keys(&reviewed.main)?;
            for hash in sources {
                if existing.contains(hash) {
                    self.asset(&reviewed.main, hash)?;
                } else {
                    paths.push(format!("assets/{hash}"));
                }
            }
        }
        let message = format!("Merge {} into {}", reviewed.source, destination);
        let new = self.prepare_commit(
            &scene,
            &message,
            &reviewed.main,
            &paths,
            Some(&reviewed.incoming),
        )?;
        let op = super::PendingCommit {
            branch: destination.to_owned(),
            old: reviewed.main.clone(),
            new: new.clone(),
            paths,
        };
        let switch = reviewed.checkout != destination;
        if switch {
            self.switch(destination)?;
        }
        let result = self.publish_merge(reviewed, &op);
        if result.is_err() && self.head().as_ref().ok() == Some(&op.old) {
            // No refs were changed. Drop a pre-publication journal, and
            // restore the user's previous branch on a rejected operation.
            self.recover_pending()?;
            if switch {
                self.switch(&reviewed.checkout)?;
            }
        }
        result?;
        Ok(new)
    }

    fn publish_merge(&self, reviewed: &MergeHeads, op: &super::PendingCommit) -> Result<()> {
        self.clean_checkout()?;
        self.check_saved(&op.branch)?;
        self.check_saved(&reviewed.source)?;
        ensure!(
            self.head()? == op.old && self.branch()? == op.branch,
            "The destination changed. Preview the merge again."
        );
        let assets = self.root().join("assets");
        ensure!(
            !assets.try_exists()? || layerwork_fs::is_plain_dir(&assets),
            "Invalid project assets directory."
        );
        for path in op.paths.iter().skip(1) {
            let target = self.root().join(path);
            ensure!(
                matches!(std::fs::symlink_metadata(target),Err(error) if error.kind()==std::io::ErrorKind::NotFound),
                "A local file already occupies '{path}'. Move it before merging."
            );
        }
        super::write_atomic(&self.journal(), &serde_json::to_vec(op)?)?;
        self.publish_refs(&format!(
            "verify refs/heads/{}\0{}\0update refs/heads/{}\0{}\0{}\0",
            reviewed.source, reviewed.incoming, op.branch, op.new, op.old
        ))?;
        self.expected.replace(op.new.clone());
        self.recover_pending()
    }
}
