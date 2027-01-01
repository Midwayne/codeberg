"""Time a first completion request, a scripted turn and repeated command reads."""

import json

from .runtime_api import request
from .runtime_commands import COMMANDS
from .runtime_control_bench import benchmark

FLAG = "--command-catalog-v1"


def commands(url):
    with request(url, COMMANDS) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("cacheable command list")
        items = json.load(response)

    if not items or len({item["trigger"] for item in items}) != len(items):
        raise ValueError("empty catalog or duplicate triggers")
    return items


def verify(children, selected):
    (daemon,) = [child for child in children[1:] if child.name() == "codeberg-d"]
    if (FLAG in daemon.cmdline()) != selected:
        raise ValueError("unexpected command reader selection")


if __name__ == "__main__":
    benchmark(__doc__, commands, verify, independent=True, reads=200)
