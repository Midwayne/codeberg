"""Check browser control dispatch without contacting the launcher update service."""

from pathlib import Path

from .runtime_api import read, request, running
from .runtime_directories import OPEN, POST, executable
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

UPDATE = "/api/update"
CHECK = UPDATE + "/check"
RESTART = UPDATE + "/restart"


def replay(launcher, root, home, storage, owner):
    log = home / "control-log"
    preload = Path(__file__).with_suffix(".mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        status = read(url, UPDATE)
        if (
            status != {"current": "fixture", "automatic": True, "state": "idle"}
            or not log.exists()
        ):
            raise ValueError("synthetic control bridge unavailable")

        for path in (CHECK, RESTART):
            with request(
                url,
                path,
                headers={"Origin": "https://invalid.example"},
                status=403,
                **POST
            ):
                pass
        if read(url, CHECK, **POST)["state"] != "ready":
            raise ValueError("check did not report readiness")

        for invalid, code in [({"version": 42}, 400), ({"version": "é" * 2048}, 413)]:
            with request(url, RESTART, method="POST", body=invalid, status=code):
                pass

        for version, code in [("older", 409), ("fixture-next", 202)]:
            data = read(
                url, RESTART, method="POST", body={"version": version}, status=code
            )
            if "synthetic-control-marker" in str(data):
                raise ValueError("private marker appeared in response")

        extra = home / "extra-status"
        extra.touch()
        if read(url, UPDATE) != status:
            raise ValueError("non-public diagnostic fields reached the browser")
        extra.unlink()

        (home / "private-message").touch()
        for path, code, options in [(UPDATE, 503, {}), (RESTART, 409, POST)]:
            data = read(url, path, status=code, **options)
            if "synthetic-control-marker" in str(data):
                raise ValueError("private marker appeared in error response")

        (home / "invalid-status").touch()
        with request(url, UPDATE, status=503):
            pass

        executable(
            home / "xdg-open",
            """
test -z "$CODEBERG_UPDATE_CONTROL_TOKEN$CODEBERG_UPDATE_CONTROL_URL" || exit 2
test -z "$CODEBERG_SEARCH_CONTROL_TOKEN$CODEBERG_SEARCH_CONTROL_URL" || exit 2
echo ok > "$HOME/child"
""",
        )
        read(url, OPEN, **POST)
        if not (home / "child").exists():
            raise ValueError("control settings reached a child process")

    if log.read_text().splitlines() != [
        "GET /",
        "POST /check",
        "POST /restart",
        "POST /restart",
        "GET /",
        "GET /",
        "POST /restart",
        "GET /",
    ]:
        raise ValueError("unexpected operation count or order")


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
