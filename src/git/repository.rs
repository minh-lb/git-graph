use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs::{self, File},
    io::{self, Read},
    os::unix::ffi::OsStringExt,
    path::{Path, PathBuf},
};

use rustix::fs::{Mode, OFlags, open};

use crate::{
    domain::{Head, ObjectFormat, ObjectId, RepoInfo},
    error::Error,
    git::process::{Cancellation, GitRunner, Operation, Output},
};

const PROBE_LIMIT: usize = 64 * 1024;
const MAX_ALTERNATE_BYTES: usize = 1024 * 1024;
const MAX_OBJECT_DIRS: usize = 256;
const MAX_PACK_ENTRIES: usize = 100_000;
const OFFLINE_UNCERTAIN: Error = Error::UnsupportedRepository(
    "could not establish that all object stores are local and complete",
);

pub fn discover(
    runner: &GitRunner,
    directory: &Path,
    cancellation: &Cancellation,
) -> Result<RepoInfo, Error> {
    if !directory.is_dir() {
        return Err(Error::InvalidRepository);
    }

    let query = |operation, args: &[&str]| {
        runner.run(directory, operation, args, b"", PROBE_LIMIT, cancellation)
    };
    let rev = |args: &[&str]| -> Result<Vec<u8>, Error> {
        Ok(query(Operation::RevParse, args)?
            .require_success(Operation::RevParse)?
            .stdout)
    };
    let where_git = query(Operation::RevParse, &["--absolute-git-dir"])?;
    if !where_git.status.success() {
        // Keep Git's ownership/configuration failures visible. They must not
        // appear to be an ordinary “not a repository” result.
        if where_git.stderr.starts_with(b"fatal: not a git repository") {
            return Err(Error::InvalidRepository);
        }
        where_git.require_success(Operation::RevParse)?;
        unreachable!("non-success checked above");
    }
    let git_dir = native_path(directory, &where_git.stdout)?;
    let common_dir = native_path(
        directory,
        &rev(&["--path-format=absolute", "--git-common-dir"])?,
    )?;
    let bare = parse_bool(&rev(&["--is-bare-repository"])?)?;
    let worktree = if bare {
        None
    } else {
        Some(native_path(directory, &rev(&["--show-toplevel"])?)?)
    };
    let object_format = match strip_lf(&rev(&["--show-object-format"])?)? {
        b"sha1" => ObjectFormat::Sha1,
        b"sha256" => ObjectFormat::Sha256,
        _ => return Err(Error::UnsupportedRepository("unsupported object format")),
    };
    let shallow = parse_bool(&rev(&["--is-shallow-repository"])?)?;

    let promisor = query(
        Operation::Config,
        &[
            "--null",
            "--get-regexp",
            r"^(extensions\.partialclone|remote\..*\.promisor)$",
        ],
    )?;
    check_promisor_config(promisor)?;
    let objects = native_path(
        directory,
        &rev(&["--path-format=absolute", "--git-path", "objects"])?,
    )?;
    check_object_stores(objects, cancellation)?;

    // Resolve objects only after checking the offline preconditions.
    let symbolic = query(Operation::SymbolicRef, &["-q", "HEAD"])?;
    let branch = match symbolic.status.code() {
        Some(0) => {
            let value = strip_lf(&symbolic.stdout)?;
            if !value.starts_with(b"refs/heads/") {
                return Err(Error::UnsupportedRepository(
                    "HEAD does not refer to a local branch",
                ));
            }
            Some(OsString::from_vec(value.to_vec()))
        }
        Some(1) if symbolic.stdout.is_empty() && symbolic.stderr.is_empty() => None,
        _ => {
            symbolic.require_success(Operation::SymbolicRef)?;
            return Err(Error::CorruptData("invalid symbolic HEAD output"));
        }
    };
    let tip = query(
        Operation::RevParse,
        &["--verify", "--end-of-options", "HEAD^{commit}"],
    )?;
    let head = match (tip.status.success(), branch) {
        (true, Some(branch)) => Head::Symbolic {
            branch: branch.to_string_lossy().into_owned(),
            tip: parse_id(&tip.stdout, object_format)?,
        },
        (true, None) => Head::Detached(parse_id(&tip.stdout, object_format)?),
        (false, Some(branch)) => {
            // 0: exists, 1/other: lookup error, 2: truly missing. In particular,
            // a broken loose ref must not be mistaken for an unborn branch.
            let exists = runner.run(
                directory,
                Operation::ShowRef,
                [OsStr::new("--exists"), branch.as_os_str()],
                b"",
                PROBE_LIMIT,
                cancellation,
            )?;
            if exists.status.code() != Some(2) || tip.status.code() != Some(128) {
                tip.require_success(Operation::RevParse)?;
                return Err(Error::CorruptData("failed to resolve HEAD"));
            }
            Head::Unborn {
                branch: branch.to_string_lossy().into_owned(),
            }
        }
        (false, None) => {
            tip.require_success(Operation::RevParse)?;
            return Err(Error::CorruptData("failed to resolve detached HEAD"));
        }
    };

    Ok(RepoInfo {
        git_dir,
        common_dir,
        worktree,
        object_format,
        shallow,
        head,
    })
}

