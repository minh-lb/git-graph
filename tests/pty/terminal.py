"""Exercise the actual binary in a Unix PTY: python3 tests/pty/terminal.py BINARY."""
import fcntl
import os
import pathlib
import pty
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
            for sequence in [b"\x1b[?1049h", b"\x1b[?1049l", b"\x1b[?25l", b"\x1b[?25h"]:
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
            [binary, "--path", str(pathlib.Path(temp) / "absent")],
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
