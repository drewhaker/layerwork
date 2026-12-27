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
    pub destination: String,
    pub target: String,
    pub base: String,
    checkout: String,
    // Bind the public fields to the reviewed project and both exact refs.
    // Several branches can share a tip without sharing the user's approval.
    review_key: String,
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
        self.preview_merge_into(name, "main")
    }

    /// Resolve only existing local branches. Preview leaves the checkout alone.
    pub fn preview_merge_into(&self, name: &str, destination: &str) -> Result<MergeHeads> {
        self.clean_checkout()?;
        ensure!(
            name != destination,
            "Choose two different branches to merge"
        );
        let target = self.local_head(destination)?;
        let incoming = self.local_head(name)?;
        let checkout = self.branch()?;
        if checkout != destination {
            self.check_not_checked_out(destination)?;
        }
        if checkout != name && checkout != destination {
            self.check_saved(&checkout)?;
        }
        self.check_saved(destination)?;
        self.check_saved(name)?;
        let bases = line(self.root(), &["merge-base", "--all", &target, &incoming])
            .context("These branches have no common checkpoint")?;
        ensure!(
            is_git_oid(&bases),
            "The branches have multiple common bases. Choose a branch with a single merge base."
        );
        ensure!(
            bases != incoming,
            "All checkpoints from '{name}' are already part of '{destination}'"
        );
        let review_key = digest(&serde_json::to_vec(&(
            self.id(),
            name,
            &incoming,
            destination,
            &target,
            &bases,
        ))?);
        Ok(MergeHeads {
            source: name.into(),
            incoming,
            destination: destination.into(),
            target,
            base: bases,
            checkout,
            review_key,
        })
    }

    pub fn merge_into_main(&self, reviewed: &MergeHeads, scene: &[u8]) -> Result<String> {
        ensure!(
            reviewed.destination == "main",
            "Preview a merge into main first."
        );
        self.merge_into(reviewed, scene)
    }

    /// Prepare a two-parent commit in an isolated index. Until both reviewed
    /// branch refs are locked and verified the checkout stays at its old tip.
    pub fn merge_into(&self, reviewed: &MergeHeads, scene: &[u8]) -> Result<String> {
        self.check_head()?;
        self.recover_pending()?;
        ensure!(
            self.preview_merge_into(&reviewed.source, &reviewed.destination)? == *reviewed,
            "The branches changed. Preview the merge again."
        );
        self.merge_to(reviewed, scene)
    }

    /// Only integrate the exact reviewed checkpoint into its unchanged base.
    /// Both refs are checked again under the same transaction as publication.
    pub fn merge_assistant_review(&self, source: &str, base: &str, tip: &str) -> Result<String> {
        let reviewed = self.preview_merge_into(source, &self.branch()?)?;
        ensure!(
            source.starts_with("ai-")
                && reviewed.destination == reviewed.checkout
                && reviewed.incoming == tip
                && reviewed.target == base,
            "The review branches changed. Request a fresh review."
        );
        ensure!(
            reviewed.base == base,
            "The review no longer starts from this checkpoint."
        );
        self.merge_to(&reviewed, &self.scene(tip)?)
    }
    fn merge_to(&self, reviewed: &MergeHeads, scene: &[u8]) -> Result<String> {
        let destination = reviewed.destination.as_str();
        let scene = serde_json::from_slice(scene)?;
        let mut paths = vec!["models/scene.json".to_owned()];
        if let Some(sources) = super::source_hashes(&scene)? {
            let existing = self.asset_keys(&reviewed.target)?;
            for hash in sources {
                if existing.contains(hash) {
                    self.asset(&reviewed.target, hash)?;
                } else {
                    paths.push(format!("assets/{hash}"));
                }
            }
        }
        let message = format!("Merge {} into {}", reviewed.source, destination);
        let new = self.prepare_commit(
            &scene,
            &message,
            &reviewed.target,
            &paths,
            Some(&reviewed.incoming),
        )?;
        let op = super::PendingCommit {
            branch: destination.to_owned(),
            old: reviewed.target.clone(),
            new: new.clone(),
            paths,
        };
        let switch = reviewed.checkout != destination;
        let previous = self.expected.borrow().clone();
        if switch {
            self.clean_checkout()?;
            self.switch(destination)?;
            // The destination may have advanced while preparing the commit.
            // switch records the actual tip, which may differ from op.old.
            if *self.expected.borrow() != op.old {
                self.restore_merge_checkout(&reviewed.checkout, previous)?;
                anyhow::bail!("The destination changed. Preview the merge again.");
            }
        }
        let result = self.publish_merge(reviewed, &op);
        if result.is_err() && self.head().as_ref().ok() == Some(&op.old) {
            // No refs were changed. Drop a pre-publication journal, and
            // restore the user's previous branch on a rejected operation.
            self.recover_pending()?;
            if switch {
                self.restore_merge_checkout(&reviewed.checkout, previous)?;
            }
        }
        result?;
        Ok(new)
    }

    fn restore_merge_checkout(&self, branch: &str, previous: String) -> Result<()> {
        let restored = self.clean_checkout().and_then(|()| {
            ensure!(
                self.local_head(branch)? == previous,
                "The original branch changed."
            );
            self.switch(branch)
        });
        // The editor still holds the original design. Keep writes guarded by
        // its exact checkout even if a concurrent change prevents returning.
        self.expected.replace(previous);
        self.expected_branch.replace(branch.to_owned());
        restored.context("Could not restore the original checkout. Reopen the project.")?;
        self.check_head()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_advanced_before_switch_restores_the_original_checkout() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
        let base = p.head()?;
        p.fork("other", "main")?;
        let advanced = p.commit(b"[2]", "External destination change")?;
        p.create_refs("main", Some("assembly"), None)?;
        p.fork("trial", "main")?;
        let incoming = p.commit(b"[1]", "Incoming changes")?;
        let review = p.preview_merge_into("trial", "assembly")?;
        // Simulate a ref update after the last preview check and before
        // switching the checkout, without relying on thread scheduling.
        git(
            p.root(),
            &["update-ref", "refs/heads/assembly", &advanced, &base],
        )?;
        let error = p.merge_to(&review, b"[3]").unwrap_err();
        assert!(error.to_string().contains("destination changed"));
        assert_eq!(p.branch()?, "trial");
        assert_eq!(p.head()?, incoming);
        assert_eq!(p.resolve("assembly")?, advanced);
        assert_eq!(p.resolve("main")?, base);
        assert_eq!(
            std::fs::read(p.root().join("models/scene.json"))?,
            p.scene(&incoming)?
        );
        assert!(!p.journal().exists());
        p.clean_checkout()
    }

    #[test]
    fn rejected_merge_cannot_resume_editing_on_an_externally_moved_checkout() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let p = Project::create(&tmp.path().join("project"), "Test", b"{}")?;
        let previous = p.head()?;
        p.fork("assembly", "main")?;
        let advanced = p.commit(b"[1]", "External change")?;
        git(
            p.root(),
            &["update-ref", "refs/heads/main", &advanced, &previous],
        )?;
        assert!(p.restore_merge_checkout("main", previous).is_err());
        assert_eq!(p.resolve("main")?, advanced);
        assert!(p.save_draft(b"[2]").is_err());
        Ok(())
    }
}
