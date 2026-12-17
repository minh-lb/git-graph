#!/usr/bin/env python3
"""Run TC-32 on Linux; use a release binary from the exact supplied source SHA."""
import argparse
import fcntl
import hashlib
import json
import math
import os
import pathlib
import platform
import pty
import re
import select
import statistics
import struct
import subprocess
import tempfile
import termios
import time


def git(path, *args, **kwargs):
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1")
    return subprocess.run(["git", *args], cwd=path, env=env, check=True, **kwargs)


def fixture(path, count, shape):
    path.mkdir()
    git(path, "init", "-q", "-b", "main")
    data = bytearray()
    main = side = None
    pending = []
    for index in range(1, count + 1):
        message = f"commit {index}".encode()
        branch = "main"
        from_mark = main
        merge_marks = []
        if shape == "merge-heavy":
            if index % 3 == 2 and index != count:
                branch = "side"
            elif index % 3 == 0 and side:
                merge_marks = [side]
                side = None
        elif shape == "wide":
            if index < count:
                branch = f"root-{index}"
                from_mark = None
                pending.append(index)
            else:
                from_mark, *merge_marks = pending
        data.extend(f"commit refs/heads/{branch}\nmark :{index}\n".encode())
        data.extend(b"committer Fixture <bench@example.invalid> 1797480000 +0000\n")
        data.extend(f"data {len(message)}\n".encode() + message + b"\n")
        if from_mark is not None:
            data.extend(f"from :{from_mark}\n".encode())
        for mark in merge_marks:
            data.extend(f"merge :{mark}\n".encode())
        data.extend(b"\n")
        if branch == "main":
            main = index
        elif branch == "side":
            side = index
    git(path, "fast-import", "--quiet", input=data)
    actual = git(path, "rev-list", "--all", "--count", capture_output=True).stdout
    if int(actual) != count:
        raise RuntimeError(f"{shape} fixture has {actual!r}, expected {count}")


def args_for(binary, repo, count):
    return [binary, "--ascii", "--no-color", "--all", "--limit", str(count), "--path", repo]


def plain(binary, repo, count, scratch):
    with tempfile.TemporaryFile(dir=scratch) as out, tempfile.TemporaryFile(dir=scratch) as err:
        start = time.perf_counter()
        process = subprocess.Popen(
            [*args_for(binary, repo, count), "--plain"], stdout=out, stderr=err
        )
        while True:
            pid, status, usage = os.wait4(process.pid, os.WNOHANG)
            if pid:
                process.returncode = os.waitstatus_to_exitcode(status)
                break
            if time.perf_counter() - start > 60:
                process.kill()
                process.wait()
                raise RuntimeError("plain benchmark timed out")
            time.sleep(0.001)
        elapsed = (time.perf_counter() - start) * 1000
        if process.returncode != 0:
            err.seek(0)
            raise RuntimeError(f"plain benchmark failed: {err.read()!r}")
        out.seek(0)
        if sum(line.startswith(b"*") or b"* " in line for line in out) != count:
            raise RuntimeError(f"plain output did not render {count} commits")
        return elapsed, usage.ru_maxrss


def terminal(binary, repo, count, keys=0):
    master, slave = pty.openpty()
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
    process = None
    pending = bytearray()

    def wait_for(marker):
        deadline = time.monotonic() + 15
        while True:
            match = marker.search(pending)
            if match is not None:
                del pending[:match.end()]
                return
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
                raise RuntimeError(f"terminal did not emit {marker!r}")

            data = os.read(master, 64 * 1024)
            if not data:
                raise RuntimeError("PTY closed before a completed frame")
            pending.extend(data)

    try:
        start = time.perf_counter()
        process = subprocess.Popen(
            args_for(binary, repo, count), stdin=slave, stdout=slave, stderr=slave
        )
        select_marker = lambda row: re.compile(rb"\x1b\[" + str(row).encode() + rb";1H(?:\x1b\[[0-9;]*m)*>")
        wait_for(select_marker(2))
        wait_for(re.compile(re.escape(b"\x1b[?25l")))
        elapsed = (time.perf_counter() - start) * 1000
        navigation = []
        for index in range(keys):
            down = index % 2 == 0
            pending.clear()
            start = time.perf_counter()
            os.write(master, b"\x1b[B" if down else b"\x1b[A")
            wait_for(select_marker(3 if down else 2))
            navigation.append((time.perf_counter() - start) * 1000)
        rss = pathlib.Path(f"/proc/{process.pid}/status").read_text().splitlines()
        peak = int(next(line.split()[1] for line in rss if line.startswith("VmHWM:")))
        os.write(master, b"q")
        if process.wait(timeout=5) != 0:
            raise RuntimeError("interactive benchmark did not exit successfully")
        return elapsed, peak, navigation
    finally:
        if process is not None and process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
        os.close(slave)


