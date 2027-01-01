"""Compare disposable managed search replies against the Tools page."""

import json
import subprocess
from functools import partial
from pathlib import Path

from .runtime_api import request, running
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports

TOOLS = "/api/settings/tools"
PRIVATE = (
    "http://127.0.0.1:40000",
    "http://127.0.0.1:40001",
    "synthetic-search-token",
    "synthetic-update-token",
)


def cases(enabled, private=PRIVATE):
    if not enabled:
        yield 200, json.dumps(dict(status="disabled")), "disabled"
        yield 200, json.dumps(
            dict(status="ready", url="http://127.0.0.1:42000")
        ), "error"
        yield 200, json.dumps(dict(status="starting")), "error"
        yield 200, json.dumps(dict(status="disabled", message=private[2])), "error"
        return

    for status in ("disabled", "starting", "error"):
        yield 200, json.dumps(dict(status=status, message="fixture")), status

    for endpoint in ("http://127.0.0.1:42000", "http://127.1:42000/path"):
        yield 200, json.dumps(dict(status="ready", url=endpoint)), "ready"

    for invalid in (
        None,
        [],
        {},
        dict(status="bad"),
        dict(status="ready"),
        dict(status="starting", message=None),
        dict(status="disabled", url=False),
        dict(status="ready", url="https://127.0.0.1"),
        dict(status="ready", url="http://user@127.0.0.1"),
        dict(status="ready", url="http://example.invalid"),
        dict(status="ready", url=private[1].replace("127.0.0.1", "127.1") + "/search"),
        dict(status="ready", url=private[0]),
    ):
        yield 200, json.dumps(invalid), "error"

    for marker in private:
        yield 200, json.dumps(dict(status="starting", message=f"at {marker}")), "error"

    yield 200, "{", "error"
    yield 500, private[2], "error"

    encoded = json.dumps(dict(status="starting", message="á"), ensure_ascii=False)
    padded = encoded + " " * (65536 - len(encoded.encode()))
    yield 200, padded, "starting"
    yield 200, padded + " ", "error"
    yield 200, "\ufeff" + encoded, "starting"


def compare(reader, url, home, enabled, code, body, expected):
    payload = json.dumps(dict(code=code, body=body, enabled=enabled))
    (home / "search-reply.json").write_text(payload)
    with request(url, TOOLS) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("cacheable search settings")
        public = json.load(response)

    if public["provider"] != "managed" or public["status"] != expected:
        raise ValueError("unexpected managed status")

    result = subprocess.run(
        [reader], input=payload, text=True, capture_output=True, timeout=5, check=True
    )
    for value in (public, result.stdout, result.stderr):
        if any(marker in str(value) for marker in PRIVATE):
            raise ValueError("private value in output")

    status = {key: public[key] for key in ("status", "message") if key in public}
    if json.loads(result.stdout) != status:
        raise ValueError("offline search status differs from Tools")


def replay(launcher, root, home, storage, owner, *, reader, enabled):
    settings = home / "tool-settings.json"
    settings.write_text(json.dumps(dict(webSearch=enabled)))
    before = settings.read_bytes()
    preload = Path(__file__).with_suffix(".mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner=owner)
        for count, case in enumerate(cases(enabled), 1):
            compare(reader, url, home, enabled, *case)

    calls = (home / "dispatch").read_text().splitlines()
    if calls != ["PUT"] + ["GET"] * count or settings.read_bytes() != before:
        raise ValueError("unexpected search dispatch or settings write")

    return f"{count} responses matched"


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", type=Path, required=True)
    args = parser.parse_args()
    for enabled in (True, False):
        run_matrix(
            args,
            partial(replay, reader=args.reader.resolve(), enabled=enabled),
            ("json",),
        )
