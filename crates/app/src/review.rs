//! Every edit is staged against the exact working state used to construct it.
use crate::workbench::{Bench, Design};
use anyhow::{ensure, Context, Result};
use layerwork_storage::digest;
use std::collections::{BTreeSet, VecDeque};

#[derive(Clone, PartialEq, Eq)]
pub struct Base {
    editor: uuid::Uuid,
    project: String,
    pub head: String,
    pub branch: String,
    pub plate: usize,
    pub hash: String,
    generation: u64,
}

impl Base {
    pub fn same_revision(&self, other: &Self) -> bool {
        self.editor == other.editor
            && self.project == other.project
            && self.branch == other.branch
            && self.head == other.head
            && self.generation == other.generation
    }

    /// Reloading a branch clears its undo stack. Renew that counter only
    /// for the in-flight request returning to this same saved revision.
    /// The full content hash is still checked before use.
    pub fn reopened(&mut self, current: &Self) {
        if self.editor == current.editor
            && self.project == current.project
            && self.branch == current.branch
            && self.head == current.head
        {
            self.generation = current.generation;
        }
    }

    /// The selected plate is serialized in a design. Compare the exact bytes
    /// at the request's plate, without moving the live camera or editor.
    pub fn matches_view(&self, current: &Self, design: &Design) -> Result<bool> {
        if self.plate == current.plate || !self.same_revision(current) {
            return Ok(self == current);
        }
        let mut original = design.clone();
        original.select(self.plate)?;
        Ok(self.hash == digest(&original.bytes()?))
    }
}

/// A fork is part of the review, so discarding a preview cannot create
/// references or save the original branch's outstanding changes.
pub struct NewBranch {
    pub name: String,
    draft: Option<String>,
}

impl NewBranch {
    pub fn capture(b: &Bench, name: &str) -> Result<Self> {
        b.project.check_new_refs(Some(name), None)?;
        Ok(Self {
            name: name.to_owned(),
            draft: b.project.draft()?.as_deref().map(digest),
        })
    }

    pub fn saves_checkpoint(&self) -> bool {
        self.draft.is_some()
    }

    pub fn check(&self, b: &Bench) -> Result<()> {
        b.project.check_new_refs(Some(&self.name), None)?;
        ensure!(
            b.project.draft()?.as_deref().map(digest) == self.draft,
            "The draft changed. Review the branch again."
        );
        Ok(())
    }

    pub fn create(self, b: &mut Bench) -> Result<()> {
        self.check(b)?;
        let message = self
            .saves_checkpoint()
            .then(|| format!("Before branching to {}", self.name));
        b.fork_current(&self.name, message.as_deref())
    }
}

pub struct ImportMapping {
    pub parts: BTreeSet<String>,
    pub source: crate::document::Source,
}

pub struct Review {
    pub import: Option<ImportMapping>,
    pub base: Base,
    pub title: String,
    pub next: Design,
    pub warnings: Vec<String>,
    pub assets: Vec<Vec<u8>>,
    pub branch: Option<NewBranch>,
    required_stock: BTreeSet<String>,
}
impl Review {
    pub fn new(bench: &Bench, title: impl Into<String>, next: Design) -> Result<Self> {
        bench.writable()?;
        next.supported()?;
        next.validate()?;
        Ok(Self {
            import: None,
            base: bench.base()?,
            title: title.into(),
            next,
            warnings: vec![],
            assets: vec![],
            branch: None,
            required_stock: BTreeSet::new(),
        })
    }
    pub fn require_stock(&mut self, ids: impl IntoIterator<Item = String>) {
        self.required_stock.extend(ids);
    }
}

struct Action {
    previous: Design,
    was_dirty: bool,
    added_assets: Vec<Vec<u8>>,
    cost: usize,
}

#[derive(Default)]
pub struct EditHistory {
    editor: std::sync::OnceLock<uuid::Uuid>,
    generation: u64,
    past: VecDeque<Action>,
    future: Vec<Action>,
}
impl EditHistory {
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    pub fn invalidate_requests(&mut self) {
        self.generation += 1;
    }
    pub fn reset(&mut self) {
        self.past.clear();
        self.future.clear();
        self.generation += 1;
    }
}

impl Bench {
    pub fn edit_preview(&self, edit: layerwork_domain::Edit) -> Result<Review> {
        use layerwork_domain::Edit;
        let title = match &edit {
            Edit::Add(part) => format!("Create {}", part.name),
            Edit::Remove { .. } => "Remove selected part".into(),
            Edit::Transform { .. } => "Move selected part".into(),
            Edit::Reshape { .. } => "Update dimensions".into(),
            Edit::Duplicate { .. } => "Duplicate selected part".into(),
            Edit::Align { .. } => "Align parts".into(),
            Edit::Assign { .. } => "Assign material".into(),
            Edit::Arrange { .. } => "Arrange plate".into(),
            Edit::Rotate { .. } => "Rotate and seat on bed".into(),
            Edit::Split { .. } => "Split into two solid parts".into(),
            Edit::Boolean { op, .. } => format!("{op:?} selected solids"),
        };
        let mut next = self.design.clone();
        next.apply_edit_with_budget(edit, self.solid_budget)?;
        Review::new(self, title, next)
    }

