"""Time the paired Tools settings owner with search disabled in disposable homes."""

import json

from .runtime_api import request
from .runtime_control_bench import benchmark
from .runtime_search_contract import TOOLS

FLAG = "--tools-owner-v1"


def status(url):
    with request(url, TOOLS) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("unexpected Tools caching")
        data = json.load(response)

    if data.get("status") != "disabled" or data.get("provider") != "managed":
        raise ValueError("expected a disabled managed worker")
    return data


def verify(children, selected):
    (daemon,) = [child for child in children[1:] if child.name() == "codeberg-d"]
    (agent,) = [
        child
        for child in children[1:]
        if any(arg.endswith("/web.js") for arg in child.cmdline())
    ]
    if any((FLAG in child.cmdline()) != selected for child in (daemon, agent)):
        raise ValueError("unexpected Tools ownership")


if __name__ == "__main__":
    benchmark(__doc__, status, verify)