fn strip_lf(bytes: &[u8]) -> Result<&[u8], Error> {
    bytes
        .strip_suffix(b"\n")
        .filter(|value| !value.contains(&0))
        .ok_or(Error::CorruptData(
            "missing Git record terminator or embedded NUL",
        ))
}

fn native_path(directory: &Path, bytes: &[u8]) -> Result<PathBuf, Error> {
    let bytes = strip_lf(bytes)?;
    if bytes.is_empty() {
        return Err(Error::CorruptData("missing Git path"));
    }
    let path = PathBuf::from(OsString::from_vec(bytes.to_vec()));
    Ok(directory.join(path).canonicalize()?)
}

fn parse_bool(bytes: &[u8]) -> Result<bool, Error> {
    match strip_lf(bytes)? {
        b"true" => Ok(true),
        b"false" => Ok(false),
        _ => Err(Error::CorruptData("invalid Git boolean")),
    }
}

fn parse_id(bytes: &[u8], format: ObjectFormat) -> Result<ObjectId, Error> {
    let text = std::str::from_utf8(strip_lf(bytes)?)
        .map_err(|_| Error::CorruptData("non-UTF-8 object ID"))?;
    ObjectId::parse(text, format)
}

fn check_promisor_config(output: Output) -> Result<(), Error> {
    if output.status.code() == Some(1) && output.stdout.is_empty() && output.stderr.is_empty() {
        return Ok(());
    }
    let output = output.require_success(Operation::Config)?;
    let records = output.stdout.strip_suffix(&[0]).ok_or(OFFLINE_UNCERTAIN)?;
    for record in records.split(|b| *b == 0) {
        let mut fields = record.splitn(2, |byte| *byte == b'\n');
        let key = fields.next().ok_or(OFFLINE_UNCERTAIN)?;
        if key == b"extensions.partialclone" {
            return Err(Error::UnsupportedRepository(
                "partial clone is not supported",
            ));
        }
        if !key.starts_with(b"remote.") || !key.ends_with(b".promisor") {
            return Err(OFFLINE_UNCERTAIN);
        }
        let value = fields.next();
        // Non-boolean values cannot establish offline operation. Git also
        // accepts numeric booleans; rejecting unusual forms is fail-closed.
        if !value.is_some_and(|v| {
            [b"false".as_slice(), b"no", b"off", b"0", b""]
                .iter()
                .any(|known| v.eq_ignore_ascii_case(known))
        }) {
            return Err(Error::UnsupportedRepository(
                "promisor remote is not supported",
            ));
        }
    }
    Ok(())
}

