"""Compare setup and catalog reads without contacting model providers."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, request, running
from .runtime_fixture import ROOT, fixture

MARKER = "privXYZ"
CATALOG = """providers:
  openai:
    models:
      sample:
        context_window: 2048
        efforts: [none, low]
  anthropic:
    models:
      other:
        context_window: 8192
        efforts: [low]
"""


def capture(url, reason):
    status = read(url, "/api/setup")
    if status.get("reason") != reason or status.get("ready") != (reason is None):
        raise ValueError(f"unexpected setup state for {reason}")

    with request(url, "/api/models", status=500 if reason else 200) as response:
        body = response.read().decode()

    if MARKER in body or MARKER in json.dumps(status):
        raise ValueError(f"private value exposed for {reason}")

    if reason == "missing-credentials":
        missing = [p["missing"] for p in status["providers"]]
        if missing != [["OPENAI_API_KEY"], ["ANTHROPIC_API_KEY"]]:
            raise ValueError("credential requirements changed")

    if reason is None:
        models = json.loads(body)
        if [m["key"] for m in models["models"]] != ["openai:sample"]:
            raise ValueError("unavailable provider in catalog")
        if models["chat"] != {"key": "openai:sample", "effort": "low"}:
            raise ValueError("saved model choice not applied")
        return status, models

    return status, body


def replay(binary, root, home):
    fixture(home)
    catalog = home / "models.yml"
    choices = home / "model-settings.json"
    results = []

    with running(binary, root, home, demo=False) as url:
        catalog.unlink(missing_ok=True)
        results.append(capture(url, "no-model"))

        catalog.write_text("providers: [" + MARKER)
        results.append(capture(url, "invalid-config"))

        catalog.write_text(CATALOG)
        results.append(capture(url, "missing-credentials"))

    with (home / "config").open("a") as config:
        config.write(f"OPENAI_API_KEY={MARKER}\n")

    with running(binary, root, home, demo=False) as url:
        choices.write_text(MARKER)
        results.append(capture(url, "invalid-config"))

        chat = {"key": "openai:sample", "effort": "low"}
        choices.write_text(json.dumps({"chat": chat, "private": MARKER}))
        results.append(capture(url, None))

    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    with TemporaryDirectory() as direct, TemporaryDirectory() as proxy:
        home = Path(proxy)
        (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
        baseline = replay(args.launcher.resolve(), args.root, Path(direct))
        candidate = replay(args.launcher.resolve(), args.root, home)
        if baseline != candidate:
            raise ValueError("setup or catalog response differs from Node")

    print("setup and model reads matched in five states")


if __name__ == "__main__":
    main()
