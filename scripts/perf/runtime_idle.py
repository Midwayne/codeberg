"""Observe real visible, background and closed tabs, then a due job under load."""

import argparse
import json
import subprocess
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

from playwright.sync_api import sync_playwright

from .runtime_busy import busy, schedule
from .runtime_fixture import ROOT, TITLE, browser_url, fixture, launch
from .runtime_processes import Tree, sample


@contextmanager
def chromium(playwright, profile):
    command = [
        "chromium",
        "--headless",
        f"--user-data-dir={profile}",
        "--remote-debugging-port=0",
        "--no-first-run",
        "--disable-background-networking",
        "about:blank",
    ]
    child = subprocess.Popen(command, stderr=subprocess.DEVNULL)
    try:
        marker = profile / "DevToolsActivePort"
        for _ in range(150):
            if marker.exists() and marker.stat().st_size:
                break
            time.sleep(0.1)

        port = marker.read_text().splitlines()[0]
        browser = playwright.chromium.connect_over_cdp(
            f"http://127.0.0.1:{port}", no_defaults=True
        )
        yield browser.contexts[0], child.pid
    finally:
        child.terminate()
        child.wait(timeout=20)


@contextmanager
def application(binary, root, home, delay_ms):
    with (home / "launcher.log").open("wb") as log:
        proc = launch(binary, home, root=root, log=log, delay_ms=delay_ms)
        try:
            yield browser_url(proc, home), proc.pid
        finally:
            proc.terminate()
            if proc.wait(timeout=30):
                raise RuntimeError("launcher shutdown failed")


def idle(url, context, tree, output, args):
    page = context.pages[0]
    page.goto(url)
    page.get_by_title(TITLE, exact=True).wait_for()
    page.get_by_role("dialog").wait_for()
    page.keyboard.press("Escape")

    result = {}
    for phase in ("visible", "hidden", "closed"):
        if phase == "hidden":
            context.new_page().bring_to_front()
        elif phase == "closed":
            page.close()

        if phase != "closed":
            page.wait_for_function(
                "state => document.visibilityState === state", arg=phase
            )

        result[phase] = sample(tree, output, phase, args.seconds, args.interval)
        if phase == "closed":
            if any(tab.url.startswith(url) for tab in context.pages):
                raise ValueError("application tab still open")
        elif page.evaluate("document.visibilityState") != phase:
            raise ValueError("tab visibility changed")

    return result


def measure(args, directory, output):
    home = directory / "idle"
    home.mkdir()
    fixture(home)
    with sync_playwright() as pw, chromium(pw, directory / "profile") as (context, pid):
        with application(args.binary, args.root, home, 0) as (url, launcher):
            results = idle(url, context, Tree(launcher, pid), output, args)

        home = directory / "busy"
        home.mkdir()
        seed = fixture(home, chats=3)
        queue = schedule(seed.parent, int(time.time() * 1000) + 5000)
        with application(args.binary, args.root, home, 5) as (url, launcher):
            results["busy"] = busy(url, queue, Tree(launcher, pid), output)

    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--seconds", type=int, default=600)
    parser.add_argument("--interval", type=float, default=5)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.seconds < 1 or not 0 < args.interval <= args.seconds:
        parser.error("expected 0 < interval <= seconds")

    args.binary = args.binary.resolve(strict=True)
    args.root = args.root.resolve(strict=True)
    args.out.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory() as tmp, (args.out / "samples.jsonl").open(
        "x"
    ) as output:
        results = measure(args, Path(tmp), output)
    (args.out / "summary.json").write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    main()
