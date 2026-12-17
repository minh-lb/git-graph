use std::{collections::VecDeque, fmt::Write};

use crate::{
    domain::{BoundaryReason, History, ObjectId},
    plain::safe_line,
};

const CACHE_BYTES: usize = 16 * 1024 * 1024;
const CACHE_ENTRIES: usize = 256;

#[derive(Default)]
pub(crate) struct DetailCache {
    lru: VecDeque<(ObjectId, String)>,
    bytes: usize,
}

impl DetailCache {
    pub(crate) fn get(&mut self, id: &ObjectId) -> Option<String> {
        let index = self.lru.iter().position(|(key, _)| key == id)?;
        let item = self.lru.remove(index)?;
        let value = item.1.clone();
        self.lru.push_back(item);
        Some(value)
    }

    pub(crate) fn insert(&mut self, id: ObjectId, message: String) {
        if message.len() > CACHE_BYTES {
            return;
        }
        if let Some(index) = self.lru.iter().position(|(key, _)| key == &id) {
            if let Some((_, old)) = self.lru.remove(index) {
                self.bytes -= old.len();
            }
        }
        while self.lru.len() >= CACHE_ENTRIES || self.bytes + message.len() > CACHE_BYTES {
            let (_, old) = self.lru.pop_front().expect("over budget");
            self.bytes -= old.len();
        }
        self.bytes += message.len();
        self.lru.push_back((id, message));
    }
}

pub(crate) fn text(history: &History, index: usize, message: Option<&str>) -> String {
    let commit = &history.commits[index];
    let mut out = format!(
        "Commit: {}\nAuthor: {} <{}>\nAuthor date: {}\nCommit date: {}\n",
        commit.id,
        safe_line(&commit.author, 512),
        safe_line(&commit.email, 512),
        commit.authored_at.to_rfc3339(),
        commit.committed_at.to_rfc3339(),
    );
    let shallow = history
        .boundaries
        .iter()
        .any(|b| b.child == commit.id && b.reason == BoundaryReason::Shallow);
    if commit.parents.is_empty() {
        out.push_str(if shallow {
            "Parents: unavailable (shallow history)\n"
        } else {
            "Parents: none (root)\n"
        });
    }
    for (n, parent) in commit.parents.iter().enumerate() {
        let _ = writeln!(out, "Parent {}: {}", n + 1, parent);
    }
    for reference in history.refs.iter().filter(|r| r.target == commit.id) {
        let _ = writeln!(
            out,
            "Ref: {}",
            safe_line(&String::from_utf8_lossy(&reference.name), 512)
        );
    }
    out.push('\n');
    if let Some(message) = message {
        for line in message.split('\n') {
            out.push_str(&safe_line(line, line.len()));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::ObjectFormat;

    fn id(n: usize) -> ObjectId {
        ObjectId::parse(&format!("{n:040x}"), ObjectFormat::Sha1).unwrap()
    }

    #[test]
    fn evicts_least_recently_used_after_byte_budget_and_accounts_for_replacement() {
        let mut cache = DetailCache::default();
        for n in 0..16 {
            cache.insert(id(n), "x".repeat(1024 * 1024));
        }
        assert!(cache.get(&id(0)).is_some());
        cache.insert(id(16), "x".repeat(1024 * 1024));
        assert!(cache.get(&id(1)).is_none());
        assert!(cache.get(&id(0)).is_some());
        cache.insert(id(0), "updated".into());
        assert_eq!(cache.get(&id(0)).as_deref(), Some("updated"));
        assert_eq!(cache.bytes, 15 * 1024 * 1024 + 7);
    }
}
