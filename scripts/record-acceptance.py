#!/usr/bin/env python3
"""Record the real CLI on a synthetic Git merge/rename fixture (asciinema v2)."""
import argparse
import fcntl
import json
import os
import pathlib
import pty
import re
import select
import struct
import subprocess
import tempfile
import termios
import time

cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument("binary", type=lambda path: pathlib.Path(path).resolve())
cli.add_argument("output", type=pathlib.Path)
cli.add_argument("--color", action="store_true", help="Record the color theme")
cli.add_argument("--width", type=int, default=110)
cli.add_argument("--height", type=int, default=24)
opts = cli.parse_args()

env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
env.update(
    GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1",
    GIT_AUTHOR_DATE="2026-01-01T07:00:00+07:00",
    GIT_COMMITTER_DATE="2026-01-01T07:00:00+07:00",
)
if not (60 <= opts.width <= 300 and 15 <= opts.height <= 80):
    cli.error("recording requires 60–300 columns and 15–80 rows")

if opts.color:
    env.pop("NO_COLOR", None)
else:
    env["NO_COLOR"] = "1"

with tempfile.TemporaryDirectory() as temp:
    repo = pathlib.Path(temp) / "demo-history"
    repo.mkdir()

    def git(*args):
        return subprocess.run(
            ["git", "-c", "user.name=Demo Maintainer", "-c", "user.email=demo@example.invalid",
             "-c", "commit.gpgsign=false", *args],
            cwd=repo, env=env, check=True, stdout=subprocess.PIPE,
        ).stdout

    git("init", "-q", "-b", "main")
    (repo / "notes.txt").write_text("Synthetic acceptance data\n")
    git("add", "notes.txt")
    git("commit", "-qm", "Initial history")
    git("checkout", "-qb", "feature")
    git("mv", "--", "notes.txt", "Ghi chú.txt")
    git("commit", "-qm", "Rename notes", "--author", "Feature Author <feature-author@example.invalid>")
    git("checkout", "-q", "main")
    (repo / "main.txt").write_text("Main branch only\n")
    git("add", "main.txt")
    git("commit", "-qm", "Extend main")
    git("merge", "-q", "--no-ff", "-m", "Merge feature branch", "feature")
    git("tag", "demo-merge")
    assert git("rev-list", "--all", "--count").strip() == b"4"
    assert git("diff", "--name-status", "-z", "-M", "HEAD^1", "HEAD", "--") == "R100\0notes.txt\0Ghi chú.txt\0".encode()
    assert git("diff", "--name-only", "HEAD^2", "HEAD", "--").strip() == b"main.txt"
    merge_id = git("rev-parse", "HEAD").decode().strip()

    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", opts.height, opts.width, 0, 0))
    start = time.monotonic()
    cells, cursor, events = {}, [0, 0], []
    raw = bytearray()
    escape = re.compile(r"\x1b\[([0-?]*)([ -/]*)([@-~])")
    process = subprocess.Popen([opts.binary, "--path", repo], stdin=slave, stdout=slave, stderr=slave, env=env)

    def screen(data):
        text = data.decode("utf-8", errors="replace")
        index = 0
        while index < len(text):
            match = escape.match(text, index)
            if match:
                params, intermediates, op = match.groups()
                if not intermediates and op in ("H", "f"):
                    row, column = (params.split(";") + ["1", "1"])[:2]
                    cursor[:] = [int(row or "1") - 1, int(column or "1") - 1]
                if op == "J" and params == "2":
                    cells.clear()
                index = match.end()
            else:
                ch = text[index]
                if ch.isprintable():
                    cells[tuple(cursor)] = ch
                    cursor[1] += 1
                index += 1

    def read():
        if select.select([master], [], [], 0.05)[0]:
            data = os.read(master, 65_536)
            raw.extend(data)
            events.append([round(time.monotonic() - start, 3), "o", data.decode("utf-8", errors="replace")])
            screen(data)

    def observe(*needles):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            rendered = "\n".join("".join(cells.get((row, col), " ") for col in range(opts.width)) for row in range(opts.height))
            if all(needle in rendered for needle in needles):
                return
            read()
        raise AssertionError((needles, rendered))

    def key(value, pause=1.3):
        time.sleep(pause)
        os.write(master, value)

    try:
        observe("Merge feature branch", "4 commits")
        key(b"\r")
        observe(merge_id, "Parent 1:", "Parent 2:")
        key(b"d")
        observe("Base: first parent", "R100", "Ghi chú.txt")
        key(b"\r")
        observe("rename from notes.txt", "rename to")
        key(b"q")
        observe("Commit details")
        key(b"q", 0.5)
        observe("4 commits")
        key(b"/feature-author\r", 0.5)
        observe("Search 1/1", "Rename notes")
        key(b"b")
        observe("Enter: apply")
        key(b"feature\r")
        observe("refs/heads/feature", "2 commits")
        key(b"q")
        assert process.wait(timeout=5) == 0
        while select.select([master], [], [], 0)[0]:
            read()
        assert b"\x1b[?1049l" in raw
        header = dict(version=2, width=opts.width, height=opts.height, title="git-graph 0.1.0 acceptance")
        opts.output.write_text("\n".join(json.dumps(row, ensure_ascii=False) for row in [header, *events]) + "\n")
        print("PASS: four commits, ordered merge parents, first-parent Unicode rename, search, scope, terminal restore")
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
        os.close(slave)
