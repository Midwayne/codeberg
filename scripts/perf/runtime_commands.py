"""Compare command and metadata fallback across project selections."""

import hashlib
import json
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


def capture(url):
    snapshots = []
    for key in (PROJECT, OTHER):
        headers = selected(key)
        items = read(url, COMMANDS, headers=headers)
        triggers = [entry["trigger"] for entry in items]
        if not triggers or len(triggers) != len(set(triggers)):
            raise ValueError("missing or duplicated prompt commands")
        with request(url, "/api/meta", headers=headers, status=200) as response:
            body = response.read()
            if MARKER.encode() in body:
                raise ValueError("private catalog marker in public metadata")
            meta = json.loads(body)
            if not meta["title"] or not isinstance(
                meta["capabilities"]["learning"], bool
            ):
                raise ValueError("incomplete workspace metadata")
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


def built_commands(root):
    dist = root / "agent/dist"
    manifest = json.loads((dist / "web.protocol.json").read_bytes())
    commands = (dist / "web.commands.json").read_bytes()
    bundle = (dist / "web.js").read_bytes()

    if hashlib.sha256(bundle).hexdigest() != manifest["sha256"]:
        raise ValueError("stale agent bundle")
    if hashlib.sha256(commands).hexdigest() != manifest["commandsSha256"]:
        raise ValueError("stale command catalog")

    return json.loads(commands)


def compare(args, *, catalog, credentials):
    launcher = args.launcher.resolve()
    root = args.root.resolve()
    commands = built_commands(root) if args.built_commands else None

    with TemporaryDirectory() as temp:
        home = Path(temp)
        prepare(home, 1, 1)
        config = f"OPENAI_API_KEY={MARKER}\n" if credentials else ""
        (home / "config").write_text(config)
        if catalog:
            (home / "models.yml").write_text(CATALOG)

        with running(launcher, root, home, demo=False) as url:
            check_ports(url, launcher)
            direct = capture(url)
            if args.built_commands and any(items != commands for items, _ in direct):
                raise ValueError("built command catalog differs from agent")

        with application(launcher, root, home, None, config=config) as (url, process):
            check_ports(url, launcher, web_owner="codeberg-d")
            fallback(url, process)
            if capture(url) != direct:
                raise ValueError("fallback changed command or metadata responses")

            if not credentials:
                saved = home / "model-settings.json"
                saved.write_text("{invalid")
                with request(url, "/api/meta", headers=selected(PROJECT), status=500):
                    pass


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--built-commands", action="store_true")
    args = parser.parse_args()
    compare(args, catalog=False, credentials=False)
    compare(args, catalog=True, credentials=False)
    compare(args, catalog=True, credentials=True)
