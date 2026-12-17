#!/usr/bin/env python3
"""Smoke-test the Git framing used by git-graph's adapter contracts."""
import os
import subprocess
import tempfile
from pathlib import Path


def run():
    with tempfile.TemporaryDirectory(prefix="git-graph-compat-") as root:
        env = {
            "PATH": os.environ.get("PATH", os.defpath),
            "HOME": root,
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": os.devnull,
            "GIT_TERMINAL_PROMPT": "0",
            "GIT_AUTHOR_DATE": "2024-01-01T07:00:00+07:00",
            "GIT_COMMITTER_DATE": "2024-01-01T07:00:00+07:00",
            "LC_ALL": "C",
        }
        executable = os.environ.get("GIT_GRAPH_COMPAT_GIT", "git")

        def git(*args, stdin=None, cwd=root):
            return subprocess.run(
                [executable, *args], cwd=cwd, env=env, input=stdin,
                check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                timeout=15,
            ).stdout

        print(git("--version").decode().strip(), flush=True)
        for algorithm, width in (("sha1", 40), ("sha256", 64)):
            worktree = Path(root) / algorithm
            worktree.mkdir()

            def repo(*args, stdin=None):
                return git(*args, stdin=stdin, cwd=worktree)

            repo("init", "--initial-branch=main", f"--object-format={algorithm}")
            assert repo("rev-parse", "--show-object-format").strip() == algorithm.encode()
            assert repo("rev-parse", "--is-shallow-repository").strip() == b"false"
            repo("config", "user.name", "Graph Fixture")
            repo("config", "user.email", "graph@example.invalid")
            repo("commit", "--allow-empty", "-m", "First")
            first = repo("rev-parse", "HEAD").strip()
            repo("commit", "--allow-empty", "-m", "Second")
            second = repo("rev-parse", "HEAD").strip()
            repo("tag", "-a", "demo", "-m", "Fixture tag", first.decode())
            assert len(first) == len(second) == width
            assert repo("rev-parse", "refs/tags/demo^{commit}").strip() == first

            refs = repo(
                "for-each-ref",
                "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)%00",
                "refs/heads", "refs/remotes", "refs/tags",
            ).splitlines()
            assert refs[0].split(b"\0") == [b"refs/heads/main", second, b"commit", b"", b""]
            assert refs[1].split(b"\0")[0] == b"refs/tags/demo"
            assert refs[1].split(b"\0")[2:] == [b"tag", b"", b""]

            fields = repo(
                "log", "--stdin", "--max-count=2", "--topo-order", "--no-decorate",
                "--no-color", "--no-show-signature", "-z",
                "--format=tformat:%H%x00%P%x00%an%x00%ae%x00%aI%x00%cI%x00%s",
                "--", stdin=second + b"\n",
            ).split(b"\0")
            date = b"2024-01-01T07:00:00+07:00"
            actor = [b"Graph Fixture", b"graph@example.invalid", date, date]
            assert fields == [second, first, *actor, b"Second", first, b"", *actor, b"First", b""]
            print(f"{algorithm}: rev-parse, refs, tag peeling and NUL log passed")


if __name__ == "__main__":
    run()
