//! Commit an isolated, checked index with normal Git hooks. A Git ref
//! transaction guard ensures a hook cannot silently expand the chosen tree.
use std::{
    ffi::{OsStr, OsString},
    fs,
    os::unix::{ffi::OsStringExt, fs::PermissionsExt},
};

use super::*;

const DISPATCH: &str = r#"#!/bin/sh
name=${0##*/}
original=$GIT_GRAPH_ORIGINAL_HOOKS/$name
if [ "$name" = reference-transaction ] && [ "$1" = prepared ]; then
    input=$(mktemp "$GIT_GRAPH_HOOK_SCRATCH/ref.XXXXXX") || exit 1
    trap 'rm -f "$input"' EXIT
    cat > "$input" || exit 1
    candidate=
    while read -r old new ref; do
        if [ "$ref" = HEAD ] || [ "$ref" = "$GIT_GRAPH_EXPECTED_REF" ]; then
            current=$("$GIT_GRAPH_GIT" symbolic-ref --quiet HEAD) || current=HEAD
            if [ "$current" != "$GIT_GRAPH_EXPECTED_REF" ]; then
                printf '%s\n' 'Git Graph refused a commit because the checked-out branch changed.' >&2
                exit 1
            fi
            tree=$("$GIT_GRAPH_GIT" rev-parse --verify "$new^{tree}" 2>/dev/null) || exit 1
            if [ "$tree" != "$GIT_GRAPH_EXPECTED_TREE" ] || [ "$old" != "$GIT_GRAPH_EXPECTED_OLD" ]; then
                printf '%s\n' 'Git Graph refused a commit because a hook changed the staged tree or HEAD moved.' >&2
                exit 1
            fi
            candidate=$new
        fi
    done < "$input"
    if [ -x "$original" ]; then
        "$original" "$@" < "$input" || exit $?
    fi
    if [ -n "$candidate" ]; then
        printf '%s\n' "$candidate" > "$GIT_GRAPH_HOOK_SCRATCH/candidate" || exit 1
    fi
    exit 0
fi
if [ "$name" = reference-transaction ] && [ "$1" = committed ]; then
    if [ -f "$GIT_GRAPH_HOOK_SCRATCH/candidate" ]; then
        mv "$GIT_GRAPH_HOOK_SCRATCH/candidate" "$GIT_GRAPH_HOOK_SCRATCH/committed"
    fi
fi
if [ -x "$original" ]; then exec "$original" "$@"; fi
exit 0
"#;

pub(super) fn run(state: &WorkingTree, runner: &GitRunner, message: &str) -> Result<String, Error> {
    if message.trim().is_empty() || message.len() > 64 * 1024 || message.contains('\0') {
        return Err(Error::CorruptData(
            "enter a nonempty commit message under 64 KiB",
        ));
    }
    if !state.view.can_commit || in_operation(&state.git_dir) {
        return Err(Error::CorruptData(
            "no staged commit is available, or another Git operation is in progress",
        ));
    }
    let _lock = IndexLock::acquire(&state.git_dir)?;
    state.check(runner)?;
    let temporary = Scratch::new(&state.git_dir)?;
    let index = temporary.0.join("index");
    fs::write(&index, state.index.as_deref().ok_or(CHANGED)?)?;
    let tree = git(
        runner,
        &state.root,
        WorkingCommand::WriteTree,
        &[],
        b"",
        Some(&index),
    )?;
    let tree = oid(&tree.stdout, state.object_format)?;
    let hooks = runner
        .run(
            &state.root,
            Operation::RevParse,
            ["--path-format=absolute", "--git-path", "hooks"],
            b"",
            64 * 1024,
            &Cancellation::default(),
        )?
        .require_success(Operation::RevParse)?;
    let original_hooks = PathBuf::from(OsString::from_vec(
        hooks
            .stdout
            .strip_suffix(b"\n")
            .ok_or(Error::CorruptData("malformed Git hooks path"))?
            .to_vec(),
    ));
    if !original_hooks.is_absolute() {
        return Err(Error::CorruptData(
            "Git did not resolve an absolute hooks path",
        ));
    }
    let hook_dir = temporary.0.join("hooks");
    fs::create_dir(&hook_dir)?;
    for name in [
        "pre-commit",
        "prepare-commit-msg",
        "commit-msg",
        "post-commit",
        "post-index-change",
        "reference-transaction",
    ] {
        if name != "reference-transaction" && !original_hooks.join(name).is_file() {
            continue;
        }
        let path = hook_dir.join(name);
        fs::write(&path, DISPATCH)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
    }
    let configured_hooks = OsString::from_vec(
        [
            b"core.hooksPath=".as_slice(),
            hook_dir.as_os_str().as_bytes(),
        ]
        .concat(),
    );
    let args = [
        OsStr::new("--quiet"),
        OsStr::new("-F"),
        OsStr::new("-"),
        OsStr::new("--cleanup=verbatim"),
    ];
    let ref_name = match &state.head {
        Head::Symbolic { branch, .. } | Head::Unborn { branch } => branch.as_str(),
        Head::Detached(_) => "HEAD",
    };
    let zero = "0".repeat(state.object_format.hex_len());
    let previous = match &state.head {
        Head::Symbolic { tip, .. } | Head::Detached(tip) => tip.as_str(),
        Head::Unborn { .. } => &zero,
    };
    state.check(runner)?;
    validate_filters(runner, &state.root)?;
    let output = runner.run_commit(
        &state.root,
        &configured_hooks,
        &args,
        message.as_bytes(),
        &index,
        [
            ("GIT_GRAPH_ORIGINAL_HOOKS", original_hooks.as_os_str()),
            ("GIT_GRAPH_HOOK_SCRATCH", temporary.0.as_os_str()),
            ("GIT_GRAPH_EXPECTED_REF", OsStr::new(ref_name)),
            ("GIT_GRAPH_EXPECTED_TREE", OsStr::new(tree.as_str())),
            ("GIT_GRAPH_EXPECTED_OLD", OsStr::new(previous)),
        ],
    );
    // The original index already contains exactly the new tree. Leaving it
    // untouched preserves unrelated unstaged changes and index metadata.
    if let Ok(receipt) = fs::read(temporary.0.join("committed")) {
        return Ok(oid(&receipt, state.object_format)?.to_string());
    }
    require(output?, WorkingCommand::Commit)?;
    Err(Error::CorruptData(
        "Git commit completed without an exact commit receipt; check HEAD before retrying",
    ))
}

fn oid(text: &[u8], format: ObjectFormat) -> Result<ObjectId, Error> {
    let text =
        std::str::from_utf8(text).map_err(|_| Error::CorruptData("malformed Git object ID"))?;
    ObjectId::parse(text.trim_end(), format)
}
