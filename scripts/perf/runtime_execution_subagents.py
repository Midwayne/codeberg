"""Replay the private pipe against an offline subagent fixture."""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

from .runtime_execution import check_process, run


def replay(pipe):
    pipe.send(1, "plain")
    events = pipe.finish(1, "completed")
    outputs = [e for e in events if e["type"] == "tool-output-available"]
    assert outputs, "missing subagent results"
    report = outputs[-1]["output"]["results"][0]
    assert report["status"] == "completed"
    assert report["agent_type"] == "explorer"
    assert report["report"]
    assert report["transcript"]
    check_process(pipe)

    pipe.send(2, "plain think")
    for _ in range(50):
        event = pipe.receive()["data"]
        if (
            event["type"] == "tool-output-available"
            and event["output"]["results"][0]["status"] == "running"
        ):
            break
    else:
        raise AssertionError("no running explorer")

    pipe.send(2)
    pipe.finish(2, "cancelled")
    pipe.child.stdin.close()


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("enable assertions")

    agent = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(
        dir=agent
    ) as build, tempfile.TemporaryDirectory() as home:
        subprocess.run(
            [
                "node_modules/.bin/tsup",
                "src/execution/subagent-fixture.ts",
                "--no-config",
                "--format",
                "esm",
                "--out-dir",
                build,
            ],
            cwd=agent,
            check=True,
            timeout=60,
        )

        run(Path(build) / "subagent-fixture.js", home, replay, 0)
        (path,) = Path(home).glob("context/subagents/*.json")
        transcript = json.loads(path.read_text())
        assert transcript["messages"][0]["content"] == "plain"

    print("subagent replay passed")
