"""Use one paired handoff for Tools and updates without a live launcher."""

import argparse
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import read, request
from .runtime_search_contract import TOOLS
from .runtime_tools_listener import FLAGS, pair
from .runtime_tools_mutations import MUTATIONS
from .runtime_tools_reader import READER, Search
from .runtime_update_check import Control, FLAG as CHECK
from .runtime_update_listener import IDLE, STATUS, bridge, configuration, daemon
from .runtime_update_restart import FLAG as RESTART, verify

PAIRED = "--paired-updates-v1"


def masked(url, search, update):
    for server in (search, update):
        for value in (server.token, f"http://127.0.0.1:{server.server_port}"):
            search.reply = 200, json.dumps(dict(status="disabled", message=value))
            snapshot = read(url, TOOLS)
            if snapshot["status"] != "error" or value in str(snapshot):
                raise ValueError("unsafe search message")

            update.reply = 200, json.dumps(IDLE | dict(message=value)).encode()
            result = read(url, STATUS + "/check", method="POST", body={}, status=503)
            if value in str(result):
                raise ValueError("unsafe update message")

            update.reply = 409, value.encode()
            failure = read(url, STATUS + "/restart", method="POST", body={}, status=409)
            if failure != {"error": "No update is ready yet."}:
                raise ValueError("unsafe restart refusal")


def exercise(binary, flags):
    with TemporaryDirectory() as name, bridge(Search) as search, bridge(
        Control
    ) as update:
        home = Path(name)
        search.home = home
        search.enabled = False
        search.reply = None
        command, env, api, url = configuration(binary, home, False)
        command.extend([*FLAGS, READER, MUTATIONS])
        command.extend(flags)

        with daemon(
            command, env, home, api, pair(search, update), (search.token, update.token)
        ):
            state = read(url, TOOLS, method="PUT", body={"browserUse": True})
            if not state["browserUse"] or search.calls != [("PUT", False)]:
                raise ValueError("unexpected Tools dispatch")

            if not flags:
                with request(url, STATUS, status=503):
                    pass
                if update.calls:
                    raise ValueError("paired update dispatch after rollback")
                return

            if RESTART not in flags:
                if read(url, STATUS) != IDLE:
                    raise ValueError("paired status unavailable")
                with request(url, STATUS + "/restart", method="POST", status=503):
                    pass

                update.reply = 200, json.dumps(IDLE).encode()
                expected = 200 if CHECK in flags else 503
                with request(url, STATUS + "/check", method="POST", status=expected):
                    pass
                calls = ["/", ("/check", b"")] if CHECK in flags else ["/"]
                if update.calls != calls:
                    raise ValueError("paired flags enabled an unselected action")
                return

            verify(update, url, api)
            if read(url, STATUS) != IDLE or update.calls[-1] != "/":
                raise ValueError("incorrect paired status")

            before = len(update.calls)
            masked(url, search, update)
            if update.calls[before:] != [("/check", b""), ("/restart", b"")] * 4:
                raise ValueError("unexpected paired dispatch")
            if search.calls != [("PUT", False)]:
                raise ValueError("updates changed the worker")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    for flags in ([PAIRED], [PAIRED, CHECK], [PAIRED, CHECK, RESTART], []):
        exercise(args.binary, flags)
    print("Paired Tools, updates, cross-service masking and rollback passed")
