"""Lose a browser before and after admission to the shared Tools queue."""

import argparse
import json
from concurrent.futures import ThreadPoolExecutor, wait
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.parse import urlsplit

from .runtime_api import read
from .runtime_paired_order import HeldSearch
from .runtime_search_contract import TOOLS
from .runtime_session_cases import until
from .runtime_tools_listener import FLAGS, call, pair
from .runtime_tools_mutations import MUTATIONS
from .runtime_tools_reader import READER
from .runtime_update_listener import bridge, configuration, daemon


def disable(url, *, incomplete=False):
    client = HTTPConnection(urlsplit(url).netloc, timeout=5)
    payload = b'{"webSearch":false}'
    headers = {"Content-Type": "application/json"}
    if incomplete:
        headers["Content-Length"] = str(len(payload) + 1)

    client.request("PUT", TOOLS, payload, headers)
    return client


def verify(home, url, search):
    path = home / "tool-settings.json"
    seed = {"webSearch": True, "browserUse": True}
    initial = read(url, TOOLS, method="PUT", body=seed)
    stored = path.read_bytes()

    disable(url, incomplete=True).close()
    if read(url, TOOLS) != initial or path.read_bytes() != stored:
        raise ValueError("incomplete body changed settings")

    gate = home / "hold-disable"
    gate.touch()
    with ThreadPoolExecutor(max_workers=2) as callers:
        try:
            with closing(disable(url)):
                until((home / "disabling").exists, 2)
                if json.loads(path.read_bytes())["webSearch"] is not False:
                    raise ValueError("worker changed before persistence")

            browser = callers.submit(read, url, TOOLS)
            turn = callers.submit(call, home, "environment")
            if wait([browser, turn], timeout=0.2).done:
                raise ValueError("read escaped the admitted save after disconnect")

            expected = [("PUT", True), ("GET", True), ("PUT", False)]
            if search.calls != expected:
                raise ValueError("unexpected dispatch during disable")
        finally:
            gate.unlink()

        current = browser.result()
        status, values = turn.result()

    if (
        current["status"] != "disabled"
        or current["webSearch"]
        or not current["browserUse"]
    ):
        raise ValueError("incorrect browser snapshot")

    if (
        status != 200
        or values["CODEBERG_WEB_SEARCH_USE"] != "false"
        or values["CODEBERG_SEARXNG_URL"]
        or values["CODEBERG_BROWSER_USE"] != "true"
    ):
        raise ValueError("incorrect turn settings")

    if sorted(search.calls[len(expected) :]) != [("GET", False), ("PUT", False)]:
        raise ValueError("queued requests did not each dispatch once")


def replay(binary):
    with TemporaryDirectory() as name, bridge(
        HeldSearch, concurrent=True
    ) as search, bridge() as update:
        home = Path(name)
        search.enabled = False
        search.home = home
        command, env, api, url = configuration(binary, home, False)
        command.extend([*FLAGS, READER, MUTATIONS])

        with daemon(
            command, env, home, api, pair(search, update), (search.token, update.token)
        ):
            verify(home, url, search)

        if update.calls:
            raise ValueError("unexpected update dispatch")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    replay(parser.parse_args().binary)
    print(
        "Incomplete save ignored, admitted save serialized both reads after disconnect"
    )
