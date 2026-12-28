"""Disconnect only a disposable launcher's private writer and check rollback."""

import argparse
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, running
from .runtime_catalog import snapshot
from .runtime_fixture import ROOT, fixture
from .runtime_model_cases import MODELS
from .runtime_model_writes import ALIAS, BASE, ROUTE, rejected, save
from .runtime_setup import MARKER
from .runtime_shell import application


def verify(binary, root, home):
    fixture(home)
    (home / "models.yml").write_text(MODELS)
    path = home / "model-settings.json"
    config = f"OPENAI_API_KEY={MARKER}\n"

    with application(binary, root, home, None, config=config) as (url, launcher):
        catalog = snapshot(launcher)
        writer = catalog.with_name("m.sock")
        if not writer.is_socket():
            raise ValueError("no private model writer")

        saved = save(url, {"summary": ALIAS})
        if saved["summary"] != ALIAS:
            raise ValueError("first save failed")

        # The path belongs to this run's private directory. Removing the name
        # leaves the daemon running but prevents new writer connections.
        writer.unlink()
        rejected(url, path, 503, BASE | {"summary": None})
        if read(url, ROUTE) != saved:
            raise ValueError("agent silently saved after losing the writer")

    if catalog.parent.exists():
        raise ValueError("private directory remained after shutdown")

    (home / "config").write_text(config + "CODEBERG_WEB_RUNTIME=node\n")
    with running(binary, root, home, demo=False) as url:
        if read(url, ROUTE) != saved:
            raise ValueError("restart lost committed data")
        if save(url, {"summary": None})["summary"] is not None:
            raise ValueError("direct mode did not restore local saves")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    with TemporaryDirectory() as home:
        verify(args.launcher.resolve(), args.root.resolve(), Path(home))

    print("Disconnected writer refused the save and Node restart restored writes")


if __name__ == "__main__":
    main()
