"""Compare startup inspection with a fresh managed worker using only synthetic homes."""

import json
from functools import partial
from pathlib import Path

from .runtime_api import request, running
from .runtime_search_contract import TOOLS
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports
from .runtime_tool_changes import invoke, operations


def cases():
    enabled = json.dumps(dict(webSearch=True, browserUse=False, proactive=False))
    yield None, {}, False
    yield enabled, {"CODEBERG_PROACTIVE_USE": "on"}, True
    yield enabled, {"CODEBERG_WEB_USE": "off"}, False
    yield enabled, {"CODEBERG_SEARXNG_URL": "http://example.invalid/"}, False
    yield "{", {}, None


def replay(launcher, root, home, storage, owner, *, reader, stored, env, enabled):
    (home / "tool-fixture.json").write_text(json.dumps(dict(env=env, managed=True)))
    path = home / "tool-settings.json"
    if stored is not None:
        path.write_text(stored)

    preload = Path(__file__).with_name("runtime_change_controls.mjs")
    status = 503 if enabled is None else 200
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        with request(url, TOOLS, status=status) as response:
            public = json.load(response)

    if (path.read_text() if path.exists() else None) != stored:
        raise ValueError("startup changed tool preferences")

    calls = operations(home)
    expected = [] if enabled is None else [["PUT", enabled], ["GET", enabled]]
    if calls != expected:
        raise ValueError("unexpected control activity during startup")

    result = invoke(reader, "--restore", dict(stored=stored), env)
    if result != dict(status=status, body=public, calls=calls):
        raise ValueError("restored Tools snapshot or operation order differs")


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", type=Path, required=True)
    args = parser.parse_args()
    for stored, env, enabled in cases():
        run_matrix(
            args,
            partial(
                replay,
                reader=args.reader.resolve(),
                stored=stored,
                env=env,
                enabled=enabled,
            ),
            ("json",),
        )
