use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    io::{self, Read},
    os::unix::ffi::OsStringExt,
    path::Path,
};

use chrono::DateTime;
use rustix::fs::{Mode, OFlags, open};

use super::{
    process::{Cancellation, GitRunner, Operation},
    repository::discover,
};
use crate::{
    domain::{
        Boundary, BoundaryReason, Commit, Head, History, HistoryLimit, ObjectFormat, ObjectId,
        RefKind, Reference, RepoInfo, Scope,
    },
    error::Error,
};

const HISTORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const REFS_LIMIT_BYTES: usize = 16 * 1024 * 1024;
const SHALLOW_LIMIT_BYTES: usize = 8 * 1024 * 1024;
const LOG_FORMAT: &str = "--format=tformat:%H%x00%P%x00%an%x00%ae%x00%aI%x00%cI%x00%s";

pub fn load_history(
    runner: &GitRunner,
    repository: &RepoInfo,
    scope: Scope,
    limit: HistoryLimit,
    cancellation: &Cancellation,
) -> Result<History, Error> {
    let cwd = repository
        .worktree
        .as_deref()
        .unwrap_or(&repository.git_dir);
    // A manual reload is a new snapshot. Revalidate offline preconditions and
    // read HEAD again before walking objects; remote changes are not fetched.
    let repository = discover(runner, cwd, cancellation)?;
    let git = |operation, args: &[&str], input: &[u8], cap| {
        runner
            .run(cwd, operation, args, input, cap, cancellation)?
            .require_success(operation)
            .map(|output| output.stdout)
    };
    let output = git(
        Operation::ForEachRef,
        &[
            "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)%00",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
        b"",
        REFS_LIMIT_BYTES,
    )?;
    let refs = parse_refs(&output, repository.object_format, |input| {
        git(
            Operation::CatFile,
            &["--batch-check=%(objectname) %(objecttype)"],
            input,
            REFS_LIMIT_BYTES,
        )
    })?;
    let ids = scope_ids(&scope, &repository.head, &refs)?;
    let mut input = Vec::new();
    for id in ids {
        input.extend_from_slice(id.as_str().as_bytes());
        input.push(b'\n');
    }

    let commits = if input.is_empty() {
        Vec::new()
    } else {
        let max = format!("--max-count={}", limit.with_probe());
        let bytes = git(
            Operation::Log,
            &[
                "--stdin",
                &max,
                "--topo-order",
                "--no-decorate",
                "--no-color",
                "--no-show-signature",
                "--no-notes",
                "--encoding=UTF-8",
                "-z",
                LOG_FORMAT,
                "--",
            ],
            &input,
            HISTORY_LIMIT_BYTES,
        )?;
        parse_log(
            &bytes,
            repository.object_format,
            limit.with_probe() as usize,
        )?
    };

    let shallow = if repository.shallow && !commits.is_empty() {
        let path = git(
            Operation::RevParse,
            &["--path-format=absolute", "--git-path", "shallow"],
            b"",
            64 * 1024,
        )?;
        load_shallow(&path, repository.object_format)?
    } else {
        HashSet::new()
    };
    finish_history(scope, repository.head, refs, commits, limit, &shallow)
}

pub(crate) fn unique_commits(
    runner: &GitRunner,
    repository: &RepoInfo,
    tip: &ObjectId,
    other: &ObjectId,
    cancellation: &Cancellation,
) -> Result<(Vec<Commit>, bool), Error> {
    const MAX_COMMITS: usize = 200;
    let max = format!("--max-count={}", MAX_COMMITS + 1);
    let input = format!("{}\n^{}\n", tip.as_str(), other.as_str());
    let cwd = repository
        .worktree
        .as_deref()
        .unwrap_or(&repository.git_dir);
    let output = runner
        .run(
            cwd,
            Operation::Log,
            [
                "--stdin",
                &max,
                "--topo-order",
                "--no-decorate",
                "--no-color",
                "--no-show-signature",
                "--no-notes",
                "--encoding=UTF-8",
                "-z",
                LOG_FORMAT,
                "--",
            ],
            input.as_bytes(),
            HISTORY_LIMIT_BYTES,
            cancellation,
        )?
        .require_success(Operation::Log)?;
    let mut commits = parse_log(&output.stdout, repository.object_format, MAX_COMMITS + 1)?;
    let truncated = commits.len() > MAX_COMMITS;
    commits.truncate(MAX_COMMITS);
    Ok((commits, truncated))
}

fn load_shallow(path: &[u8], format: ObjectFormat) -> Result<HashSet<ObjectId>, Error> {
    let name = path
        .strip_suffix(b"\n")
        .filter(|p| !p.is_empty() && !p.contains(&0))
        .ok_or(Error::CorruptData("invalid shallow file path"))?;
    let path = OsString::from_vec(name.to_vec());
    let fd = open(
        Path::new(&path),
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(io::Error::from)?;
    let file = std::fs::File::from(fd);
    if !file.metadata()?.is_file() {
        return Err(Error::CorruptData(
            "shallow path does not name a regular file",
        ));
    }
    let mut bytes = Vec::new();
    file.take((SHALLOW_LIMIT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > SHALLOW_LIMIT_BYTES {
        return Err(Error::ResourceLimit("Git shallow file"));
    }
    let rows = bytes
        .strip_suffix(b"\n")
        .ok_or(Error::CorruptData("invalid shallow file"))?;
    rows.split(|b| *b == b'\n')
        .map(|id| object_id(id, format))
        .collect()
}

fn object_id(bytes: &[u8], format: ObjectFormat) -> Result<ObjectId, Error> {
    ObjectId::parse(
        std::str::from_utf8(bytes).map_err(|_| Error::CorruptData("invalid object ID encoding"))?,
        format,
    )
}

fn parse_refs(
    bytes: &[u8],
    format: ObjectFormat,
    peel: impl FnOnce(&[u8]) -> Result<Vec<u8>, Error>,
) -> Result<Vec<Reference>, Error> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let mut pending = Vec::new();
    let mut tag_ids = Vec::new();
    let mut seen_tags = HashSet::new();
    let records = bytes
        .strip_suffix(b"\n")
        .ok_or(Error::CorruptData("incomplete ref output"))?;
    for record in records.split(|b| *b == b'\n') {
        let fields: Vec<_> = record.split(|b| *b == 0).collect();
        let [name, oid, object_type, symbolic, b""] = fields.as_slice() else {
            return Err(Error::CorruptData("invalid ref record"));
        };
        let kind = if name.starts_with(b"refs/heads/") {
            RefKind::Local
        } else if name.starts_with(b"refs/remotes/") {
            if !symbolic.is_empty() {
                continue;
            }
            RefKind::Remote
        } else if name.starts_with(b"refs/tags/") {
            RefKind::Tag
        } else {
            return Err(Error::CorruptData("unexpected ref namespace"));
        };
        let id = object_id(oid, format)?;
        match *object_type {
            b"commit" => pending.push((name.to_vec(), kind, id, false)),
            b"tag" if kind == RefKind::Tag => {
                if seen_tags.insert(id.clone()) {
                    tag_ids.push(id.clone());
                }
                pending.push((name.to_vec(), kind, id, true));
            }
            b"tree" | b"blob" if kind == RefKind::Tag => {}
            _ => return Err(Error::CorruptData("unexpected reference object type")),
        }
    }
    let mut peeled = HashMap::new();
    if !tag_ids.is_empty() {
        let mut input = Vec::new();
        for id in &tag_ids {
            input.extend_from_slice(id.as_str().as_bytes());
            input.extend_from_slice(b"^{}\n");
        }
        let output = peel(&input)?;
        let rows = output
            .strip_suffix(b"\n")
            .ok_or(Error::CorruptData("incomplete tag peel output"))?;
        let mut lines = rows.split(|b| *b == b'\n');
        for source in tag_ids {
            let line = lines
                .next()
                .ok_or(Error::CorruptData("missing tag peel result"))?;
            let mut fields = line.splitn(2, |b| *b == b' ');
            let resolved = fields
                .next()
                .ok_or(Error::CorruptData("missing peeled ID"))?;
            let kind = fields
                .next()
                .ok_or(Error::CorruptData("missing peeled type"))?;
            if !matches!(kind, b"commit" | b"tree" | b"blob") {
                return Err(Error::CorruptData("invalid or missing peeled tag object"));
            }
            let resolved = object_id(resolved, format)?;
            if kind == b"commit" {
                peeled.insert(source, resolved);
            }
        }
        if lines.next().is_some() {
            return Err(Error::CorruptData("unexpected tag peel result"));
        }
    }
    Ok(pending
        .into_iter()
        .filter_map(|(name, kind, id, annotated)| {
            let target = if annotated {
                peeled.get(&id)?.clone()
            } else {
                id
            };
            Some(Reference { name, kind, target })
        })
        .collect())
}

fn scope_ids(scope: &Scope, head: &Head, refs: &[Reference]) -> Result<Vec<ObjectId>, Error> {
    let head = match head {
        Head::Symbolic { tip, .. } | Head::Detached(tip) => Some(tip.clone()),
        Head::Unborn { .. } => None,
    };
    match scope {
        Scope::Head => Ok(head.into_iter().collect()),
        Scope::All => {
            let mut seen = HashSet::new();
            Ok(head
                .into_iter()
                .chain(refs.iter().map(|r| r.target.clone()))
                .filter(|id| seen.insert(id.clone()))
                .collect())
        }
        Scope::Branches { include_origin } => {
            let mut seen = HashSet::new();
            Ok(refs
                .iter()
                .filter(|reference| {
                    reference.kind == RefKind::Local || (*include_origin && reference.is_origin())
                })
                .map(|reference| reference.target.clone())
                .filter(|id| seen.insert(id.clone()))
                .collect())
        }
        Scope::Branch(name) => {
            let name_bytes = name.as_slice();
            let full = name_bytes.starts_with(b"refs/");
            let mut matching = refs.iter().filter(|r| {
                let prefix: &[u8] = match r.kind {
                    RefKind::Local => b"refs/heads/",
                    RefKind::Remote => b"refs/remotes/",
                    RefKind::Tag => return false,
                };
                if full {
                    r.name == name_bytes
                } else {
                    r.name.strip_prefix(prefix) == Some(name_bytes)
                }
            });
            let Some(reference) = matching.next() else {
                return Err(Error::InvalidRef(safe_label(name)));
            };
            if matching.next().is_some() {
                return Err(Error::InvalidRef(safe_label(name)));
            }
            Ok(vec![reference.target.clone()])
        }
    }
}

fn metadata(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut chars = text.chars();
    let mut output: String = chars
        .by_ref()
        .take(4096)
        .map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect();
    if chars.next().is_some() {
        output.push('…');
    }
    output
}

fn safe_label(name: &[u8]) -> String {
    metadata(name).chars().take(120).collect()
}

fn parse_log(bytes: &[u8], format: ObjectFormat, cap: usize) -> Result<Vec<Commit>, Error> {
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    let records = bytes
        .strip_suffix(&[0])
        .ok_or(Error::CorruptData("incomplete log output"))?;
    let mut fields = records.split(|b| *b == 0);
    let mut commits = Vec::new();
    while let Some(id) = fields.next() {
        if commits.len() == cap {
            return Err(Error::CorruptData("Git returned more rows than requested"));
        }
        let mut next_field = || {
            fields
                .next()
                .ok_or(Error::CorruptData("missing Git log field"))
        };
        let id = object_id(id, format)?;
        let parents = next_field()?;
        let parents = if parents.is_empty() {
            Vec::new()
        } else {
            parents
                .split(|b| *b == b' ')
                .map(|id| object_id(id, format))
                .collect::<Result<Vec<_>, _>>()?
        };
        let name = next_field()?;
        let email = next_field()?;
        let date = |field| {
            let text = std::str::from_utf8(field)
                .map_err(|_| Error::CorruptData("invalid timestamp encoding"))?;
            DateTime::parse_from_rfc3339(text)
                .map_err(|_| Error::CorruptData("invalid commit timestamp"))
        };
        let authored_at = date(next_field()?)?;
        let committed_at = date(next_field()?)?;
        let subject = next_field()?;
        commits.push(Commit {
            id,
            parents,
            authored_at,
            committed_at,
            author: metadata(name),
            email: metadata(email),
            subject: metadata(subject),
        });
    }
    Ok(commits)
}

fn finish_history(
    scope: Scope,
    head: Head,
    refs: Vec<Reference>,
    mut commits: Vec<Commit>,
    limit: HistoryLimit,
    shallow: &HashSet<ObjectId>,
) -> Result<History, Error> {
    let mut index = HashMap::with_capacity(commits.len());
    for (i, commit) in commits.iter().enumerate() {
        if index.insert(commit.id.clone(), i).is_some() {
            return Err(Error::CorruptData("duplicate commit in history"));
        }
    }
    for (i, commit) in commits.iter().enumerate() {
        if commit
            .parents
            .iter()
            .any(|parent| index.get(parent).is_some_and(|p| *p <= i))
        {
            return Err(Error::CorruptData("Git returned non-topological history"));
        }
    }
    let truncated = commits.len() > limit.get() as usize;
    if truncated {
        commits.truncate(limit.get() as usize);
        index.retain(|_, i| *i < commits.len());
    }
    let mut boundaries = Vec::new();
    for commit in &commits {
        if shallow.contains(&commit.id) && commit.parents.is_empty() {
            boundaries.push(Boundary {
                child: commit.id.clone(),
                target: None,
                reason: BoundaryReason::Shallow,
            });
        }
        let mut seen = HashSet::new();
        for parent in &commit.parents {
            if index.contains_key(parent) || !seen.insert(parent) {
                continue;
            }
            let reason = if shallow.contains(&commit.id) {
                BoundaryReason::Shallow
            } else if truncated {
                // Every parent reachable from this complete (non-shallow)
                // commit is in the selected walk; no other exclusions apply.
                BoundaryReason::Limit
            } else {
                BoundaryReason::Unavailable
            };
            boundaries.push(Boundary {
                child: commit.id.clone(),
                target: Some(parent.clone()),
                reason,
            });
        }
    }
    Ok(History {
        scope,
        head,
        refs,
        commits,
        index,
        boundaries,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_log_is_rejected() {
        let valid = "a".repeat(40);
        let line = format!(
            "{valid}\0\0Author\0a@example.invalid\02024-01-01T00:00:00Z\02024-01-01T07:00:00+07:00\0Subject\0"
        );
        let bytes = line.as_bytes();
        assert_eq!(parse_log(bytes, ObjectFormat::Sha1, 1).unwrap().len(), 1);
        assert!(parse_log(&bytes[..bytes.len() - 1], ObjectFormat::Sha1, 1).is_err());
        assert!(
            parse_log(
                line.replace("2024", "xxxx").as_bytes(),
                ObjectFormat::Sha1,
                1
            )
            .is_err()
        );
        assert!(parse_log(line.repeat(2).as_bytes(), ObjectFormat::Sha1, 1).is_err());
    }

    #[test]
    fn malformed_ref_and_batch_results_are_rejected() {
        let id = "a".repeat(40);
        let annotated = format!("refs/tags/tag\0{id}\0tag\0\0\n");
        assert!(parse_refs(annotated.as_bytes(), ObjectFormat::Sha1, |_| Ok(Vec::new())).is_err());
        assert!(
            parse_refs(
                b"not-four-fields\0\n",
                ObjectFormat::Sha1,
                |_| unreachable!()
            )
            .is_err()
        );
    }
}
