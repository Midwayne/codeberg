"""Open the built docs through a standalone Rust listener with Node absent."""

import argparse
import os
import shutil
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from playwright.sync_api import sync_playwright

from .runtime_api import request
from .runtime_fixture import ROOT, ports


def verify(url, api, root):
    with request(api, "/docs/models", status=404):
        pass
    with request(url, "/api/projects", status=503):
        pass

    with request(url, "/docs/models") as response:
        if response.read() != (root / "index.html").read_bytes():
            raise ValueError("unexpected shell for docs route")

    with sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=shutil.which("chromium"))
        try:
            page = browser.new_page()
            page.goto(url + "/docs/models")
            page.get_by_role(
                "heading", name="Models and credentials", exact=True
            ).wait_for()
            page.get_by_role("link", name="Getting started", exact=True).first.click()
            page.get_by_role("heading", name="Getting started", exact=True).wait_for()
        finally:
            browser.close()


def run(binary, root, home):
    search, web = ports()
    env = {
        "HOME": str(home),
        "CODEBERG_HOME": str(home),
        "CODEBERG_HTTP_PORT": search,
        "CODEBERG_WEB_ROOT": str(root),
        "PATH": os.environ["PATH"],
    }

    api = "http://127.0.0.1:" + search
    url = "http://127.0.0.1:" + web
    command = [binary, "--web-socket-v1", home / "missing.sock", web]

    with (home / "log").open("wb") as log:
        process = subprocess.Popen(command, env=env, stdout=log, stderr=log)
        try:
            for _ in range(200):
                if process.poll() is not None:
                    raise RuntimeError("daemon exited before serving docs")

                try:
                    with request(api, "/health"):
                        break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError("search listener did not start")

            verify(url, api, root)
        finally:
            process.terminate()
            process.wait(timeout=15)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    root = args.root.resolve()

    with TemporaryDirectory() as directory:
        run(
            root / "target/release/codeberg-d",
            root / "agent/web-ui/dist",
            Path(directory),
        )

    print("Built docs loaded and navigated with no project, model or Node")


if __name__ == "__main__":
    main()
