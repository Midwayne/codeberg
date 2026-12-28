"""Replay ordered requests over the private agent pipe."""

import json
import subprocess


def check_worker(capabilities):
    version = capabilities.get("agent_worker")
    if (
        capabilities.get("backend") != "rust"
        or type(version) is not int
        or version != 1
    ):
        raise ValueError("requires Rust agent_worker version 1")


def worker_replies(binary, directory, operations):
    def invoke(flag, data=""):
        return subprocess.run(
            [binary, flag],
            input=data,
            text=True,
            check=True,
            cwd=directory,
            stdout=subprocess.PIPE,
            timeout=15,
        ).stdout

    check_worker(json.loads(invoke("--capabilities")))

    wire = "".join(json.dumps(op) + "\n" for op in operations)
    replies = invoke("--agent-worker", wire).splitlines()

    return [json.loads(line) for line in replies]


def worker(binary, directory):
    meta = {"id": "seed", "updatedAt": 1}
    listing = {"op": "list"}
    save = {
        "op": "save",
        "id": "seed",
        "meta": meta,
        "title": "seed",
        "count": 0,
        "changes": [],
    }
    operations = [listing, save, save, {"op": "unknown"}, listing]
    if worker_replies(binary, directory, operations) != [
        {"value": []},
        {"value": None},
        {"error": "chat changed during save, reload before retrying"},
        {"error": "unknown operation"},
        {"value": [meta]},
    ]:
        raise ValueError("worker reply order or envelope changed")
