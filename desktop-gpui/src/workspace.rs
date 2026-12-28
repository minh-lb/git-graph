use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
};

const LIMIT: usize = 24;
const MAX_BYTES: u64 = 1024 * 1024;

type SavedScope<'a> = (bool, Option<(&'a str, &'a str)>);

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPosition {
    pub selected: Option<String>,
    pub top_commit: Option<String>,
    pub horizontal: i32,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub pinned: bool,
    worktree: Option<String>,
    origin: bool,
    branch: Option<(String, String)>,
    #[serde(default)]
    history: HistoryPosition,
    #[serde(default)]
    sidebar: Option<Sidebar>,
}

impl Recent {
    pub fn history(
        &self,
        identity: Option<&str>,
        scope: SavedScope<'_>,
    ) -> Option<&HistoryPosition> {
        (self.scope(identity) == Some(scope)).then_some(&self.history)
    }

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
    legacy_catalog_imported: bool,
    #[serde(default)]
    pub theme: Theme,
    #[serde(default)]
    pub sidebar: Sidebar,
    #[serde(default)]
    pub split_diff: bool,
    #[serde(default)]
    pub locale: Locale,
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

    pub fn import_legacy_catalog(&mut self, path: &Path) -> io::Result<bool> {
        if self.legacy_catalog_imported {
            return Ok(false);
        }
        #[derive(Deserialize)]
        struct LegacyEntry {
            path: PathBuf,
            pinned: bool,
        }
        #[derive(Deserialize)]
        struct LegacyCatalog {
            entries: Vec<LegacyEntry>,
        }
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_file() || meta.len() > MAX_BYTES => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid legacy catalog",
                ));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
        let mut data = Vec::new();
        fs::File::open(path)?
            .take(MAX_BYTES + 1)
            .read_to_end(&mut data)?;
        if data.len() as u64 > MAX_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "legacy catalog is too large",
            ));
        }
        let catalog: LegacyCatalog = serde_json::from_slice(&data)?;
        for entry in catalog.entries.into_iter().take(24) {
            if entry.path.is_absolute() && self.find(&entry.path).is_none() {
                self.recent.push(Recent {
                    path: entry.path,
                    pinned: entry.pinned,
                    // Trust only the shortcut. Git discovers and validates the checkout
                    // on first explicit open; no old scope or identity is imported.
                    worktree: None,
                    origin: false,
                    branch: None,
                    history: HistoryPosition::default(),
                    sidebar: None,
                });
            }
        }
        self.limit();
        self.legacy_catalog_imported = true;
        Ok(true)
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
        let existing = self.find(&path);
        let pinned = existing.is_some_and(|item| item.pinned);
        let history = existing
            .filter(|item| {
                worktree.is_some()
                    && item.worktree == worktree
                    && item.origin == origin
                    && item.branch == branch
            })
            .map(|item| item.history.clone())
            .unwrap_or_default();
        let sidebar = existing
            .filter(|item| worktree.is_some() && item.worktree == worktree)
            .and_then(|item| item.sidebar.clone());
        let entry = Recent {
            path,
            pinned,
            worktree,
            origin,
            branch,
            history,
            sidebar,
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

    pub fn restore_sidebar(&mut self, path: &Path, identity: Option<&str>) {
        if let Some(saved) = self
            .find(path)
            .filter(|entry| identity.is_some() && entry.worktree.as_deref() == identity)
            .and_then(|entry| entry.sidebar.clone())
        {
            self.sidebar = saved;
        } else if self.recent.iter().any(|entry| entry.sidebar.is_some()) {
            // Legacy workspaces had one global value; use it only until a
            // repository-specific preference has first been stored.
            self.sidebar = Sidebar::default();
        }
    }

    pub fn save_sidebar(&mut self, path: &Path, identity: Option<&str>) {
        if let Some(entry) = self.recent.iter_mut().find(|entry| {
            identity.is_some() && entry.path == path && entry.worktree.as_deref() == identity
        }) {
            entry.sidebar = Some(self.sidebar.clone());
        }
    }

    pub fn save_history(
        &mut self,
        path: &Path,
        identity: Option<&str>,
        history: HistoryPosition,
    ) -> bool {
        if let Some(entry) = self.recent.iter_mut().find(|entry| {
            identity.is_some() && entry.path == path && entry.worktree.as_deref() == identity
        }) && entry.history != history
        {
            entry.history = history;
            return true;
        }
        false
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
pub enum Locale {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "vi")]
    Vietnamese,
}