    pub fn arrange_preview(
        &self,
        spacing: f64,
        clearance: layerwork_domain::FitOptions,
    ) -> Result<Review> {
        let mut next = self.design.clone();
        next.arrange(spacing, clearance)?;
        Review::new(
            self,
            format!(
                "Arrange plate {} · {} plates total",
                next.plate(),
                next.count()
            ),
            next,
        )
    }

    pub fn base(&self) -> Result<Base> {
        Ok(Base {
            editor: *self.edits.editor.get_or_init(uuid::Uuid::new_v4),
            project: self.project.id().into(),
            head: self.project.head()?,
            branch: self.project.branch()?,
            plate: self.design.plate(),
            hash: digest(&self.design.bytes()?),
            generation: self.edits.generation,
        })
    }
    pub fn accept_repair(&mut self, mut review: Review) -> Result<()> {
        ensure!(
            self.base()? == review.base && review.branch.is_none(),
            "Review a fresh repair for this draft."
        );
        review.next.validate()?;
        ensure!(
            review.next.fit().errors.is_empty(),
            "The proposed repair still has validation errors"
        );
        if self.project.draft()?.is_some() {
            self.commit("Before geometry repair")?;
            review.base = self.base()?;
        }
        self.accept(review)
    }

    /// Validate before creating a checkpoint or a review branch. Also run
    /// this at acceptance so stale inventory cannot slip through staging.
    pub(crate) fn check_review(&self, review: &Review) -> Result<()> {
        ensure!(
            self.base()? == review.base,
            "The draft or checkpoint changed. Review a fresh preview."
        );
        self.check_stock(&review.next.profiles, &review.required_stock)
    }

    pub fn accept(&mut self, review: Review) -> Result<()> {
        self.check_review(&review)?;
        if let Some(branch) = review.branch {
            ensure!(
                self.design.bytes()? != review.next.bytes()?,
                "These values are already applied"
            );
            branch.create(self)?;
            return self.write_edit(review.next, review.assets)
                .context("The new branch was created but its edit could not be saved. The original checkpoint is intact.");
        }
        self.write_edit(review.next, review.assets)
    }
    pub fn write_edit(&mut self, next: Design, added_assets: Vec<Vec<u8>>) -> Result<()> {
        self.writable()?;
        next.supported()?;
        next.validate()?;
        let bytes = next.bytes()?;
        let before = self.design.bytes()?;
        ensure!(before != bytes, "These values are already applied");
        let was_dirty = self.project.draft()?.is_some();
        self.project.put_draft_with_assets(&bytes, &added_assets)?;
        let cost = before.len() + added_assets.iter().map(Vec::len).sum::<usize>();
        let action = Action {
            previous: std::mem::replace(&mut self.design, next),
            was_dirty,
            added_assets,
            cost,
        };
        self.edits.past.push_back(action);
        self.edits.future.clear();
        self.edits.generation += 1;
        // Keep at least the latest action even for large imported files.
        let mut total = self.edits.past.iter().map(|a| a.cost).sum::<usize>();
        while self.edits.past.len() > 1 && (total > 96 * 1024 * 1024 || self.edits.past.len() > 32)
        {
            if let Some(record) = self.edits.past.pop_front() {
                total -= record.cost;
            }
        }
        Ok(())
    }
    pub fn undo(&mut self) -> Result<()> {
        let action = self
            .edits
            .past
            .back_mut()
            .context("No local edit to undo")?;
        if action.was_dirty {
            self.project.save_draft(&action.previous.bytes()?)?;
        } else {
            self.project.discard_draft()?;
        }
        std::mem::swap(&mut self.design, &mut action.previous);
        self.edits.future.push(self.edits.past.pop_back().unwrap());
        self.edits.generation += 1;
        Ok(())
    }
    pub fn redo(&mut self) -> Result<()> {
        let action = self
            .edits
            .future
            .last_mut()
            .context("No local edit to redo")?;
        self.project
            .put_draft_with_assets(&action.previous.bytes()?, &action.added_assets)?;
        std::mem::swap(&mut self.design, &mut action.previous);
        self.edits.past.push_back(self.edits.future.pop().unwrap());
        self.edits.generation += 1;
        Ok(())
    }

