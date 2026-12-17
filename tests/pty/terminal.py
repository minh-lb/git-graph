"""Exercise the actual binary in a Unix PTY: python3 tests/pty/terminal.py BINARY."""
import codecs
import fcntl
import os
import pathlib
import pty
import re
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

binary = pathlib.Path(sys.argv[1]).resolve()
with tempfile.TemporaryDirectory() as temp:
    env = dict(os.environ, GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1")
    subprocess.run(["git", "init", "-q"], cwd=temp, env=env, check=True)
    subprocess.run(
        ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
         "commit", "--allow-empty", "--no-gpg-sign", "-qm", "Fixture history"],
        cwd=temp, env=env, check=True,
    )
    for key, expected in [(b"q", 0), (b"\x03", 130), (None, 130)]:
        master, slave = pty.openpty()
        process = None
        try:
            fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
            original = termios.tcgetattr(slave)
            process = subprocess.Popen(
                [binary, "--path", temp], env=env, stdin=slave, stdout=slave, stderr=slave
            )
            captured = bytearray()
            deadline = time.monotonic() + 10
            sent = False
            while time.monotonic() < deadline:
                ready, _, _ = select.select([master], [], [], 0.1)
                if ready:
                    captured.extend(os.read(master, 8192))
                if not sent and b"q:" in captured and b"quit" in captured:
                    if key is None:
                        process.send_signal(signal.SIGINT)
                    else:
                        os.write(master, key)
                    sent = True
                if process.poll() is not None and not ready:
                    break
            else:
                raise AssertionError(f"PTY did not finish: {captured!r}")
            assert sent and process.returncode == expected, (process.returncode, captured)
            for sequence in [
                b"\x1b[?1049h", b"\x1b[?1049l", b"\x1b[?25l", b"\x1b[?25h",
                b"\x1b[?1000h", b"\x1b[?1000l",
            ]:
                assert sequence in captured, (sequence, captured)
            assert termios.tcgetattr(slave) == original
            print(f"terminal cleanup: key={key!r}, status={expected} PASS")
        finally:
            if process is not None and process.poll() is None:
                process.kill()
                process.wait()
            os.close(master)
            os.close(slave)

    master, slave = pty.openpty()
    try:
        original = termios.tcgetattr(slave)
        failure = subprocess.run(
            [binary, "--plain", "--path", str(pathlib.Path(temp) / "absent")],
            env=env, stdin=slave, stdout=slave, stderr=subprocess.PIPE,
            timeout=10,
        )
        assert failure.returncode == 1 and failure.stderr, failure
        assert termios.tcgetattr(slave) == original
        assert not select.select([master], [], [], 0)[0]
        print("terminal untouched on startup error: PASS")
    finally:
        os.close(master)
        os.close(slave)

    # Fill a pipe with far more than its buffer, and deliberately never read it.
    # SIGINT must end plain output even if a write would otherwise block.
    fast_import = bytearray()
    for index in range(1500):
        message = ("Commit " + str(index) + " " + "x" * 375).encode()
        fast_import.extend(
            b"commit refs/heads/long\ncommitter Fixture <fixture@example.invalid> "
            b"1797480000 +0000\ndata " + str(len(message)).encode() + b"\n" + message + b"\n\n"
        )
    subprocess.run(
        ["git", "fast-import", "--quiet"], cwd=temp, env=env,
        input=fast_import, check=True,
    )
    for flags, no_color in [([], False), (["--no-color"], False), ([], True)]:
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        color_env = dict(env)
        color_env.pop("NO_COLOR", None)
        if no_color:
            color_env["NO_COLOR"] = "1"
        process = subprocess.Popen(
            [binary, "--ascii", "--path", temp, *flags], env=color_env,
            stdin=slave, stdout=slave, stderr=slave,
        )
        try:
            captured = bytearray()
            deadline = time.monotonic() + 5
            while b"Fixture" not in captured and time.monotonic() < deadline:
                if select.select([master], [], [], 0.1)[0]:
                    captured.extend(os.read(master, 8192))
            assert b"Fixture" in captured and b"*" in captured
            colored = re.search(rb"\x1b\[(?:3[1-6]|38;5;[1-6])(?:;[0-9]+)*m", captured) is not None
            assert colored == (not no_color and not flags), captured
            os.write(master, b"q")
            assert process.wait(timeout=5) == 0
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            os.close(master)
            os.close(slave)
    print("TUI ASCII graph and independent --no-color/NO_COLOR behavior: PASS")

    with subprocess.Popen(
        [binary, "--plain", "--branch", "long", "--limit", "1500", "--path", temp],
        env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    ) as process:
        try:
            assert select.select([process.stdout], [], [], 10)[0]
            process.send_signal(signal.SIGINT)
            assert process.wait(timeout=5) == 130
            print("interrupt while plain output has an undrained pipe: PASS")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()

    (pathlib.Path(temp) / "alpha.txt").write_text("Visible diff content\n")
    (pathlib.Path(temp) / "binary.dat").write_bytes(b"\0\xff")
    subprocess.run(["git", "add", "--", "alpha.txt", "binary.dat"], cwd=temp, env=env, check=True)
    subprocess.run(
        ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
         "commit", "--allow-empty", "--no-gpg-sign", "-qm", "Second history row",
         "-m", "Đây là nội dung Unicode.\x1b[31m"],
        cwd=temp, env=env, check=True,
    )
    subprocess.run(["git", "branch", "select-me", "HEAD^"], cwd=temp, env=env, check=True)
    subprocess.run(["git", "branch", "gone-now"], cwd=temp, env=env, check=True)
    master, slave = pty.openpty()
    def resize(rows, columns):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, columns, 0, 0))

    cells, cursor = {}, [0, 0]
    csi = re.compile(r"\x1b\[([0-?]*)([ -/]*)([@-~])")

    partial_csi = re.compile(r"\x1b(?:\[[0-?]*[ -/]*)?\Z")
    utf8 = codecs.getincrementaldecoder("utf-8")(errors="replace")
    trailing = [""]

    def apply_screen(data):
        # Ratatui emits incremental cursor moves, so a full status need
        # not occur contiguously in the raw bytes after a one-cell update.
        text = trailing[0] + utf8.decode(data)
        trailing[0] = ""
        offset = 0
        while offset < len(text):
            match = csi.match(text, offset)
            if match:
                params, intermediates, op = match.groups()
                if not intermediates and op in ("H", "f"):
                    row, column = (params.split(";") + ["1", "1"])[:2]
                    cursor[:] = [int(row or "1") - 1, int(column or "1") - 1]
                if op == "J" and params == "2":
                    cells.clear()
                offset = match.end()
            else:
                if text[offset] == "\x1b" and partial_csi.fullmatch(text, offset):
                    trailing[0] = text[offset:]
                    break
                ch = text[offset]
                if ch.isprintable():
                    cells[tuple(cursor)] = ch
                    cursor[1] += 1
                offset += 1

    def read_chunk(timeout):
        if not select.select([master], [], [], timeout)[0]:
            return b""
        data = os.read(master, 8192)
        # Exercise split escape sequences and UTF-8 even on a PTY that returns one big chunk.
        for i in range(0, len(data), 7):
            apply_screen(data[i:i + 7])
        return data

    def observe(*expected):
        captured = bytearray()
        deadline = time.monotonic() + 5
        while not all(needle in captured for needle in expected) and time.monotonic() < deadline:
            captured.extend(read_chunk(0.1))
        assert all(needle in captured for needle in expected), (expected, captured)

    def observe_marker(row):
        marker = re.compile(rb"\x1b\[" + str(row).encode() + rb";1H(?:\x1b\[[0-9;]*m)*>")
        captured = bytearray()
        deadline = time.monotonic() + 5
        while not marker.search(captured) and time.monotonic() < deadline:
            captured.extend(read_chunk(0.1))
        assert marker.search(captured), (row, captured)

    def observe_screen(expected):
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            screen = "\n".join("".join(cells.get((row, col), " ") for col in range(120)) for row in range(40))
            if expected in screen:
                return
            read_chunk(0.1)
        raise AssertionError((expected, screen))

    resize(40, 120)
    process = subprocess.Popen(
        [binary, "--path", temp], env=env, stdin=slave, stdout=slave, stderr=slave
    )
    try:
        observe_marker(2)
        observe_screen("Graph")
        observe_screen("Commit message")
        observe_screen("Author")
        observe_screen("Date")
        observe_screen("Hash")
        observe_screen("Selected commit")
        tip = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=temp).strip()
        os.write(master, b"\r")
        observe(tip, b"Unicode.")
        os.write(master, b"d")
        observe_screen("Base: first parent")
        observe_screen("A alpha.txt")
        os.write(master, b"\r")
        observe_screen("+Visible diff content")
        os.write(master, b"\t\x1b[B\r")
        observe_screen("Binary file changed.")
        os.write(master, b"q")
        observe_screen("Commit details")
        os.write(master, b"q")
        observe_marker(2)
        os.write(master, b"\r")
        observe(b"Unicode.")
        os.write(master, b"q")
        observe_marker(2)
        print("commit detail shows full object ID and Unicode body; q returns to graph: PASS")
        print("diff from detail shows first parent, text and binary patches and restores origin: PASS")
        os.write(master, b"b")
        observe(b"Enter: apply")
        subprocess.run(["git", "branch", "-D", "gone-now"], cwd=temp, env=env, check=True, stdout=subprocess.PIPE)
        os.write(master, b"gone-now\r")
        observe(b"failed;")
        os.write(master, b"b")
        observe(b"Enter: apply")
        os.write(master, b"select-me\r")
        observe(b"refs/heads/select-me")
        os.write(master, b"b")
        observe(b"Enter: apply")
        os.write(master, b"HEAD\r")
        observe(b"Second")
        print("branch picker filters, applies exact refs and returns to HEAD: PASS")
        os.write(master, b"?")
        observe_screen("git-graph help")
        os.write(master, b"q")
        observe_screen("Enter: detail")
        print("contextual help opens and q returns to graph: PASS")
        os.write(master, b"/")
        observe_screen("Query:")
        os.write(master, b"fixture\r")
        observe_screen("Search 1/2")
        os.write(master, b"n")
        observe_screen("Search 2/2")
        os.write(master, b"/")
        observe_screen("Query:")
        os.write(master, b"\x1b[Hqqq\r")
        observe_screen("Search 0/0")
        os.write(master, b"/")
        observe_screen("Query:")
        os.write(master, b"\x7f" * 12 + b"\r")
        observe_screen("Enter: detail")
        os.write(master, b"f")
        observe_screen("Author name/email")
        os.write(master, b"\t2026-02-30\t\t\r")
        observe_screen("calendar")
        os.write(master, b"\x1b")
        observe_screen("Enter: detail")
        os.write(master, b"f")
        observe_screen("Author name/email")
        os.write(master, b"missing-person\t\t\t\r")
        observe_screen("No filter matches in loaded history")
        os.write(master, b"f")
        observe_screen("Author name/email")
        os.write(master, b"\t\t\t\t\r")
        observe_screen("Enter: detail")
        print("literal search wraps, no match keeps app open, invalid date/clear filter: PASS")
        os.write(master, b"\x1b[H")
        observe_marker(2)
        os.write(master, b"\x1b[B")
        observe_marker(3)
        resize(15, 60)
        process.send_signal(signal.SIGWINCH)
        observe_marker(3)
        resize(10, 40)
        process.send_signal(signal.SIGWINCH)
        observe(b"small")
        resize(40, 120)
        process.send_signal(signal.SIGWINCH)
        observe_marker(3)
        os.write(master, b"\x1b[<0;1;2M")
        observe_marker(2)
        subprocess.run(
            ["git", "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
             "commit", "--allow-empty", "--no-gpg-sign", "-qm", "Reloaded history"],
            cwd=temp, env=env, check=True,
        )
        os.write(master, b"r")
        observe(b"Reloaded")
        # Retain the same selected commit, which moved down after the reload.
        resize(25, 80)
        process.send_signal(signal.SIGWINCH)
        observe_marker(3)
        git_dir = pathlib.Path(temp) / ".git"
        parked = pathlib.Path(temp) / "parked"
        git_dir.rename(parked)
        try:
            os.write(master, b"r")
            observe(b"failed;")
            os.write(master, b"\x1b[A")
            observe_marker(2)
        finally:
            parked.rename(git_dir)
        os.write(master, b"q")
        assert process.wait(timeout=5) == 0
        print("manual history reload and recovery on refresh failure: PASS")
        print("keyboard and mouse selection, 120x40 → 60x15 → 40x10 → 120x40: PASS")
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
        os.close(slave)

    master, slave = pty.openpty()
    resize(24, 80)
    process = subprocess.Popen(
        [binary, "--path", str(pathlib.Path(temp) / "absent")],
        env=env, stdin=slave, stdout=slave, stderr=slave
    )
    try:
        observe(b"failed:")
        os.write(master, b"q")
        observe(b"\x1b[?1049l")
        assert process.wait(timeout=5) == 1
        print("interactive startup error remains retryable and restores terminal on quit: PASS")
    finally:
        if process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
        os.close(slave)
