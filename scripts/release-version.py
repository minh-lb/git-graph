#!/usr/bin/env python3
"""Validate the tag against the native app and shared Rust core manifests."""
import re
import sys
import tomllib
from pathlib import Path

if len(sys.argv) != 3:
    sys.exit('Usage: release-version.py vMAJOR.MINOR.PATCH REPOSITORY_ROOT')
tag, root = sys.argv[1], Path(sys.argv[2])
if not re.fullmatch(r'v(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)\.(?:0|[1-9][0-9]*)', tag):
    sys.exit(f'Expected a vMAJOR.MINOR.PATCH tag; got {tag!r}')
for relative in ('Cargo.toml', 'desktop-gpui/Cargo.toml'):
    version = tomllib.loads((root / relative).read_text())['package']['version']
    if tag != f'v{version}':
        sys.exit(f'{tag} does not match {relative} ({version})')
print(tag)
