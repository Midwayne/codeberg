"""Exercise private citation opt-in without starting Node or a real project."""

import argparse
import os
import subprocess
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import request
from .runtime_citation_admission import SOURCE, lookup
from .runtime_citation_bench import workload
from .runtime_citations import citation, fixture
from .runtime_fixture import PROJECT, ROOT, ports
from .runtime_session_cases import until


@contextmanager
def standalone(binary, home, enabled):
    search, web = ports()
    env = {
        "HOME": str(home),
        "CODEBERG_HOME": str(home),
        "CODEBERG_HTTP_PORT": search,
        "PATH": os.environ["PATH"],
    }
    args = [binary, "--web-socket-v1", home / "absent.sock", web, "--local-projects-v1"]
    if enabled:
        args.append("--source-reader-v1")

    url = f"http://127.0.0.1:{web}"
    with subprocess.Popen(args, env=env, stdout=subprocess.DEVNULL) as child:

        def ready():
            if child.poll() is not None:
                raise RuntimeError("private listener exited before readiness")
            try:
                with request(url, "/api/projects"):
                    return True
            except OSError:
                return False

        try:
            until(ready)
            yield url, f"http://127.0.0.1:{search}"
        finally:
            if child.poll() is None:
                child.terminate()
                if child.wait(timeout=15):
                    raise RuntimeError("daemon shutdown failed")


def replay(binary, home):
    inner = fixture(home)
    for enabled in (False, True, False):
        with standalone(binary, home, enabled) as (url, api):
            if not enabled:
                lookup(url, SOURCE, [PROJECT], 503)
                continue

            for project, path, line, expected in workload(inner):
                if citation(url, path, line, project) != expected:
                    raise ValueError("private citation mismatch")

            for query, selection in (
                (SOURCE, []),
                (SOURCE, [PROJECT, PROJECT]),
                (SOURCE, ["missing"]),
                (SOURCE + "&line=2", [PROJECT]),
                ("path=lib.rs&line=0", [PROJECT]),
                ("path=outside&line=1", [PROJECT]),
                ("path=missing&line=1", [PROJECT]),
            ):
                lookup(url, query, selection, 503)

            with request(api, "/api/source?" + SOURCE, status=404):
                pass

    print("standalone citations, delegation and rollback passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()
    with TemporaryDirectory() as temp:
        replay(args.root.resolve() / "target/release/codeberg-d", Path(temp))
