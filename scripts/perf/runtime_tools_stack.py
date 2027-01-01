"""Check the matched daemon and Node owner protocol using only disposable homes."""

import argparse
import json
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, request
from .runtime_search_contract import TOOLS
from .runtime_tools_listener import FLAGS, Search, pair
from .runtime_update_listener import bridge, configuration, daemon


def verify(home, url, search):
    before = read(url, TOOLS)
    if before["browserUse"] or before["provider"] != "managed":
        raise ValueError("missing initial managed inspection")
    if search.calls != [("PUT", "/"), ("GET", "/")]:
        raise ValueError("unexpected startup dispatch")

    with request(
        url,
        TOOLS,
        method="PUT",
        body={"browserUse": True},
        headers={"Origin": "https://example.invalid"},
        status=403,
    ):
        pass

    path = home / "tool-settings.json"
    if path.exists():
        raise ValueError("cross-origin settings change")

    for enabled in (True, False):
        change = dict(browserUse=enabled, action="environment")
        result = read(url, TOOLS, method="PUT", body=change)
        if result["browserUse"] != enabled or str(home) in json.dumps(result):
            raise ValueError("private environment or incorrect save")
        if json.loads(path.read_text())["browserUse"] != enabled:
            raise ValueError("incorrect persisted preference")

    if search.calls != [("PUT", "/"), ("GET", "/"), ("PUT", "/"), ("PUT", "/")]:
        raise ValueError("unexpected delegated search calls")

    saved = path.read_bytes()
    (home / "t.sock").rename(home / "unreachable.sock")
    with request(url, TOOLS, method="PUT", body={"browserUse": True}, status=503):
        pass
    if path.read_bytes() != saved:
        raise ValueError("local write after losing the private owner")


def exercise(
    binary, script, home, search, update, check=verify, preload=None, *, daemon_flags=()
):
    command, env, api, url = configuration(binary, home, False)
    command.extend(FLAGS)
    env.update(CODEBERG_DAEMON_URL=api, CODEBERG_WEB_PORT=command[3])
    args = ["node"]
    if preload:
        args.extend(["--import", preload.as_uri()])
    args.extend([script, *command[1:3], *command[4:]])

    command.extend(daemon_flags)
    with daemon(
        command, env, home, api, pair(search, update), (search.token, update.token)
    ):
        with (home / "agent.log").open("wb") as log:
            agent = subprocess.Popen(args, env=env, stdout=log, stderr=log)
            try:
                for _ in range(200):
                    if agent.poll() is not None:
                        raise RuntimeError(
                            "agent failed before private socket readiness"
                        )
                    if command[2].is_socket():
                        break
                    time.sleep(0.05)
                else:
                    raise TimeoutError("agent socket missing")

                result = check(home, url, search)
            finally:
                agent.terminate()
                agent.wait(timeout=15)

        if update.calls or (home / "c.sock").exists():
            raise ValueError("unexpected update request or abandoned callback socket")

        return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("script", type=Path)
    args = parser.parse_args()

    with TemporaryDirectory() as name, bridge(Search) as search, bridge() as update:
        exercise(args.binary, args.script, Path(name), search, update)
    print(
        "Paired Tools startup, origin, saves, callback shutdown and owner loss passed"
    )
