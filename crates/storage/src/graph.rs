//! Immutable project history. Only user branches and tags seed the graph,
//! so private export snapshots and recovery refs stay out of the editor.
use super::*;

#[derive(Debug)]
pub struct HistoryNode {
    pub id: String,
    pub parents: Vec<String>,
    pub title: String,
    pub author: String,
    pub timestamp: String,
    pub names: String,
    pub validation: &'static str,
}

pub fn request_id(subject: &str) -> Option<&str> {
    let (id, summary) = subject.strip_prefix("[AI ")?.split_once("] ")?;
    (id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit()) && !summary.trim().is_empty())
        .then_some(id)
}

impl Project {
    pub fn history_graph(&self) -> Result<Vec<HistoryNode>> {
        let raw = git(
            &self.root,
            &[
                "log",
                "-z",
                "--topo-order",
                "--no-color",
                "--decorate=short",
                "--decorate-refs=refs/heads/*",
                "--decorate-refs=refs/tags/*",
                "--format=%H%x00%P%x00%s%x00%an%x00%cI%x00%D%x00%b",
                "--branches",
                "--tags",
                "HEAD",
                "--",
            ],
        )?;
        let text = String::from_utf8_lossy(&raw);
        let mut fields = text.split_terminator('\0');
        let mut graph = Vec::new();
        while let Some(id) = fields.next() {
            ensure!(is_git_oid(id), "Invalid history entry");
            let mut next = || fields.next().context("Incomplete history entry");
            let parents = next()?.split_ascii_whitespace().map(String::from).collect();
            let title = next()?.to_owned();
            let author = next()?.to_owned();
            let timestamp = next()?.to_owned();
            let names = next()?.to_owned();
            let validation = match next()?.trim_end().lines().next_back() {
                Some("Layerwork-Validation: Passed") => "Passed",
                Some("Layerwork-Validation: Review") => "Review",
                _ => "Unchecked",
            };
            graph.push(HistoryNode {
                id: id.into(),
                parents,
                title,
                author,
                timestamp,
                names,
                validation,
            });
        }
        Ok(graph)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tagged_history_keeps_both_parents_and_all_ai_milestones() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project =
            Project::create(&tmp.path().join("Project"), "Fixture", br#"{"sources":{}}"#)?;
        let base = project.head()?;
        project.tag("original", "HEAD")?;
        project.fork("review", "main")?;
        let mut latest = String::new();
        for i in 1..=3 {
            latest = project.commit(
                format!("[{i}]").as_bytes(),
                &format!("[AI abc12345] Milestone {i}\n\nLayerwork-Validation: Passed"),
            )?;
        }
        let merge = project.preview_merge_into_main("review")?;
        project.merge_into_main(&merge, b"[3]")?;
        project.save_draft(b"[4]")?;
        let draft = project.draft()?;
        let nodes = project.history_graph()?;
        assert_eq!(nodes[0].parents, [base.clone(), latest]);
        assert!(nodes[0].names.contains("main"));
        assert!(nodes
            .iter()
            .any(|node| node.id == base && node.names.contains("tag: original")));
        assert_eq!(
            nodes
                .iter()
                .filter(|n| request_id(&n.title) == Some("abc12345") && n.validation == "Passed")
                .count(),
            3
        );
        assert_eq!(project.draft()?, draft);
        assert_eq!(request_id("[AI bad] text"), None);
        Ok(())
    }
}
