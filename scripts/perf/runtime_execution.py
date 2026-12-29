"""Exercise only the isolated demo execution bundle with synthetic prompts."""

import json
import os
import select
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import psutil


class Pipe:
    def __init__(self, child):
        self.child = child
        self.pending = b""

    def send(self, turn, prompt=None):
        command = dict(version=1, id=turn, op="cancel")
        if prompt is not None:
            command.update(op="start", prompt=prompt)

        self.child.stdin.write(json.dumps(command).encode() + b"\n")
        self.child.stdin.flush()

    def receive(self):
        deadline = time.monotonic() + 5
        while b"\n" not in self.pending:
            stream = self.child.stdout
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([stream], [], [], remaining)[0]:
                raise TimeoutError("no reply")

            data = os.read(stream.fileno(), 65537)
            assert data, "unexpected EOF"
            self.pending += data
            assert len(self.pending.partition(b"\n")[0]) <= 65536

        line, _, self.pending = self.pending.partition(b"\n")
        reply = json.loads(line)
        assert reply.pop("version") == 1

        return reply

    def finish(self, turn, status):
        events = []
        for _ in range(512):
            reply = self.receive()
            assert reply["id"] == turn

            if reply["type"] == "end":
                assert reply["status"] == status
                return events

            assert reply["type"] == "event"
            events.append(reply["data"])

        raise AssertionError("missing terminal frame")


def check_process(pipe):
    process = psutil.Process(pipe.child.pid)
    assert not process.children()
    assert not process.net_connections(kind="inet")


def replay(pipe):
    pipe.send(1, "think")
    assert pipe.receive()["type"] == "event"
    check_process(pipe)

    pipe.send(2, "plain")
    while (reply := pipe.receive())["type"] == "event":
        assert reply["id"] == 1

    assert reply == dict(type="rejected", id=2, code="busy")
    pipe.send(1)
    pipe.finish(1, "cancelled")

    pipe.send(1, "plain")
    assert pipe.receive() == dict(type="rejected", id=1, code="stale_id")

    pipe.send(2, "chunk")
    pipe.send(1)
    events = pipe.finish(2, "completed")
    (call,) = [event for event in events if event["type"] == "tool-input-available"]
    assert call["toolName"] == "grep"
    assert call["input"]["pattern"] == "chunk"

    (result,) = [event for event in events if event["type"] == "tool-output-available"]
    assert result["toolCallId"] == call["toolCallId"]
    assert result["output"] == "fixture.ts:1:chunk"
    assert events[-1]["type"] == "finish"

    pipe.send(3, "fail")
    assert all(e["type"] != "error" for e in pipe.finish(3, "failed"))

    pipe.send(4, "plain")
    events = pipe.finish(4, "completed")
    assert sum(e["type"] == "text-delta" for e in events) > 1
    check_process(pipe)

    pipe.send(5, "think")
    assert pipe.receive()["type"] == "event"
    pipe.child.stdin.close()
    pipe.finish(5, "cancelled")


def disconnect(pipe):
    pipe.child.stdout.close()
    pipe.send(1, "plain")


def invalid(pipe):
    pipe.child.stdin.write(b"private-invalid-input\n")
    pipe.child.stdin.flush()


def oversized(pipe):
    pipe.child.stdin.write(b"x" * 65537)
    pipe.child.stdin.flush()


def run(bundle, home, scenario, expected):
    env = dict(PATH=os.environ["PATH"], HOME=home, CODEBERG_DEMO_DELAY_MS="5")
    if scenario:
        env["CODEBERG_DEMO_AGENT"] = "1"

    with subprocess.Popen(
        ["node", bundle],
        cwd=home,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    ) as child:
        try:
            pipe = Pipe(child)
            if scenario:
                assert pipe.receive() == dict(type="ready")
                scenario(pipe)

            assert child.wait(timeout=3) == expected
            if not child.stdout.closed:
                assert not pipe.pending and not child.stdout.read()

            assert not child.stderr.read()
        finally:
            if child.poll() is None:
                child.kill()


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("enable assertions")

    entry = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory() as home:
        run(entry, home, replay, 0)

        for scenario in (None, disconnect, invalid, oversized):
            run(entry, home, scenario, 1)

        assert not list(Path(home).iterdir())

    print("execution replay passed")
