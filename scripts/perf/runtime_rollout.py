"""Switch listeners across restarts of one synthetic home and verify durable state."""

import argparse
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_api import events, read, request, running, submission
from .runtime_browse import prepare
from .runtime_contract import run_id
from .runtime_fixture import ROOT
from .runtime_startup import check_ports


def titled_session(url):
    # The title fingerprint commits asynchronously after the final SSE event.
    for _ in range(100):
        session = read(url, "/api/sessions/rollback")
        if session.get("titledQuestions"):
            return session

        time.sleep(0.05)

    raise TimeoutError("title metadata never settled")


def replay(launcher, root, home):
    prepare(home, 2, 1)
    config = home / "config"
    config.write_text("CODEBERG_WEB_RUNTIME=rust\n")

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner="codeberg-d")
        with request(url, "/api/missing", status=404):
            pass

        body = submission("rollback", "plain")
        with request(url, "/api/chat", method="POST", body=body) as response:
            identifier = run_id(response)
            recorded = list(events(response))

        session = titled_session(url)
        if session["serverRunId"] != identifier or len(session["messages"]) != 2:
            raise ValueError("run was not saved before rollback")

        listing = read(url, "/api/sessions")

    config.write_text("CODEBERG_WEB_RUNTIME=node\n")
    with running(launcher, root, home) as url:
        check_ports(url, launcher)
        if read(url, "/api/sessions") != listing:
            raise ValueError("session list changed on rollback")

        after = read(url, "/api/sessions/rollback")
        if after != session:
            raise ValueError("saved answer changed on rollback")

        cursor = len(recorded) // 2
        path = f"/api/chat/rollback/stream?runId={identifier}&after={cursor}"
        with request(url, path) as response:
            if list(events(response)) != recorded[cursor:]:
                raise ValueError("stream cursor lost on rollback")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--root", type=Path, default=ROOT)
    args = parser.parse_args()

    with TemporaryDirectory() as directory:
        replay(args.launcher.resolve(), args.root.resolve(), Path(directory))

    print("Listener ownership, saved answer and cursor survived rollback")


if __name__ == "__main__":
    main()
