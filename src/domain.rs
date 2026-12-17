use std::{collections::HashMap, fmt, path::PathBuf};

use chrono::{DateTime, FixedOffset};

use crate::error::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectFormat {
    Sha1,
    Sha256,
}

impl ObjectFormat {
    pub const fn hex_len(self) -> usize {
        match self {
            Self::Sha1 => 40,
            Self::Sha256 => 64,
        }
    }
}

/// A validated, unabbreviated Git object ID for one repository's object format.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ObjectId(Box<str>);

impl ObjectId {
    pub fn parse(value: &str, format: ObjectFormat) -> Result<Self, Error> {
        if value.len() != format.hex_len()
            || !value
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(Error::CorruptData("invalid full Git object ID"));
        }
        Ok(Self(value.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ObjectId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    Head,
    All,
    Branches { include_origin: bool },
    Branch(Vec<u8>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    Symbolic { branch: String, tip: ObjectId },
    Detached(ObjectId),
    Unborn { branch: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoInfo {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
    pub worktree: Option<PathBuf>,
    pub object_format: ObjectFormat,
    pub shallow: bool,
    pub head: Head,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryLimit(u32);

impl HistoryLimit {
    pub const MAX: u32 = 100_000;
    pub const DEFAULT: Self = Self(500);

    pub fn new(value: u32) -> Option<Self> {
        (1..=Self::MAX).contains(&value).then_some(Self(value))
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    pub const fn with_probe(self) -> u32 {
        self.0 + 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub name: Vec<u8>,
    pub kind: RefKind,
    pub target: ObjectId,
}

impl Reference {
    pub fn is_origin(&self) -> bool {
        self.kind == RefKind::Remote && self.name.starts_with(b"refs/remotes/origin/")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    pub id: ObjectId,
    pub parents: Vec<ObjectId>,
    pub author: String,
    pub email: String,
    pub authored_at: DateTime<FixedOffset>,
    pub committed_at: DateTime<FixedOffset>,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BoundaryReason {
    Limit,
    Shallow,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boundary {
    pub child: ObjectId,
    pub target: Option<ObjectId>,
    pub reason: BoundaryReason,
}

#[derive(Debug)]
pub struct History {
    pub scope: Scope,
    pub head: Head,
    pub refs: Vec<Reference>,
    pub commits: Vec<Commit>,
    pub index: HashMap<ObjectId, usize>,
    pub boundaries: Vec<Boundary>,
    pub truncated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_ids_are_lowercase_and_format_specific() {
        for format in [ObjectFormat::Sha1, ObjectFormat::Sha256] {
            let valid = "a0".repeat(format.hex_len() / 2);
            assert_eq!(ObjectId::parse(&valid, format).unwrap().as_str(), valid);
            assert!(ObjectId::parse(&valid.to_uppercase(), format).is_err());
            assert!(ObjectId::parse(&valid[..valid.len() - 1], format).is_err());
            assert!(ObjectId::parse(&"g".repeat(format.hex_len()), format).is_err());
        }
        assert!(ObjectId::parse(&"f".repeat(64), ObjectFormat::Sha1).is_err());
        assert!(ObjectId::parse(&"f".repeat(40), ObjectFormat::Sha256).is_err());
    }

    #[test]
    fn history_limits_include_boundaries_and_one_probe() {
        assert!(HistoryLimit::new(0).is_none());
        assert_eq!(HistoryLimit::new(1).unwrap().with_probe(), 2);
        assert_eq!(HistoryLimit::DEFAULT.with_probe(), 501);
        assert_eq!(HistoryLimit::new(100_000).unwrap().with_probe(), 100_001);
        assert!(HistoryLimit::new(100_001).is_none());
    }
}
