"""Time the first empty setup read and verify its serving process on Linux."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic
from urllib.request import urlopen

from .runtime_api import read, running
from .runtime_fixture import ROOT
from .runtime_shell import application, paused_agent


def launch_sample(binary, root, local):
    with TemporaryDirectory() as directory:
        start = monotonic()
        with application(binary, root, Path(directory), None) as (url, launcher):
            ready = monotonic()
            status = read(url, "/api/setup")
            end = monotonic()

            if status.get("reason") != "no-model" or status["ready"]:
                raise ValueError("expected an unconfigured home")

            if local:
                with paused_agent(launcher):
                    with urlopen(url + "/api/setup", timeout=2) as response:
                        if json.load(response) != status:
                            raise ValueError("setup changed with the agent paused")

            return status, {
                "launch_ms": round((end - start) * 1000, 3),
                "read_ms": round((end - ready) * 1000, 3),
            }


def override(binary, root):
    with TemporaryDirectory() as directory:
        home = Path(directory)
        (home / "config").write_text(
            "CODEBERG_WEB_RUNTIME=rust\nCODEBERG_MODEL=openai:sample\n"
        )
        with running(binary, root, home, demo=False) as url:
            if read(url, "/api/setup").get("reason") != "missing-credentials":
                raise ValueError("model override did not reach the agent")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parent", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    root = args.root.resolve()
    override(args.candidate.resolve(), root)
    variants = [("parent", args.parent), ("candidate", args.candidate)]
    for pair in range(5):
        statuses = []
        for name, binary in variants:
            status, times = launch_sample(binary.resolve(), root, name == "candidate")
            statuses.append(status)
            print(json.dumps({"pair": pair + 1, "variant": name, **times}), flush=True)

        if statuses[0] != statuses[1]:
            raise ValueError("empty setup parity failed")
        variants.reverse()


if __name__ == "__main__":
    main()
