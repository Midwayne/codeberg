"""Require a closed settings tab to cancel an outstanding skill read."""

from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from urllib.parse import urlsplit

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_cases, until
from .runtime_skills import document, summary
from .runtime_startup import check_ports


def replay(launcher, root, home, storage, owner):
    prepare(home, 1, 1)
    document(home / "projects" / PROJECT, "local", "Project")
    gate = home / "hold-skill"
    gate.touch()

    with running(
        launcher, root, home, preload=Path(__file__).with_suffix(".mjs")
    ) as url:
        check_ports(url, launcher, web_owner=owner)
        removal = dict(method="DELETE", body={"mode": "index"})
        path = "/api/projects/" + PROJECT
        with closing(HTTPConnection(urlsplit(url).netloc, timeout=10)) as client:
            client.request("GET", "/api/extensions", headers=selected(PROJECT))
            until((home / "reading").exists, 5)

            if read(url, "/api/extensions", headers=selected(OTHER))["skills"]:
                raise ValueError("another project saw the blocked skill")

            with request(url, path, status=409, **removal):
                pass

        until((home / "cancelled").exists, 3)
        gate.unlink()
        expected = [summary("local", "Project", "project")]
        if read(url, "/api/extensions")["skills"] != expected:
            raise ValueError("skill listing failed after disconnect")

        read(url, path, **removal)
        with request(url, "/api/extensions", status=404):
            pass


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
