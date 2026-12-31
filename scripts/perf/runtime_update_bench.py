"""Time read-only status on development launchers using disposable Linux homes."""

import json

from .runtime_api import request
from .runtime_control_bench import benchmark
from .runtime_update_listener import FLAG, STATUS


def status(url):
    with request(url, STATUS) as response:
        if response.headers.get("Cache-Control") != "no-store":
            raise ValueError("unexpected status caching")
        data = json.load(response)

    if data.get("state") != "unsupported" or data.get("current") != "dev":
        raise ValueError("this trial requires a development launcher")

    return data


def verify_owner(children, selected):
    (daemon,) = [child for child in children[1:] if child.name() == "codeberg-d"]
    if (FLAG in daemon.cmdline()) != selected:
        raise ValueError("unexpected update owner")


if __name__ == "__main__":
    benchmark(__doc__, status, verify_owner, independent=True)
