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

    fn publish_refs(&self, text: &str) -> Result<()> {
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
        self.publish_refs(&format!(
            "create refs/heads/{name}\0{tip}\0delete {archive}\0{tip}\0"
        ))
    }
}
