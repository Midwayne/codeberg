"""Verify launcher asset selection on a clean home before any model setup."""

import argparse
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

import psutil

from .runtime_fixture import ROOT, browser_url, launch


@contextmanager
def application(launcher, root, home, override, *, config=""):
    (home / "url").unlink(missing_ok=True)
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n" + config)
    with (home / "log").open("wb") as log:
        child = launch(
            launcher, home, root=root, log=log, demo=False, web_root=override
        )
        try:
            yield browser_url(child, home), psutil.Process(child.pid)
        finally:
            if child.poll() is None:
                child.terminate()
                if child.wait(timeout=25):
                    raise RuntimeError("launcher shutdown failed")


def check(launcher, root, home, override):
    with application(launcher, root, home, override) as (url, launcher_process):
        if override == "":
            with urlopen(url, timeout=5) as response:
                if b'id="composer"' not in response.read():
                    raise ValueError("missing embedded fallback")
            return

        directory = Path(override) if override else root / "agent/web-ui/dist"
        expected = (directory / "index.html").read_bytes()
        with paused_agent(launcher_process):
            with urlopen(url + "/docs/models", timeout=3) as response:
                if response.read() != expected:
                    raise ValueError("wrong asset root")


@contextmanager
def paused_agent(launcher_process):
    (node,) = (
        p
        for p in launcher_process.children()
        if p.status() != psutil.STATUS_ZOMBIE and Path(p.exe()).name == "node"
    )

    # Suspend only our disposable agent to prove the response came from Rust.
    node.suspend()
    try:
        yield
    finally:
        node.resume()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    with TemporaryDirectory() as custom:
        (Path(custom) / "index.html").write_text("override")
        for override in (None, custom, ""):
            with TemporaryDirectory() as home:
                check(
                    args.launcher.resolve(), args.root.resolve(), Path(home), override
                )

    print("Default, override and fallback passed without a model or project")


if __name__ == "__main__":
    main()
