"""Compare warm recent-repo open through a visibly painted top commit on X11."""

import argparse
import json
import math
import os
from pathlib import Path
import statistics
import subprocess as sp
import tempfile
import time

from PIL import ImageGrab, ImageOps

SCREEN = (1600, 880)
MARKER = "Wide History Ready"
NAME = "benchmark-repo"
FINDER = Path(__file__).with_name("gpui-smoke-find.py")


def git(repo, *args, **kwargs):
    return sp.check_output(["git", "-C", repo, *args], **kwargs)


def fixture(repo):
    repo.mkdir()
    git(repo, "init", "-qb", "main")
    records = []

    def commit(branch, mark, message, parent=None, merges=()):
        records.append(
            f"commit refs/heads/{branch}\nmark :{mark}\n"
            f"committer Fixture <fixture@example.invalid> {1700000000 + mark} +0000\n"
            f"data {len(message)}\n{message}\n"
        )
        if parent:
            records.append(f"from :{parent}\n")
        records.extend(f"merge :{tip}\n" for tip in merges)

    commit("main", 1, "Root")
    for branch in range(64):
        for step in range(8):
            mark = 2 + 8 * branch + step
            commit(f"topic-{branch:02}", mark, "Fixture commit", mark - 1 if step else 1)
    commit("main", 514, MARKER, 1, range(9, 514, 8))
    git(repo, "fast-import", "--quiet", input="".join(records).encode())
    assert len(git(repo, "for-each-ref", "refs/heads").splitlines()) == 65
    assert git(repo, "rev-list", "--count", "HEAD").strip() == b"514"


def seed(root, repo, app):
    env = dict(os.environ, LIBGL_ALWAYS_SOFTWARE="1", LC_ALL="C.UTF-8")
    for key in ("HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME"):
        path = root / key
        path.mkdir(parents=True)
        env[key] = str(path)
    if app == "tauri":
        file = Path(env["XDG_DATA_HOME"]) / "io.github.minh-lb.git-graph/recent-repositories.json"
        state = {"next_id": 1, "entries": [{"id": 1, "path": str(repo), "pinned": False}]}
    else:
        file = Path(env["XDG_STATE_HOME"]) / "git-graph/workspace.json"
        state = {
            "recent": [{"path": str(repo), "pinned": False, "worktree": None,
                        "origin": False, "branch": None}],
            "theme": "dark",
        }
    file.parent.mkdir(parents=True)
    file.write_text(json.dumps(state), encoding="utf-8")
    env.pop("WAYLAND_DISPLAY", None)
    return env


def x(*args):
    return sp.check_output(["xdotool", *args], text=True, stderr=sp.DEVNULL)


def frame(bbox=(0, 0, *SCREEN)):
    return ImageGrab.grab(bbox=bbox)


def locate(image, query, temp):
    enlarged = ImageOps.autocontrast(ImageOps.grayscale(image))
    enlarged = enlarged.resize((image.width * 2, image.height * 2))
    png, tsv = temp / "ocr.png", temp / "ocr.tsv"
    enlarged.save(png)
    with tsv.open("wb") as file:
        sp.run(["tesseract", png, "stdout", "--psm", "11", "tsv"],
               stdout=file, stderr=sp.DEVNULL, check=True, timeout=8)
    hit = sp.run(["python3", FINDER, tsv, query], capture_output=True, text=True, check=False)
    return tuple(map(int, hit.stdout.split())) if hit.returncode == 0 else None


def wait_for(process, description, check):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline and process.poll() is None:
        result = check()
        if result is not None:
            return result
        time.sleep(0.05)
    raise RuntimeError(f"Could not observe {description} (app status {process.poll()})")


def window_for(pid):
    try:
        return x("search", "--all", "--onlyvisible", "--pid", str(pid),
                 "--name", "^Git Graph$").splitlines()[0]
    except (sp.CalledProcessError, IndexError):
        return None


def process_tree_memory(pid):
    """Snapshot Linux RSS/PSS for the app and its live descendant processes."""
    records = [tuple(map(int, line.split())) for line in
               sp.check_output(["ps", "-eo", "pid=,ppid=,rss="], text=True).splitlines()]
    tree = {pid}
    while True:
        expanded = tree | {child for child, parent, _ in records if parent in tree}
        if expanded == tree:
            break
        tree = expanded
    rss = sum(kib for child, _, kib in records if child in tree)
    pss = []
    for child in sorted(tree):
        try:
            lines = Path(f"/proc/{child}/smaps_rollup").read_text().splitlines()
            pss.append(int(next(line.split()[1] for line in lines if line.startswith("Pss:"))))
        except (OSError, StopIteration):
            # Do not silently report an incomplete proportional-memory total.
            return {"rss_kib": rss, "pss_kib": None, "processes": len(tree)}
    return {"rss_kib": rss, "pss_kib": sum(pss), "processes": len(tree)}