    /// Restore copies data into the current branch. The old ref remains immutable.
    pub fn restore_preview(&self, revision: &str) -> Result<Review> {
        let rev = self.project.resolve(revision)?;
        let next = Design::read_supported(&self.project.scene(&rev)?)?;
        let mut review = Review::new(self, format!("Restore all plates from {}", &rev[..8]), next)?;
        if self.project.draft()?.is_some() {
            review.warnings.push(
                "This replaces the current draft. Undo is available until you commit.".into(),
            );
        }
        let mut total = 0;
        for hash in review.next.sources.values().collect::<BTreeSet<_>>() {
            let bytes = self.project.asset(&rev, hash)?;
            total += bytes.len();
            ensure!(
                total <= 128 * 1024 * 1024,
                "Restore this large project on a new branch"
            );
            review.assets.push(bytes);
        }
        Ok(review)
    }
    pub fn transfer_preview(&self, revision: &str, id: &str, replace: bool) -> Result<Review> {
        let rev = self.project.resolve(revision)?;
        let source = Design::read_supported(&self.project.scene(&rev)?)?;
        let incoming = source
            .plates()
            .flat_map(|p| &p.parts)
            .find(|p| p.id == id)
            .context("Part missing in source revision")?;
        let mut next = self.design.clone();
        let target = next
            .plates()
            .position(|p| p.parts.iter().any(|part| part.id == id));
        if let Some(index) = target {
            ensure!(replace,"This ID is already present on plate {}. Review the conflict and explicitly replace it.",index+1);
            next.select(index + 1)?;
            let part = next
                .scene
                .parts
                .iter_mut()
                .find(|p| p.id == id)
                .context("Missing target part")?;
            *part = incoming.clone();
        } else {
            next.scene.parts.push(incoming.clone());
        }
        let profile = source
            .profiles
            .get(&incoming.material)
            .context("Missing material snapshot")?;
        if let Some(current) = next.profiles.get(&incoming.material) {
            ensure!(
                serde_json::to_value(current)? == serde_json::to_value(profile)?,
                "Two different materials share a revision ID"
            );
        }
        next.profiles
            .insert(incoming.material.clone(), profile.clone());
        next.links.remove(id);
        next.colors.remove(id);
        if let Some(plan) = source.colors.get(id) {
            for key in &plan.profiles {
                let profile = source.profiles.get(key).context("Missing band color")?;
                ensure!(
                    next.profiles.get(key).is_none_or(|p| p == profile),
                    "A different material uses this band revision ID"
                );
                next.profiles.insert(key.clone(), profile.clone());
            }
            next.colors.insert(id.into(), plan.clone());
        }
        if let Some(link) = source.links.get(id) {
            let inlay = &link.profile.members[1];
            let material = source
                .profiles
                .get(inlay)
                .context("Missing inlay revision")?;
            ensure!(
                next.profiles.get(inlay).is_none_or(|p| p == material),
                "Inlay material ID conflict"
            );
            next.profiles.insert(inlay.clone(), material.clone());
            next.links.insert(id.into(), link.clone());
            if next.process.is_none() {
                next.use_process(link.profile.process.clone())?;
            }
        }
        let mut assets = vec![];
        if let Some(hash) = source.sources.get(id) {
            assets.push(self.project.asset(&rev, hash)?);
            // Do not reuse a foreign record key. Older branches may have
            // different attribution under the same original byte hash.
            if next.sources.get(id) != Some(hash) || next.source(id) != source.source(id) {
                let record = source
                    .source(id)
                    .map(|origin| next.register_source(origin.clone()));
                next.set_source(id, Some(hash.clone()), record);
            }
        } else {
            next.set_source(id, None, None);
        }
        let mut review = Review::new(
            self,
            format!("Copy {} from {}", incoming.name, &rev[..8]),
            next,
        )?;
        review.assets = assets;
        Ok(review)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn approval_cannot_move_to_a_reopened_editor() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("rack");
        let first = Bench::create(&path, true, temp.path())?;
        let stale = first.restore_preview("main")?;
        let original = first.design.bytes()?;
        drop(first);
        let mut next = Bench::open(&path, temp.path())?;
        assert_eq!(next.design.bytes()?, original);
        assert!(next.accept(stale).is_err());
        assert_eq!(next.design.bytes()?, original);
        assert!(next.project.draft()?.is_none());
        Ok(())
    }
    #[test]
    fn approval_binds_the_project_head_and_generation() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mut b = Bench::create(&tmp.path().join("rack"), true, tmp.path())?;
        let first = b.restore_preview("end-clips")?;
        let stale = b.restore_preview("main")?;
        assert_eq!(first.next.scene.parts.len(), 6);
        b.accept(first)?;
        b.undo()?;
        assert!(b.project.draft()?.is_none());
        assert!(b.accept(stale).is_err());
        b.redo()?;
        b.commit("Test the clip plate")?;
        assert!(!b.edits.can_undo());
        assert!(b.transfer_preview("end-clips", "clip-1", false).is_err());
        let copy = b.transfer_preview("main", "rack", false)?;
        b.accept(copy)?;
        assert_eq!(b.design.scene.parts.len(), 7);
        assert_eq!(b.project.branch()?, "pivot-pin");
        Ok(())
    }
}
