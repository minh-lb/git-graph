use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
};

const LIMIT: u64 = 64 * 1024;

pub struct Drafts(PathBuf);

impl Drafts {
    pub fn open() -> Option<Self> {
        let home = || {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let state = if cfg!(target_os = "macos") {
            home()?.join("Library/Application Support")
        } else {
            env::var_os("XDG_STATE_HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .or_else(|| home().map(|home| home.join(".local/state")))?
        };
        Some(Self::at(state.join("git-graph").join("commit-drafts")))
    }

    fn at(directory: PathBuf) -> Self {
        Self(directory)
    }

    fn path(&self, key: &str) -> io::Result<PathBuf> {
        let valid = key.starts_with("v2-")
            && key.len() <= 200
            && key
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || matches!(b, b'v' | b'.' | b'-'));
        if !valid {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid worktree draft key",
            ));
        }
        Ok(self.0.join(key))
    }

    pub fn load(&self, key: &str) -> io::Result<String> {
        let path = self.path(key)?;
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.is_file() || metadata.len() > LIMIT => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid draft file",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
        let mut draft = String::new();
        fs::File::open(path)?
            .take(LIMIT + 1)
            .read_to_string(&mut draft)?;
        if draft.len() as u64 > LIMIT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "draft exceeds 64 KiB",
            ));
        }
        Ok(draft)
    }

    pub fn save(&self, key: &str, draft: &str) -> io::Result<()> {
        let path = self.path(key)?;
        if draft.is_empty() {
            return match fs::remove_file(path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            };
        }
        if draft.len() as u64 > LIMIT || draft.contains('\0') {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid draft text",
            ));
        }
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&self.0)?;
        let mut temporary = tempfile::NamedTempFile::new_in(&self.0)?;
        temporary.write_all(draft.as_bytes())?;
        temporary.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Drafts;
    use std::fs;

    #[test]
    fn draft_round_trips_and_clears_without_touching_another_worktree() {
        let directory = tempfile::tempdir().unwrap();
        let drafts = Drafts::at(directory.path().join("drafts"));
        drafts
            .save("v2-a.b-a.c", "Ghi chú\n\nDòng thứ hai")
            .unwrap();
        drafts.save("v2-a.d-a.e", "Another worktree").unwrap();

        let reopened = Drafts::at(directory.path().join("drafts"));
        assert_eq!(
            reopened.load("v2-a.b-a.c").unwrap(),
            "Ghi chú\n\nDòng thứ hai"
        );
        reopened.save("v2-a.b-a.c", "").unwrap();
        assert_eq!(reopened.load("v2-a.b-a.c").unwrap(), "");
        assert_eq!(reopened.load("v2-a.d-a.e").unwrap(), "Another worktree");
    }

    #[test]
    fn invalid_keys_and_oversize_drafts_never_overwrite_the_last_valid_message() {
        let directory = tempfile::tempdir().unwrap();
        let drafts = Drafts::at(directory.path().join("drafts"));
        drafts.save("v2-a.b-a.c", "before").unwrap();
        assert!(drafts.save("../outside", "tampered").is_err());
        assert!(!directory.path().join("outside").exists());
        assert!(drafts.save("v2-a.b-a.c", &"a".repeat(65_537)).is_err());
        assert_eq!(drafts.load("v2-a.b-a.c").unwrap(), "before");
        fs::write(directory.path().join("drafts/v2-a.b-a.c"), [0xff]).unwrap();
        assert!(drafts.load("v2-a.b-a.c").is_err());
    }
}