fn check_object_stores(objects: PathBuf, cancellation: &Cancellation) -> Result<(), Error> {
    let mut seen = HashSet::new();
    let mut remaining = vec![objects];
    while let Some(objects) = remaining.pop() {
        if cancellation.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let objects = objects.canonicalize().map_err(|_| OFFLINE_UNCERTAIN)?;
        if !objects.is_dir() {
            return Err(OFFLINE_UNCERTAIN);
        }
        if !seen.insert(objects.clone()) {
            continue;
        }
        if seen.len() > MAX_OBJECT_DIRS {
            return Err(Error::ResourceLimit("alternate Git object stores"));
        }
        match fs::read_dir(objects.join("pack")) {
            Ok(entries) => {
                for (index, entry) in entries.enumerate() {
                    if cancellation.is_cancelled() {
                        return Err(Error::Cancelled);
                    }
                    if index >= MAX_PACK_ENTRIES {
                        return Err(Error::ResourceLimit("Git pack directory entries"));
                    }
                    let entry = entry.map_err(|_| OFFLINE_UNCERTAIN)?;
                    if entry.path().extension() == Some(OsStr::new("promisor")) {
                        return Err(Error::UnsupportedRepository(
                            "promisor pack is not supported",
                        ));
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(OFFLINE_UNCERTAIN),
        }
        let Some(file) = alternates_file(&objects)? else {
            continue;
        };
        let mut contents = Vec::new();
        file.take((MAX_ALTERNATE_BYTES + 1) as u64)
            .read_to_end(&mut contents)
            .map_err(|_| OFFLINE_UNCERTAIN)?;
        if contents.len() > MAX_ALTERNATE_BYTES {
            return Err(Error::ResourceLimit("Git alternates file"));
        }
        for entry in contents.split(|byte| *byte == b'\n') {
            if entry.is_empty() || entry.starts_with(b"#") {
                continue;
            }
            let path = alternate_path(entry)?;
            if remaining.len() >= MAX_OBJECT_DIRS {
                return Err(Error::ResourceLimit("pending alternate Git object stores"));
            }
            remaining.push(objects.join(path));
        }
    }
    Ok(())
}

fn alternates_file(objects: &Path) -> Result<Option<File>, Error> {
    match open(
        objects.join("info/alternates"),
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => {
            let file = File::from(fd);
            if !file.metadata().map_err(|_| OFFLINE_UNCERTAIN)?.is_file() {
                return Err(OFFLINE_UNCERTAIN);
            }
            Ok(Some(file))
        }
        Err(rustix::io::Errno::NOENT) => Ok(None),
        Err(_) => Err(OFFLINE_UNCERTAIN),
    }
}

fn alternate_path(entry: &[u8]) -> Result<PathBuf, Error> {
    let bytes = if entry.starts_with(b"\"") {
        let mut input = entry
            .strip_prefix(b"\"")
            .and_then(|s| s.strip_suffix(b"\""))
            .ok_or(OFFLINE_UNCERTAIN)?
            .iter()
            .copied();
        let mut bytes = Vec::new();
        while let Some(b) = input.next() {
            bytes.push(match b {
                b'"' => return Err(OFFLINE_UNCERTAIN),
                b'\\' => match input.next().ok_or(OFFLINE_UNCERTAIN)? {
                    b'a' => 7,
                    b'b' => 8,
                    b't' => b'\t',
                    b'n' => b'\n',
                    b'v' => 11,
                    b'f' => 12,
                    b'r' => b'\r',
                    value @ (b'"' | b'\\') => value,
                    first @ b'0'..=b'3' => {
                        let digit = |value| match value {
                            Some(b @ b'0'..=b'7') => Ok(b - b'0'),
                            _ => Err(OFFLINE_UNCERTAIN),
                        };
                        (first - b'0') * 64 + digit(input.next())? * 8 + digit(input.next())?
                    }
                    _ => return Err(OFFLINE_UNCERTAIN),
                },
                value => value,
            });
        }
        bytes
    } else {
        entry.to_vec()
    };
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(OFFLINE_UNCERTAIN);
    }
    Ok(PathBuf::from(OsString::from_vec(bytes)))
}