def samples(values):
    sorted_values = sorted(values)
    return {
        "count": len(values), "p50_ms": round(statistics.median(values), 3),
        "p95_ms": round(sorted_values[math.ceil(len(values) * 0.95) - 1], 3),
        "samples_ms": [round(x, 3) for x in values],
    }


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("binary", type=lambda path: pathlib.Path(path).resolve())
    cli.add_argument("--source-sha", required=True)
    cli.add_argument("--output", type=pathlib.Path, required=True)
    cli.add_argument("--quick", action="store_true", help="One small fixture and reduced samples; not acceptance evidence")
    config = cli.parse_args()
    if platform.system() != "Linux":
        cli.error("this measurement protocol requires Linux /proc and wait4")
    binary = config.binary
    result = {
        "source": config.source_sha, "binary_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "os": platform.platform(), "architecture": platform.machine(),
        "cpu": next((line.split(":", 1)[1].strip() for line in pathlib.Path("/proc/cpuinfo").read_text().splitlines()
                     if line.startswith("model name")), platform.processor()),
        "memory": pathlib.Path("/proc/meminfo").read_text().splitlines()[0],
        "git": subprocess.check_output(["git", "--version"], text=True).strip(),
        "rust": subprocess.check_output(["rustc", "--version"], text=True).strip(),
        "cache": "warm; no cold-cache claim", "quick": config.quick,
    }
    with tempfile.TemporaryDirectory(prefix="git-graph-bench-") as temp:
        root = pathlib.Path(temp)
        small = root / "linear"
        count = 500 if not config.quick else 20
        fixture(small, count, "linear")
        warmups = 5 if not config.quick else 1
        repetitions = 30 if not config.quick else 2
        for mode in ("plain", "tui"):
            run = (lambda: plain(binary, small, count, root)) if mode == "plain" else (lambda: terminal(binary, small, count))
            for _ in range(warmups):
                run()
            runs = [run() for _ in range(repetitions)]
            result[f"startup_{mode}"] = samples([r[0] for r in runs])
            result[f"startup_{mode}"]["peak_rss_kib"] = max(r[1] for r in runs)
        result["large_plain"] = []
        if not config.quick:
            for size, shape in [(10_000, "linear"), (10_000, "merge-heavy"),
                                (100_000, "linear"), (100_000, "merge-heavy"), (257, "wide")]:
                path = root / f"{shape}-{size}"
                fixture(path, size, shape)
                elapsed, rss = plain(binary, path, size, root)
                result["large_plain"].append(dict(shape=shape, commits=size, ms=round(elapsed, 3), peak_rss_kib=rss))
                if size == 10_000 and shape == "linear":
                    *_, events = terminal(binary, path, size, 100)
                    result["navigation"] = samples(events)
            outside = root / "wide-over-limit"
            fixture(outside, 258, "wide")
            rejected = subprocess.run([*args_for(binary, outside, 258), "--plain"], capture_output=True, timeout=15)
            if rejected.returncode != 1 or b"256 Git graph lanes" not in rejected.stderr:
                raise RuntimeError(f"wide guard did not report expected limit: {rejected.stderr!r}")
            result["over_limit"] = "258 commits: explicit lane-limit error"
    config.output.write_text(json.dumps(result, indent=2) + "\n")


if __name__ == "__main__":
    main()