impl Locale {
    pub const ALL: [Self; 2] = [Self::English, Self::Vietnamese];

    pub fn flag(self) -> &'static str {
        match self {
            Self::English => "🇬🇧",
            Self::Vietnamese => "🇻🇳",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Vietnamese => "Tiếng Việt",
        }
    }

    pub fn text(self, label: &'static str) -> &'static str {
        if self == Self::English {
            return label;
        }
        match label {
            "1 match" => "1 kết quả",
            "After" => "Sau",
            "All branches" => "Tất cả nhánh",
            "Back to history" => "Về lịch sử",
            "Before" => "Trước",
            "Cancel" => "Hủy",
            "Changed files since merge base" => "Tệp thay đổi kể từ commit gốc chung",
            "Choose a local Git repository to view its history." => {
                "Chọn repo Git cục bộ để xem lịch sử."
            }
            "Close" => "Đóng",
            "Close commit search" => "Đóng tìm kiếm commit",
            "Close comparison" => "Đóng so sánh",
            "Close diff" => "Đóng bản diff",
            "Commit list truncated" => "Danh sách commit đã được rút gọn",
            "Commit message must be at most 64 KiB." => {
                "Nội dung commit không được vượt quá 64 KiB."
            }
            "Commit staged changes" => "Commit thay đổi đã stage",
            "Compare branches" => "So sánh nhánh",
            "Confirm branch change" => "Xác nhận thay đổi nhánh",
            "Conflict" => "Xung đột",
            "Create branch" => "Tạo nhánh",
            "Delete…" => "Xóa…",
            "Detached HEAD" => "HEAD tách rời",
            "Fetch origin" => "Fetch origin",
            "File diff" => "So sánh tệp",
            "File list truncated" => "Danh sách tệp đã được rút gọn",
            "Find commits" => "Tìm commit",
            "Find branch/tag" => "Tìm nhánh hoặc tag",
            "Branch or tag name" => "Tên nhánh hoặc tag",
            "Clear ref filter" => "Bỏ lọc nhánh và tag",
            "No matching refs" => "Không tìm thấy nhánh hoặc tag",
            "Forget" => "Bỏ mục này",
            "Ready" => "Sẵn sàng",
            "Select hunk" => "Chọn khối thay đổi",
            "(no subject)" => "(không tiêu đề)",
            "Copy commit hash" => "Sao chép mã commit",
            "Root commit" => "Commit gốc",
            "Parents" => "Commit cha",
            "Committed" => "Đã commit",
            "Compared with parent" => "So sánh với commit cha",
            "No changed files." => "Không có tệp thay đổi.",
            "Filters" => "Bộ lọc",
            "Author" => "Tác giả",
            "Name or email" => "Tên hoặc email",
            "From" => "Từ ngày",
            "Through" => "Đến ngày",
            "Enter a valid date (YYYY-MM-DD)." => "Nhập ngày hợp lệ (YYYY-MM-DD).",
            "The end date must not precede the start date." => {
                "Ngày kết thúc không được trước ngày bắt đầu."
            }
            "Hide branch sidebar" => "Ẩn danh sách nhánh",
            "Hide origin" => "Ẩn origin",
            "Include origin" => "Hiện origin",
            "Language" => "Ngôn ngữ",
            "Light mode" => "Chế độ sáng",
            "Load older commits" => "Tải commit cũ hơn",
            "Loaded commits" => "Commit đã tải",
            "Loading…" => "Đang tải…",
            "Local branches" => "Nhánh cục bộ",
            "Manage branch…" => "Quản lý nhánh…",
            "Base" => "Nhánh gốc",
            "Choose target" => "Chọn nhánh đích",
            "New local branch…" => "Tạo nhánh cục bộ…",
            "New origin branch…" => "Tạo nhánh trên origin…",
            "Next match" => "Kết quả sau",
            "No changed files" => "Không có tệp thay đổi",
            "No matches in loaded commits" => "Không có kết quả trong các commit đã tải",
            "No merged local branches with a removed upstream." => {
                "Không có nhánh cục bộ đã merge và mất nhánh theo dõi."
            }
            "No text diff" => "Không có diff văn bản",
            "No unique commits" => "Không có commit riêng",
            "No upstream" => "Không có nhánh theo dõi",
            "No working changes" => "Không có thay đổi chưa commit",
            "Open Repository…" => "Mở repo…",
            "Open a Git repository" => "Mở repo Git",
            "Open text editor" => "Mở trình soạn thảo",
            "Origin branches" => "Nhánh origin",
            "Origin fetched" => "Đã fetch origin",
            "Pin" => "Ghim",
            "Preview local cleanup" => "Xem trước danh sách dọn nhánh",
            "Previous match" => "Kết quả trước",
            "Pull (FF only)" => "Pull (chỉ fast-forward)",
            "Recent" => "Gần đây",
            "Recent repositories" => "Repo gần đây",
            "Refresh Working Changes" => "Tải lại thay đổi chưa commit",
            "Refresh history" => "Tải lại lịch sử",
            "Rename" => "Đổi tên",
            "Rename branch" => "Đổi tên nhánh",
            "Resize branch sidebar" => "Đổi độ rộng danh sách nhánh",
            "Resolve and save the file in your editor. Stage it using Git, then refresh here. Use Git or another tool for deleted or non-text files." => {
                "Sửa xung đột và lưu tệp trong trình soạn thảo. Dùng Git để stage rồi tải lại ở đây. Với tệp đã xóa hoặc không phải văn bản, dùng Git hoặc công cụ khác."
            }
            "Select the base branch" => "Chọn nhánh gốc",
            "Show branch sidebar" => "Hiện danh sách nhánh",
            "Side by side" => "Cạnh nhau",
            "Stage file" => "Stage tệp",
            "Stage selected" => "Stage phần đã chọn",
            "Staged" => "Đã stage",
            "Switch to dark mode" => "Chuyển sang chế độ tối",
            "Switch to light mode" => "Chuyển sang chế độ sáng",
            "Sync status" => "Trạng thái đồng bộ",
            "Tags" => "Thẻ",
            "Unified" => "Gộp dòng",
            "Unpin" => "Bỏ ghim",
            "Unstage file" => "Bỏ stage tệp",
            "Unstage selected" => "Bỏ stage phần đã chọn",
            "Unstaged" => "Chưa stage",
            "Untracked" => "Chưa được theo dõi",
            "Working Changes" => "Thay đổi chưa commit",
            "Commit message" => "Nội dung commit",
            "New branch name" => "Tên nhánh mới",
            "Push to" => "Push lên",
            "Publish" => "Đẩy nhánh mới lên",
            "Confirm branch deletion" => "Xác nhận xóa nhánh",
            "Review selected branches" => "Xem các nhánh đã chọn",
            "Local branch cleanup" => "Dọn nhánh cục bộ",
            "Only in" => "Chỉ có ở",
            "merged into" => "đã merge vào",
            "Binary file" => "Tệp nhị phân",
            "Diff truncated" => "Diff đã được rút gọn",
            _ => label,
        }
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

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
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
    fn sidebar_restores_per_worktree_and_survives_branch_scope_changes() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("workspace.json");
        let a = directory.path().join("a");
        let b = directory.path().join("b");
        let mut state = Workspace::default();
        state.restore_sidebar(&a, Some("a"));
        state.remember(a.clone(), Some("a".into()), false, None);
        state.sidebar.set_width(310, 1200);
        state.sidebar.visible = false;
        state.sidebar.toggle(RefGroup::Tags);
        state.save_sidebar(&a, Some("a"));
        state.remember(
            a.clone(),
            Some("a".into()),
            true,
            Some(("branch".into(), "main".into())),
        );
        state.restore_sidebar(&b, Some("b"));
        state.remember(b.clone(), Some("b".into()), false, None);
        assert_eq!(state.sidebar.width(1200), 190);
        assert!(state.sidebar.visible);
        state.sidebar.set_width(240, 1200);
        state.save_sidebar(&b, Some("b"));
        state.save(&file).unwrap();
        let mut state = Workspace::load(&file).unwrap();
        state.restore_sidebar(&a, Some("a"));
        assert_eq!(state.sidebar.width(1200), 310);
        assert!(!state.sidebar.visible);
        assert!(!state.sidebar.is_open(RefGroup::Tags));
        state.restore_sidebar(&b, Some("b"));
        assert_eq!(state.sidebar.width(1200), 240);
        state.restore_sidebar(&a, Some("replacement"));
        assert_eq!(state.sidebar.width(1200), 190);
        assert!(state.sidebar.visible);
    }

    #[test]
    fn language_prefers_english_for_existing_files_and_persists_vietnamese() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.json");
        fs::write(&path, r#"{"recent":[]}"#).unwrap();
        let mut state = Workspace::load(&path).unwrap();
        assert_eq!(state.locale, Locale::English);
        assert_eq!(state.locale.text("Working Changes"), "Working Changes");
        state.locale = Locale::Vietnamese;
        state.save(&path).unwrap();
        let locale = Workspace::load(&path).unwrap().locale;
        assert_eq!(locale, Locale::Vietnamese);
        assert_eq!(locale.text("Working Changes"), "Thay đổi chưa commit");
        assert_eq!(locale.text("untranslated"), "untranslated");
    }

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
    fn legacy_import_preserves_native_entries_and_does_not_resurrect_forgotten_paths() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy.json");
        let workspace_path = dir.path().join("workspace.json");
        let old = dir.path().join("old");
        let native = dir.path().join("native");
        let records = serde_json::json!({"entries": [
            {"path": old, "pinned": true},
            {"path": native, "pinned": true},
            {"path": "relative", "pinned": true}
        ]});
        let bytes = serde_json::to_vec(&records).unwrap();
        std::fs::write(&legacy, &bytes).unwrap();
        let mut workspace = Workspace::default();
        workspace.remember(native.clone(), Some("current-id".into()), true, None);
        assert!(workspace.import_legacy_catalog(&legacy).unwrap());
        let imported = workspace.find(&old).unwrap();
        assert!(imported.pinned);
        assert_eq!(imported.scope(Some("current-id")), None);
        assert!(!workspace.find(&native).unwrap().pinned);
        assert_eq!(
            workspace.find(&native).unwrap().scope(Some("current-id")),
            Some((true, None))
        );
        assert_eq!(workspace.entries().len(), 2);
        assert_eq!(std::fs::read(&legacy).unwrap(), bytes);
        workspace.forget(&old);
        workspace.save(&workspace_path).unwrap();
        let mut reopened = Workspace::load(&workspace_path).unwrap();
        assert!(!reopened.import_legacy_catalog(&legacy).unwrap());
        assert!(reopened.find(&old).is_none());
    }

    #[test]
    fn history_round_trips_only_for_the_same_worktree_and_branch_scope() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("workspace.json");
        let repo = directory.path().join("repo");
        let scope = (true, Some(("branch", "topic")));
        let position = super::HistoryPosition {
            selected: Some("selected".into()),
            top_commit: Some("visible".into()),
            horizontal: -42,
        };
        let mut workspace = Workspace::default();
        workspace.remember(
            repo.clone(),
            Some("checkout".into()),
            true,
            Some(("branch".into(), "topic".into())),
        );
        assert!(!workspace.save_history(&repo, Some("other"), position.clone()));
        assert!(workspace.save_history(&repo, Some("checkout"), position.clone()));
        workspace.save(&path).unwrap();
        let mut reopened = Workspace::load(&path).unwrap();
        let entry = reopened.find(&repo).unwrap();
        assert_eq!(entry.history(Some("checkout"), scope), Some(&position));
        assert_eq!(entry.history(Some("other"), scope), None);
        assert_eq!(entry.history(Some("checkout"), (false, None)), None);
        reopened.remember(
            repo.clone(),
            Some("other".into()),
            true,
            Some(("branch".into(), "topic".into())),
        );
        assert_eq!(
            reopened.find(&repo).unwrap().history(Some("other"), scope),
            Some(&super::HistoryPosition::default())
        );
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
        assert_eq!(list.len(), super::LIMIT + 1);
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
