"""Alternate forwarded and local model reads in freshly configured homes."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic

from .runtime_api import read
from .runtime_fixture import ROOT, fixture
from .runtime_model_cases import MODELS
from .runtime_setup import MARKER
from .runtime_shell import application


def sample(binary, root, home):
    fixture(home)
    (home / "models.yml").write_text(MODELS)
    config = f"OPENAI_API_KEY={MARKER}\n"

    start = monotonic()
    with application(binary, root, home, None, config=config) as (url, _):
        if read(url, "/api/setup") != {"ready": True}:
            raise ValueError("configured fixture unavailable")

        ready = monotonic()
        models = read(url, "/api/models")
        end = monotonic()

    return models, {
        "launch_ms": round((end - start) * 1000, 3),
        "models_ms": round((end - ready) * 1000, 3),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("parent", type=Path)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    variants = [("parent", args.parent), ("candidate", args.candidate)]
    for pair in range(5):
        results = []
        for name, binary in variants:
            with TemporaryDirectory() as home:
                response, times = sample(
                    binary.resolve(), args.root.resolve(), Path(home)
                )
                results.append(response)
                print(
                    json.dumps({"pair": pair + 1, "variant": name, **times}), flush=True
                )

        if results[0] != results[1]:
            raise ValueError("catalog response changed")
        variants.reverse()


if __name__ == "__main__":
    main()
