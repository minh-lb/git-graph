use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};

const LIMIT: usize = 16;
const MAX_BYTES: u64 = 1024 * 1024;

type SavedScope<'a> = (bool, Option<(&'a str, &'a str)>);

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub pinned: bool,
    worktree: Option<String>,
    origin: bool,
    branch: Option<(String, String)>,
}

impl Recent {
    pub fn scope(&self, identity: Option<&str>) -> Option<SavedScope<'_>> {
        if identity.is_none() || self.worktree.as_deref() != identity {
            return None;
        }
        Some((
            self.origin,
            self.branch
                .as_ref()
                .map(|(kind, name)| (kind.as_str(), name.as_str())),
        ))
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Workspace {
    recent: Vec<Recent>,
}

impl Workspace {
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::File::open(path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
                if bytes.len() as u64 > MAX_BYTES {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "workspace file exceeds size limit",
                    ));
                }
                let mut state: Self = serde_json::from_slice(&bytes)?;
                state.recent.retain(|item| item.path.is_absolute());
                state.limit();
                Ok(state)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid workspace path"))?;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer(&mut temporary, self)?;
        temporary.persist(path)?;
        Ok(())
    }

    pub fn entries(&self) -> &[Recent] {
        &self.recent
    }

    pub fn find(&self, path: &Path) -> Option<&Recent> {
        self.recent.iter().find(|item| item.path == path)
    }

    pub fn remember(
        &mut self,
        path: PathBuf,
        worktree: Option<String>,
        origin: bool,
        branch: Option<(String, String)>,
    ) -> bool {
        let pinned = self.find(&path).is_some_and(|item| item.pinned);
        let entry = Recent {
            path,
            pinned,
            worktree,
            origin,
            branch,
        };
        let first = self.recent.iter().find(|item| item.pinned == pinned);
        if first == Some(&entry) {
            return false;
        }
        self.forget(&entry.path);
        self.recent.insert(0, entry);
        self.limit();
        true
    }

    pub fn toggle_pin(&mut self, path: &Path) -> bool {
        let Some(index) = self.recent.iter().position(|item| item.path == path) else {
            return false;
        };
        let pinned = self.recent[index].pinned;
        if !pinned && self.recent.iter().filter(|item| item.pinned).count() == LIMIT {
            return false;
        }
        let mut item = self.recent.remove(index);
        item.pinned = !pinned;
        self.recent.insert(0, item);
        self.limit();
        true
    }

    pub fn forget(&mut self, path: &Path) {
        self.recent.retain(|item| item.path != path);
    }

    fn limit(&mut self) {
        let mut counts = [0, 0];
        self.recent.retain(|item| {
            let count = &mut counts[usize::from(item.pinned)];
            *count += 1;
            *count <= LIMIT
        });
        self.recent.sort_by_key(|item| !item.pinned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reopened_workspace_keeps_pins_missing_paths_and_branch_scope() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.json");
        let repo = directory.path().join("absent");
        let mut recent = Workspace::default();
        recent.remember(
            repo.clone(),
            Some("current".into()),
            true,
            Some(("branch".into(), "topic".into())),
        );
        recent.toggle_pin(&repo);
        recent.save(&path).unwrap();
        let mut reopened = Workspace::load(&path).unwrap();
        let entry = &reopened.entries()[0];
        assert_eq!(entry.path, repo);
        assert!(entry.pinned);
        assert_eq!(entry.scope(Some("replaced")), None);
        assert_eq!(
            entry.scope(Some("current")),
            Some((true, Some(("branch", "topic"))))
        );
        reopened.forget(&repo);
        reopened.save(&path).unwrap();
        assert!(Workspace::load(&path).unwrap().entries().is_empty());
    }

    #[test]
    fn recent_entries_are_bounded_and_reopening_does_not_duplicate_them() {
        let mut recent = Workspace::default();
        let keep = PathBuf::from("/pin");
        recent.remember(keep.clone(), None, false, None);
        recent.toggle_pin(&keep);
        for number in 0..40 {
            recent.remember(PathBuf::from(format!("/repo-{number}")), None, false, None);
        }
        recent.remember(PathBuf::from("/repo-37"), None, false, None);
        let list = recent.entries();
        assert_eq!(list[0].path, keep);
        assert_eq!(list[1].path, PathBuf::from("/repo-37"));
        assert_eq!(list.len(), 17);
    }
}
