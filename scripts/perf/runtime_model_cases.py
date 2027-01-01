"""Capture model-selection parity cases from a direct, synthetic Node stack."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, running
from .runtime_fixture import ROOT, fixture
from .runtime_setup import CATALOG, MARKER

MODELS = CATALOG.replace(
    "  anthropic:",
    """      alias:
        model: sample
        context_window: 4096
        efforts: [low, high]
        inputs: [text, vision]
    decision_models:
      fast: {}
  anthropic:""",
) + "decisions: openai:fast\n"


def scenarios():
    alias = {"key": "openai:alias", "effort": "low"}
    missing = {"key": "anthropic:other", "effort": "low"}

    yield {
        "chat": {"model": "openai:sample", "effort": "high"},
        "learning": {"model": "openai:alias", "effort": "high"},
        "summary": alias,
        "judge": {"enabled": False, "model": alias},
        "subagents": {"model": missing},
        "decisions": None,
    }
    yield {
        "chat": missing,
        "learning": {"key": "openai:sample", "effort": "high"},
        "summary": missing,
        "judge": {"enabled": 0, "model": missing},
        "subagents": {"enabled": False, "model": alias},
        "decisions": "openai:gone",
    }
    yield {
        "chat": {**alias, "private": True},
        "learning": {"model": "openai:sample", "effort": "low"},
        "summary": {"model": "openai:sample", "effort": "low"},
        "private": True,
    }


def capture(binary, root, home):
    fixture(home)
    (home / "config").write_text(f"OPENAI_API_KEY={MARKER}\n")
    (home / "models.yml").write_text(MODELS)
    path = home / "model-settings.json"
    cases = []

    with running(binary, root, home, demo=False) as url:
        defaults = read(url, "/api/models")
        for saved in scenarios():
            path.write_text(json.dumps(saved))
            response = read(url, "/api/models")
            for key in ("models", "decisionModels"):
                if response.pop(key) != defaults[key]:
                    raise ValueError("saved settings changed catalog definitions")
            cases.append({"saved": saved, "expected": response})

    result = json.dumps({"defaults": defaults, "cases": cases}, indent=2)
    if MARKER in result or "anthropic:other" in json.dumps(defaults):
        raise ValueError("unexpected private or unavailable value in catalog")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    with TemporaryDirectory() as home:
        print(capture(args.launcher.resolve(), args.root.resolve(), Path(home)))


if __name__ == "__main__":
    main()
