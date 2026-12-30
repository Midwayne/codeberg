"""Compare source admission on the unpatched and disposable registry stacks."""

import argparse
import json
import os
from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic
from urllib.parse import urlsplit

from .runtime_api import running
from .runtime_browse import OTHER
from .runtime_citations import OUTER, fixture
from .runtime_fixture import PROJECT
from .runtime_source_stream import writer
from .runtime_startup import check_ports

SOURCE = "path=sample/lib.rs&line=1"


def send(client, query, selection):
    client.putrequest("GET", "/api/source?" + query)
    client.putheader("X-Citation-Trial", "fixture")
    for project in selection:
        client.putheader("X-Codeberg-Project", project)
    client.endheaders()


def receive(client, direct):
    with client.getresponse() as response:
        marker = response.getheader("X-Citation-Probe")
        if marker != ("registry" if direct else None):
            raise ValueError(f"unexpected owner for HTTP {response.status}")

        if response.getheader("Cache-Control") != "no-store":
            raise ValueError("citation response became cacheable")

        content = response.getheader("Content-Type")
        body = response.read()
        if response.status == 200:
            body = json.loads(body)

        return response.status, content, body


def lookup(url, query, projects, status, direct=False):
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=20)) as client:
        send(client, query, projects)
        result = receive(client, direct)
        if result[0] != status:
            raise ValueError(f"expected {status}, got {result[0]} for {query}")
        return result


def deadline(url, path):
    os.mkfifo(path)
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=22)) as client:
        start = monotonic()
        send(client, "path=sample/stream.txt&line=1", [PROJECT])
        with writer(path) as stream:
            stream.write(b"first\n")
            result = receive(client, False)
            elapsed = monotonic() - start
            if result[0] != 504 or not 14 <= elapsed < 20:
                raise ValueError(
                    f"unexpected deadline {result[0]} after {elapsed:.2f}s"
                )

            print(f"deadline {elapsed:.2f}s")
            return result


def replay(launcher, root, home, candidate):
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    fixture(home)
    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner="codeberg-d")
        first = lookup(url, SOURCE, [PROJECT], 200, candidate)
        if first[2]["content"] != OUTER:
            raise ValueError("wrong initial project")

        results = [first]
        for query, projects, status in (
            (SOURCE, [PROJECT, OTHER], 404),
            (SOURCE, ["p-0000000000000003"], 404),
            (SOURCE, [], 200),
            (SOURCE + "&path=missing", [PROJECT], 200),
            (SOURCE + "&line=0", [PROJECT], 200),
            ("path=missing&line=1", [PROJECT], 404),
            ("path=&line=1", [PROJECT], 400),
            ("path=lib.rs&line=0", [PROJECT], 400),
            ("path=lib.rs&line=1.5", [PROJECT], 400),
        ):
            results.append(lookup(url, query, projects, status))

        source = home / "sample"
        original = home / "original"
        source.rename(original)
        try:
            source.symlink_to(home / "other", target_is_directory=True)
            results.append(lookup(url, SOURCE, [PROJECT], 404))
        finally:
            source.unlink(missing_ok=True)
            original.rename(source)

        results.append(deadline(url, source / "stream.txt"))
        if lookup(url, SOURCE, [PROJECT], 200, candidate) != first:
            raise ValueError("follow-up response changed")

        return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("launcher", type=Path)
    parser.add_argument("--a", type=Path, required=True)
    parser.add_argument("--b", type=Path, required=True)
    args = parser.parse_args()

    with TemporaryDirectory() as before, TemporaryDirectory() as after:
        launcher = args.launcher.resolve()
        baseline = replay(launcher, args.a.resolve(), Path(before), False)
        candidate = replay(launcher, args.b.resolve(), Path(after), True)
        for index, (left, right) in enumerate(zip(baseline, candidate, strict=True)):
            if left != right:
                raise ValueError(f"response changed at case {index}")
        print("citation admission passed")


if __name__ == "__main__":
    main()
