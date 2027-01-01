"""Verify configured Rust reads under edits, rollback and a suspended agent."""

import argparse
import json
import time
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

from .runtime_api import read
from .runtime_fixture import ROOT, fixture
from .runtime_model_cases import MODELS, scenarios
from .runtime_setup import MARKER
from .runtime_shell import application, paused_agent


def snapshot(launcher):
    node = next(
        child for child in launcher.children() if child.name() in {"node", "MainThread"}
    )
    args = node.cmdline()
    socket = Path(args[args.index("--web-socket-v1") + 1])
    path = socket.with_name("models-v1.json")

    for _ in range(100):
        if path.exists():
            return path
        time.sleep(0.025)
    raise ValueError("missing private catalog")


def check_reads(url, launcher, choices, expected):
    with paused_agent(launcher):
        with urlopen(url + "/api/setup", timeout=2) as response:
            if json.load(response) != {"ready": True}:
                raise ValueError("setup requires the agent")

        for saved, case in zip(scenarios(), expected["cases"], strict=True):
            choices.write_text(json.dumps(saved))
            with urlopen(url + "/api/models", timeout=2) as response:
                if json.load(response) != expected["defaults"] | case["expected"]:
                    raise ValueError("local choices diverged from direct Node")


def verify(binary, root, home):
    fixture(home)
    source = home / "models.yml"
    source.write_text(MODELS)
    choices = home / "model-settings.json"
    expected = json.loads(
        (ROOT / "backend/tests/fixtures/model-settings.json").read_text()
    )

    with application(binary, root, home, None, config=f"OPENAI_API_KEY={MARKER}\n") as (
        url,
        launcher,
    ):
        path = snapshot(launcher)
        check_reads(url, launcher, choices, expected)

        choices.write_text("{")
        if read(url, "/api/setup").get("reason") != "invalid-config":
            raise ValueError("stale setup after malformed choices")
        choices.unlink()

        source.write_text(MODELS.replace("2048", "8192"))
        if read(url, "/api/models")["models"][0]["contextWindow"] != 8192:
            raise ValueError("stale catalog after a YAML edit")
        source.write_text(MODELS)

        result = read(url, "/api/models", method="PUT", body=expected["defaults"])
        if read(url, "/api/models") != result:
            raise ValueError("agent write and local read disagree")

    if path.parent.exists():
        raise ValueError("private catalog directory remained after shutdown")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    with TemporaryDirectory() as home:
        verify(args.launcher.resolve(), args.root.resolve(), Path(home))

    print("Configured reads, fallback, agent write and cleanup passed")


if __name__ == "__main__":
    main()