def trial(app, binary, row, repo, work, evidence, reference):
    env = seed(work, repo, app)
    with (work / "app.log").open("wb") as log:
        launch_start = time.perf_counter_ns()
        process = sp.Popen([binary], env=env, stdout=log, stderr=sp.STDOUT)
        try:
            window = wait_for(process, "the recent screen window", lambda: window_for(process.pid))
            x("windowmove", window, "0", "0", "windowsize", "--sync", window, *map(str, SCREEN))
            x("windowfocus", "--sync", window)
            point = wait_for(process, "the fixture in Recent", lambda: locate(frame(), NAME, work))
            startup_observed_ms = (time.perf_counter_ns() - launch_start) / 1e6
            if app == "tauri":
                top, bottom = max(0, point[1] - 16), min(SCREEN[1], point[1] + 17)
                button = locate(frame((0, top, SCREEN[0], bottom)), "Open", work)
                if button is None:
                    raise RuntimeError("Recent row has no visible Open button")
                point = (button[0], top + button[1])
            x("mousemove", "--window", window, *map(str, point))
            if reference is not None:
                box, pixels = reference
                if frame(box).tobytes() == pixels:
                    raise RuntimeError("Paint marker already present before clicking")
            start = time.perf_counter_ns()
            x("click", "1")
            if reference is None:
                point = wait_for(process, "the top commit", lambda: locate(frame(), MARKER, work))
                x0, y0 = point
                box = (x0 - 35, y0 - 7, x0 + 35, y0 + 8)
                assert 0 <= box[0] < box[2] < SCREEN[0] and 0 <= box[1] < box[3] < SCREEN[1]
                time.sleep(0.2)
                pixels = frame(box).tobytes()
                frame().save(evidence / f"{app}-calibration.png")
                frame(box).save(evidence / f"{app}-marker.png")
                return box, pixels
            previous = start
            while time.perf_counter_ns() - start < 5_000_000_000 and process.poll() is None:
                before_grab = time.perf_counter_ns()
                image = frame(box)
                end = time.perf_counter_ns()
                if image.tobytes() == pixels:
                    time.sleep(1.0)
                    return {"sample": row, "observed_ms": (end - start) / 1e6,
                            "sampling_gap_ms": (end - previous) / 1e6,
                            "startup_ocr_observed_ms": startup_observed_ms,
                            **process_tree_memory(process.pid)}
                previous = before_grab
                time.sleep(0.006)
            raise RuntimeError("The calibrated top-commit pixels did not match within 5 seconds")
        except Exception:
            frame().save(evidence / f"{app}-failure.png")
            log.flush()
            print((work / "app.log").read_text(errors="replace"), flush=True)
            raise
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=3)
                except sp.TimeoutExpired:
                    process.kill()
                    process.wait()


def benchmark(tauri, gpui, evidence, samples):
    evidence.mkdir(parents=True, exist_ok=True)
    candidates = {"tauri": tauri, "gpui": gpui}
    references = {}
    rows = {app: [] for app in candidates}
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        repo = root / NAME
        fixture(repo)
        for index in range(samples + 1):
            order = list(candidates) if index % 2 == 0 else list(reversed(candidates))
            for app in order:
                result = trial(app, candidates[app], index, repo, root / f"{index}-{app}",
                               evidence, references.get(app))
                if index == 0:
                    references[app] = result
                else:
                    rows[app].append(result)
                    print(app, result, flush=True)
    (evidence / "native-open-samples.json").write_text(json.dumps(rows, indent=2), encoding="utf-8")
    for app, records in rows.items():
        values = sorted(row["observed_ms"] for row in records)
        sampling = statistics.median(r["sampling_gap_ms"] for r in records)
        startup = statistics.median(r["startup_ocr_observed_ms"] for r in records)
        rss = statistics.median(r["rss_kib"] for r in records)
        pss = [r["pss_kib"] for r in records if r["pss_kib"] is not None]
        print(f"{app}: startup through OCR p50={startup:.1f} ms; "
              f"post-open RSS p50={rss / 1024:.1f} MiB; "
              f"PSS p50={statistics.median(pss) / 1024:.1f} MiB ({len(pss)}/{len(records)} samples)"
              if pss else f"{app}: startup through OCR p50={startup:.1f} ms; RSS p50={rss / 1024:.1f} MiB; PSS unavailable")
        print(f"{app}: p50={statistics.median(values):.1f} ms; "
              f"p95={values[math.ceil(0.95 * len(values)) - 1]:.1f} ms; n={len(values)}; "
              f"median capture gap={sampling:.1f} ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("tauri", "gpui", "evidence"):
        parser.add_argument(f"--{option}", type=Path, required=True)
    parser.add_argument("--samples", type=int, default=10, choices=range(3, 101))
    opts = parser.parse_args()
    benchmark(opts.tauri.resolve(), opts.gpui.resolve(), opts.evidence.resolve(), opts.samples)
