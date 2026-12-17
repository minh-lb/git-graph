//! Select original +/- rows and rebuild a patch from the current index side.
use std::{collections::BTreeSet, ops::Range};

use crate::error::Error;

struct Hunk {
    rows: Range<usize>,
    old: (usize, usize),
    new: (usize, usize),
}

pub(super) struct TextPatch<'a> {
    rows: Vec<&'a [u8]>,
    hunks: Vec<Hunk>,
}

fn span(raw: &[u8], sign: u8) -> Option<(usize, usize)> {
    if raw.first().copied()? != sign {
        return None;
    }
    let text = std::str::from_utf8(&raw[1..]).ok()?;
    let (start, length) = text.split_once(',').unwrap_or((text, "1"));
    Some((start.parse::<usize>().ok()?, length.parse::<usize>().ok()?))
}

pub(super) fn inspect(raw: &[u8]) -> Option<TextPatch<'_>> {
    let rows: Vec<_> = raw.split_inclusive(|b| *b == b'\n').collect();
    if rows.len() < 6
        || !rows[0].starts_with(b"diff --git ")
        || !(rows[1].starts_with(b"index ")
            && (rows[1].ends_with(b" 100644\n") || rows[1].ends_with(b" 100755\n")))
        || !rows[2].starts_with(b"--- a/") && !rows[2].starts_with(b"--- \"a/")
        || !rows[3].starts_with(b"+++ b/") && !rows[3].starts_with(b"+++ \"b/")
    {
        return None;
    }
    let mut hunks = Vec::new();
    let mut i = 4;
    while i < rows.len() {
        let mut fields = rows[i].split(|b| *b == b' ');
        if fields.next()? != b"@@" {
            return None;
        }
        let old = span(fields.next()?, b'-')?;
        let new = span(fields.next()?, b'+')?;
        if !fields.next()?.starts_with(b"@@") {
            return None;
        }
        i += 1;
        let start = i;
        let mut counts = (0, 0);
        while i < rows.len() && !rows[i].starts_with(b"@@ ") {
            match *rows[i].first()? {
                b' ' => {
                    counts.0 += 1;
                    counts.1 += 1;
                }
                b'-' => counts.0 += 1,
                b'+' => counts.1 += 1,
                // No-newline markers and non-text patches require staging
                // the whole path, rather than implying an unsafe text edit.
                _ => return None,
            }
            if !rows[i].ends_with(b"\n") {
                return None;
            }
            i += 1;
        }
        if counts != (old.1, new.1) || start == i {
            return None;
        }
        hunks.push(Hunk {
            rows: start..i,
            old,
            new,
        });
    }
    Some(TextPatch { rows, hunks })
}

pub(super) fn select(raw: &[u8], selection: &[usize], reverse: bool) -> Result<Vec<u8>, Error> {
    let input = inspect(raw).ok_or(Error::CorruptData(
        "this patch requires a full-file operation",
    ))?;
    let selected: BTreeSet<_> = selection.iter().copied().collect();
    if selected.is_empty()
        || selected.len() > 20_000
        || selected.iter().any(|line| {
            !input.hunks.iter().any(|h| h.rows.contains(line))
                || !matches!(input.rows[*line][0], b'+' | b'-')
        })
    {
        return Err(Error::CorruptData(
            "select only added or removed diff lines",
        ));
    }
    let mut output = Vec::new();
    output.extend_from_slice(input.rows[0]);
    // Both path headers reference the same tracked file (rename not enabled).
    output.extend_from_slice(input.rows[2]);
    output.extend_from_slice(input.rows[3]);

    let mut delta = 0i64;
    for hunk in input.hunks {
        if selected.range(hunk.rows.clone()).next().is_none() {
            continue;
        }
        let (source, source_count) = if reverse { hunk.new } else { hunk.old };
        let mut patch = Vec::new();
        let (mut old_count, mut new_count) = (0i64, 0i64);
        for i in hunk.rows {
            let line = input.rows[i];
            let marker = match (line[0], reverse) {
                (b'+', true) => b'-',
                (b'-', true) => b'+',
                _ => line[0],
            };
            let marker = match (marker, selected.contains(&i)) {
                (b'+', false) => continue,
                (b'-', false) => b' ',
                (other, _) => other,
            };
            old_count += i64::from(marker != b'+');
            new_count += i64::from(marker != b'-');
            patch.push(marker);
            patch.extend_from_slice(&line[1..]);
        }
        let source =
            i64::try_from(source).map_err(|_| Error::ResourceLimit("patch coordinates"))?;
        let target = source
            .checked_add(i64::from(source_count == 0))
            .and_then(|n| n.checked_add(delta))
            .and_then(|n| n.checked_sub(i64::from(new_count == 0)))
            .filter(|n| *n >= 0)
            .ok_or(Error::CorruptData("invalid selected patch coordinates"))?;
        delta += new_count - old_count;
        output.extend_from_slice(
            format!("@@ -{source},{old_count} +{target},{new_count} @@\n").as_bytes(),
        );
        output.extend_from_slice(&patch);
    }
    Ok(output)
}
