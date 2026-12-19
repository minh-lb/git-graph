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
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub sidebar: Sidebar,
    #[serde(default)]
    pub split_diff: bool,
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

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Light,
    #[default]
    Dark,
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: u32,
    pub foreground: u32,
    pub panel: u32,
    pub accent: u32,
    pub muted: u32,
    pub selection: u32,
    pub danger: u32,
    pub lanes: [u32; 6],
}

impl Theme {
    pub fn toggle(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::Dark => Palette {
                background: 0x141920,
                foreground: 0xdde6ef,
                panel: 0x1b2028,
                accent: 0x8bdbc7,
                muted: 0x9caaba,
                selection: 0x23443f,
                danger: 0xffa0a8,
                lanes: [0x8bdbc7, 0x82aaff, 0xefb66c, 0xc6a0f6, 0xf08792, 0x6ec7de],
            },
            Self::Light => Palette {
                background: 0xf7f9fb,
                foreground: 0x1d2835,
                panel: 0xeaf0f5,
                accent: 0x08634f,
                muted: 0x4b5b6c,
                selection: 0xcbeadd,
                danger: 0xa3203b,
                lanes: [0x087b63, 0x275abb, 0x8c4f00, 0x7042a3, 0xb22b51, 0x11738c],
            },
        }
    }
}

#[derive(Clone, Copy)]
pub enum RefGroup {
    Local,
    Origin,
    Tags,
}

impl RefGroup {
    pub const ALL: [Self; 3] = [Self::Local, Self::Origin, Self::Tags];
    pub fn title(self) -> &'static str {
        match self {
            Self::Local => "Local branches",
            Self::Origin => "Origin branches",
            Self::Tags => "Tags",
        }
    }
    pub fn kind(self) -> &'static str {
        match self {
            Self::Local => "branch",
            Self::Origin => "remote",
            Self::Tags => "tag",
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(default)]
pub struct Sidebar {
    pub visible: bool,
    closed: [bool; 3],
    preferred_width: u16,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            visible: true,
            closed: [false; 3],
            preferred_width: Self::DEFAULT_WIDTH,
        }
    }
}

impl Sidebar {
    pub const DEFAULT_WIDTH: u16 = 190;

    pub fn width_bounds(window_width: u16) -> (u16, u16) {
        let maximum = window_width
            .saturating_sub(360)
            .max(window_width / 3)
            .min(420);
        (140.min(maximum), maximum)
    }

    pub fn bounded_width(requested: i32, window_width: u16) -> u16 {
        let (min, max) = Self::width_bounds(window_width);
        requested.clamp(min.into(), max.into()) as u16
    }

    pub fn width(&self, window_width: u16) -> u16 {
        Self::bounded_width(self.preferred_width.into(), window_width)
    }

    pub fn set_width(&mut self, requested: i32, window_width: u16) -> bool {
        let next = Self::bounded_width(requested, window_width);
        if self.preferred_width == next {
            return false;
        }
        self.preferred_width = next;
        true
    }

    pub fn reset_width(&mut self) {
        self.preferred_width = Self::DEFAULT_WIDTH;
    }

    pub fn is_open(&self, group: RefGroup) -> bool {
        !self.closed[group as usize]
    }

    pub fn toggle(&mut self, group: RefGroup) {
        let closed = &mut self.closed[group as usize];
        *closed = !*closed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_width_clamps_for_window_without_erasing_the_saved_preference() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.json");
        fs::write(&path, r#"{"recent":[],"sidebar":{"visible":true}}"#).unwrap();
        let mut state = Workspace::load(&path).unwrap();
        assert_eq!(state.sidebar.preferred_width, 190);
        assert_eq!(state.sidebar.width(1200), 190);
        state.sidebar.set_width(350, 1200);
        assert_eq!(state.sidebar.width(520), 173);
        assert_eq!(state.sidebar.width(240), 80);
        assert_eq!(state.sidebar.width(1200), 350);
        state.save(&path).unwrap();
        let mut reopened = Workspace::load(&path).unwrap();
        assert_eq!(reopened.sidebar.width(1200), 350);
        reopened.sidebar.set_width(2000, 1200);
        assert_eq!(reopened.sidebar.width(1200), 420);
        reopened.sidebar.set_width(-10, 1200);
        assert_eq!(reopened.sidebar.width(1200), 140);
    }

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
    #[test]
    fn existing_state_and_new_theme_sidebar_preferences_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.json");
        fs::write(&path, r#"{"recent":[]}"#).unwrap();
        let mut state = Workspace::load(&path).unwrap();
        assert_eq!(state.theme, Theme::Dark);
        assert!(!state.split_diff);
        state.split_diff = true;
        assert!(state.sidebar.visible);
        assert!(state.sidebar.is_open(RefGroup::Local));
        state.theme = state.theme.toggle();
        state.sidebar.visible = false;
        state.sidebar.toggle(RefGroup::Origin);
        state.save(&path).unwrap();
        let state = Workspace::load(&path).unwrap();
        assert_eq!(state.theme, Theme::Light);
        assert!(state.split_diff);
        assert!(!state.sidebar.visible);
        assert!(!state.sidebar.is_open(RefGroup::Origin));
        assert!(state.sidebar.is_open(RefGroup::Tags));
        assert_ne!(
            state.theme.palette().background,
            Theme::Dark.palette().background
        );
    }
}
