"""Compare proposed Tools writes with Node in disposable homes without a worker."""

import json
import subprocess
from functools import partial
from pathlib import Path

from .runtime_api import request, running
from .runtime_search_contract import TOOLS
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports


def cases(allowed):
    previous = json.dumps(dict(webSearch=True, browserUse=True, browserVision=True))
    legacy = json.dumps(dict(webSearch=False, proactive=False))
    explicit = json.dumps(dict(webSearch=False, proactive=True, proactiveChosen=True))
    gated = 200 if allowed else 400

    for invalid in ([], {}, {"unknown": True}, {"browserUse": None}, {"proactive": 1}):
        yield previous, invalid, 400

    yield None, dict(webSearch=True), gated
    yield None, dict(browserUse=False), 200
    yield previous, dict(webSearch=False, browserVision=True), gated
    yield previous, dict(proactive=False), 200
    yield previous, dict(browserUse=False, ignored=True), 200
    yield legacy, dict(browserVision=False), 200
    yield legacy, dict(proactive=True), 200
    yield explicit, dict(webSearch=False), 200
    yield "{", dict(proactive=True), 503
    yield "{", dict(webSearch=False), 200
    yield "{", dict(browserUse=True), 503 if allowed else 400
    yield "null", dict(browserVision=False, proactive=True), 200


def compare(reader, url, home, env, stored, change, expected):
    path = home / "tool-settings.json"
    if stored is None:
        path.unlink(missing_ok=True)
    else:
        path.write_text(stored)

    with request(url, TOOLS, method="PUT", body=change, status=expected) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("cacheable settings update")
        public = json.load(response)

    observed = dict(status=expected, body=public)
    if expected == 200:
        observed["next"] = json.loads(path.read_text())
    elif (path.read_text() if path.exists() else None) != stored:
        raise ValueError("rejected update changed settings")

    payload = dict(stored=stored, change=change)
    result = subprocess.run(
        [reader, "--change"],
        input=json.dumps(payload),
        env=env,
        text=True,
        capture_output=True,
        check=True,
        timeout=5,
    )
    if json.loads(result.stdout) != observed:
        raise ValueError(f"proposed change differs for {stored!r}, {change!r}")


def replay(launcher, root, home, storage, owner, *, reader, allowed):
    env = dict(CODEBERG_PROACTIVE_USE="on", CODEBERG_WEB_USE=str(allowed))
    (home / "tool-fixture.json").write_text(json.dumps(dict(env=env, managed=False)))
    preload = Path(__file__).with_name("runtime_tool_contract.mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        for count, case in enumerate(cases(allowed), 1):
            compare(reader, url, home, env, *case)

    if (home / "dispatch").exists():
        raise ValueError("unexpected worker operation")
    return f"{count} preference changes matched"


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", required=True, type=Path)
    args = parser.parse_args()
    for allowed in (True, False):
        run_matrix(
            args,
            partial(replay, reader=args.reader.resolve(), allowed=allowed),
            ("json",),
        )
