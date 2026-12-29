"""Compare command and metadata fallback across project selections."""

from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import read, request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import stack_parser
from .runtime_setup import CATALOG, MARKER
from .runtime_shell import application, paused_agent
from .runtime_startup import check_ports

COMMANDS = "/api/commands"


def capture(url, status):
    snapshots = []
    for key in (PROJECT, OTHER):
        headers = selected(key)
        items = read(url, COMMANDS, headers=headers)
        triggers = [entry["trigger"] for entry in items]
        if not triggers or len(triggers) != len(set(triggers)):
            raise ValueError("missing or duplicated prompt commands")
        with request(url, "/api/meta", headers=headers, status=status) as response:
            body = response.read()
            if MARKER.encode() in body:
                raise ValueError("private catalog marker in public metadata")
            snapshots.append((items, body))

    with request(url, COMMANDS, headers=selected("p-ffffffffffffffff"), status=404):
        pass
    return snapshots


def fallback(url, launcher):
    with paused_agent(launcher):
        if len(read(url, "/api/projects")["projects"]) != 2:
            raise ValueError("catalog unavailable with agent paused")
        with closing(HTTPConnection(urlsplit(url).netloc, timeout=1)) as client:
            client.request("GET", COMMANDS, headers=selected(PROJECT))
            try:
                client.getresponse().close()
            except TimeoutError:
                return
            raise ValueError("command routing changed, revisit fallback ownership")


def compare(args, configured):
    launcher = args.launcher.resolve()
    root = args.root.resolve()
    with TemporaryDirectory() as temp:
        home = Path(temp)
        prepare(home, 1, 1)
        config = f"OPENAI_API_KEY={MARKER}\n" if configured else ""
        status = 200 if configured else 500
        (home / "config").write_text(config)
        if configured:
            (home / "models.yml").write_text(CATALOG)

        with running(launcher, root, home, demo=False) as url:
            check_ports(url, launcher)
            direct = capture(url, status)

        with application(launcher, root, home, None, config=config) as (url, process):
            check_ports(url, launcher, web_owner="codeberg-d")
            fallback(url, process)
            if capture(url, status) != direct:
                raise ValueError("fallback changed command or metadata responses")


if __name__ == "__main__":
    args = stack_parser(__doc__).parse_args()
    compare(args, False)
    compare(args, True)
