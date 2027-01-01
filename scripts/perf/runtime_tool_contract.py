"""Compare read-only Tools settings with disposable overrides and no real worker."""

import json
import subprocess
from functools import partial
from pathlib import Path

from .runtime_api import request, running
from .runtime_search_contract import PRIVATE, TOOLS
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports

SETUPS = (
    (False, {}),
    (
        True,
        {"CODEBERG_PROACTIVE_USE": "yes", "CODEBERG_PROACTIVE_TOKENS": "3210tokens"},
    ),
    (True, {"CODEBERG_WEB_USE": " Off ", "CODEBERG_PROACTIVE_TOKENS": "-1"}),
    (
        True,
        {
            "CODEBERG_SEARXNG_URL": "http://example.invalid/",
            "CODEBERG_PROACTIVE_TOKENS": "99999",
        },
    ),
)


def cases():
    yield None, "disabled"
    enabled = dict(webSearch=True, browserUse=True, browserVision=True)
    for state in ("ready", "starting", "error", "disabled"):
        yield json.dumps(enabled), state

    for chosen in (False, True):
        yield json.dumps(
            dict(webSearch=False, proactive=False, proactiveChosen=chosen)
        ), "disabled"

    yield json.dumps(
        dict(webSearch=False, proactive=True, proactiveChosen=True)
    ), "disabled"
    yield json.dumps(dict(webSearch=False, browserUse=True)), "error"
    for invalid in (
        "{",
        "null",
        "{}",
        '{"webSearch":"yes"}',
        '{"webSearch":true,"browserVision":null}',
    ):
        yield invalid, None


def compare(reader, url, home, managed, env, preference, state):
    path = home / "tool-settings.json"
    if preference is not None:
        path.write_text(preference)

    status = dict(status=state, message="fixture")
    if state == "ready":
        status["url"] = "http://127.0.0.1:42000"
    reply = dict(code=200, body=json.dumps(status))
    (home / "search-reply.json").write_text(json.dumps(reply))

    expected = 503 if state is None else 200
    with request(url, TOOLS, status=expected) as response:
        public = json.load(response)

    if (path.read_text() if path.exists() else None) != preference:
        raise ValueError("inspection modified preferences")

    payload = dict(stored=preference, managed=managed, reply=reply)
    result = subprocess.run(
        [reader, "--tools"],
        input=json.dumps(payload),
        env=env,
        capture_output=True,
        text=True,
        check=True,
        timeout=5,
    )
    for value in (public, result.stdout, result.stderr):
        if any(
            marker in str(value)
            for marker in PRIVATE + ("http://127.0.0.1:42000", "example.invalid")
        ):
            raise ValueError("private endpoint in Tools")

    if json.loads(result.stdout) != dict(status=expected, body=public):
        raise ValueError(f"tool settings mismatch for {preference!r}, {state}")


def replay(launcher, root, home, storage, owner, *, reader, managed, env):
    (home / "tool-fixture.json").write_text(json.dumps(dict(env=env, managed=managed)))
    preload = Path(__file__).with_suffix(".mjs")
    gets = 0
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        for count, (preference, state) in enumerate(cases(), 1):
            compare(reader, url, home, managed, env, preference, state)
            if state is not None:
                gets += 1

    log = home / "dispatch"
    calls = log.read_text().splitlines() if log.exists() else []
    expected = ["PUT"] + ["GET"] * gets if managed else []
    if calls != expected:
        raise ValueError("unexpected control operation")
    return f"{count} tool snapshots matched"


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", required=True, type=Path)
    args = parser.parse_args()
    for managed, env in SETUPS:
        run_matrix(
            args,
            partial(replay, reader=args.reader.resolve(), managed=managed, env=env),
            ("json",),
        )
