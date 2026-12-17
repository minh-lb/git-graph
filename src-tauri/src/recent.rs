use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const MAX_REPOS: usize = 24;
const MAX_BYTES: u64 = 1_000_000;

#[derive(Default)]
pub struct Store(Mutex<()>);

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Entry {
    pub id: u32,
    pub path: PathBuf,
    pub pinned: bool,
}

#[derive(Serialize)]
pub struct Item<'a> {
    id: u32,
    name: String,
    path: std::borrow::Cow<'a, str>,
    pinned: bool,
    missing: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Catalog {
    next_id: u32,
    entries: Vec<Entry>,
}

impl Catalog {
    fn remember(&mut self, path: &Path, replace: Option<u32>) -> Result<u32, &'static str> {
        if let Some(index) = self.entries.iter().position(|entry| entry.path == path) {
            let old = self.entries.remove(index);
            let duplicate = replace
                .filter(|id| *id != old.id)
                .and_then(|id| self.entries.iter().position(|entry| entry.id == id))
                .map(|index| self.entries.remove(index));
            let id = old.id;
            let pinned = old.pinned || duplicate.is_some_and(|entry| entry.pinned);
            self.entries.insert(0, Entry { pinned, ..old });
            return Ok(id);
        }
        if let Some(index) =
            replace.and_then(|id| self.entries.iter().position(|entry| entry.id == id))
        {
            let mut entry = self.entries.remove(index);
            entry.path = path.to_owned();
            let id = entry.id;
            self.entries.insert(0, entry);
            return Ok(id);
        }
        while self.entries.len() >= MAX_REPOS {
            let Some(index) = self.entries.iter().rposition(|entry| !entry.pinned) else {
                return Err("All recent repositories are pinned. Unpin one to remember another.");
            };
            self.entries.remove(index);
        }
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or("Recent repository IDs are exhausted.")?;
        self.entries.insert(
            0,
            Entry {
                id: self.next_id,
                path: path.to_owned(),
                pinned: false,
            },
        );
        Ok(self.next_id)
    }
}

pub fn list(app: &AppHandle) -> Result<Vec<serde_json::Value>, String> {
    access(app, |catalog, _| {
        let mut entries: Vec<_> = catalog.entries.iter().collect();
        entries.sort_by_key(|entry| !entry.pinned);
        entries
            .into_iter()
            .map(|entry| {
                serde_json::to_value(Item {
                    id: entry.id,
                    name: entry
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    path: entry.path.to_string_lossy(),
                    pinned: entry.pinned,
                    missing: !entry.path.is_dir(),
                })
                .map_err(|_| "Could not display recent repositories.".into())
            })
            .collect()
    })
}

pub fn path(app: &AppHandle, id: u32) -> Result<PathBuf, String> {
    access(app, |catalog, _| {
        catalog
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.path.clone())
            .ok_or_else(|| "This repository is no longer in the recent list.".into())
    })
}

pub fn remember(app: &AppHandle, path: &Path, replace: Option<u32>) -> Result<u32, String> {
    if path.to_str().is_none() {
        return Err("This path cannot be saved in the recent list.".into());
    }
    access(app, |catalog, file| {
        let id = catalog.remember(path, replace)?;
        save(file, catalog)?;
        Ok(id)
    })
}

pub fn change(app: &AppHandle, id: u32, pinned: Option<bool>) -> Result<(), String> {
    access(app, |catalog, file| {
        let index = catalog
            .entries
            .iter()
            .position(|entry| entry.id == id)
            .ok_or("This repository is no longer in the recent list.")?;
        if let Some(value) = pinned {
            catalog.entries[index].pinned = value;
        } else {
            catalog.entries.remove(index);
        }
        save(file, catalog)
    })
}

fn access<T>(
    app: &AppHandle,
    f: impl FnOnce(&mut Catalog, &Path) -> Result<T, String>,
) -> Result<T, String> {
    let store = app.state::<Store>();
    let _guard = store
        .0
        .lock()
        .map_err(|_| "Recent repositories are unavailable.")?;
    let file = app
        .path()
        .app_data_dir()
        .map_err(|_| "Recent repositories are unavailable.")?
        .join("recent-repositories.json");
    let mut catalog = match fs::File::open(&file) {
        Ok(file) => {
            let mut bytes = Vec::new();
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "Could not read recent repositories.")?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err("Recent repository data is too large.".into());
            }
            serde_json::from_slice(&bytes).map_err(|_| "Recent repository data is unreadable.")?
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Catalog::default(),
        Err(_) => return Err("Could not read recent repositories.".into()),
    };
    f(&mut catalog, &file)
}

fn save(file: &Path, catalog: &Catalog) -> Result<(), String> {
    fn write(file: &Path, catalog: &Catalog) -> io::Result<()> {
        let dir = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(dir)?;
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let scratch = dir.join(format!(".recent-{}-{nonce}.tmp", std::process::id()));
        let mut stream = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&scratch)?;
        let result = (|| {
            serde_json::to_writer(&mut stream, catalog).map_err(io::Error::other)?;
            stream.flush()?;
            stream.sync_all()?;
            fs::rename(&scratch, file)
        })();
        if result.is_err() {
            let _ = fs::remove_file(scratch);
        }
        result
    }
    write(file, catalog).map_err(|_| "Could not save recent repositories.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_path_keeps_id_and_moved_pinned_repo_keeps_pin() {
        let mut list = Catalog::default();
        let first = list.remember(Path::new("/one/demo"), None).unwrap();
        let second = list.remember(Path::new("/two/demo"), None).unwrap();
        assert_ne!(first, second);
        assert_eq!(list.remember(Path::new("/one/demo"), None), Ok(first));
        list.entries[0].pinned = true;
        assert_eq!(
            list.remember(Path::new("/elsewhere/demo"), Some(first)),
            Ok(first)
        );
        assert!(list.entries[0].pinned);
        assert_eq!(list.entries[0].path, Path::new("/elsewhere/demo"));
    }

    #[test]
    fn cap_never_evicts_pinned_and_does_not_reuse_ids() {
        let mut list = Catalog::default();
        let pinned = list.remember(Path::new("/pin"), None).unwrap();
        list.entries[0].pinned = true;
        for n in 0..MAX_REPOS + 2 {
            list.remember(Path::new(&format!("/repo{n}")), None)
                .unwrap();
        }
        assert_eq!(list.entries.len(), MAX_REPOS);
        assert!(list.entries.iter().any(|entry| entry.id == pinned));
        assert!(!list.entries.iter().any(|entry| entry.id == 2));
    }
}
