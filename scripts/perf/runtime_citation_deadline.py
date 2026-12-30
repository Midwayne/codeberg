"""Withhold a completed registry read and reject a second dispatch to Node."""

from contextlib import closing
from http.client import HTTPConnection
from pathlib import Path
from tempfile import TemporaryDirectory
from time import monotonic
from urllib.parse import urlsplit

from .runtime_api import running
from .runtime_citation_admission import SOURCE, deadline, lookup, receive
from .runtime_citations import fixture
from .runtime_fixture import PROJECT
from .runtime_session_cases import stack_parser
from .runtime_startup import check_ports


def delayed(url):
    headers = {
        "X-Codeberg-Project": PROJECT,
        "X-Citation-Trial": "fixture",
        "X-Delay-Citation": "true",
    }
    with closing(HTTPConnection(urlsplit(url).netloc, timeout=22)) as client:
        start = monotonic()
        client.request("GET", "/api/source?" + SOURCE, headers=headers)
        result = receive(client, False)
        elapsed = monotonic() - start

    if result[0] != 504 or not 14 <= elapsed < 20:
        raise ValueError(f"unexpected direct deadline {result[0]} after {elapsed:.2f}s")

    print(f"direct deadline {elapsed:.2f}s")
    return result


def replay(launcher, root, home):
    (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
    fixture(home)
    preload = Path(__file__).with_name("runtime_source_cancel.mjs")
    with running(launcher, root, home, preload=preload) as url:
        check_ports(url, launcher, web_owner="codeberg-d")
        first = lookup(url, SOURCE, [PROJECT], 200, True)

        gate = home / "hold-source"
        gate.touch()
        try:
            direct = delayed(url)
        finally:
            gate.unlink()
            if (home / "reading").exists():
                raise ValueError(
                    "Node started a second read after the registry deadline"
                )

        if lookup(url, SOURCE, [PROJECT], 200, True) != first:
            raise ValueError("follow-up citation changed")

        if direct != deadline(url, home / "sample" / "stream.txt"):
            raise ValueError("direct and delegated timeout responses differ")


if __name__ == "__main__":
    args = stack_parser(__doc__).parse_args()
    with TemporaryDirectory() as tmp:
        replay(args.launcher.resolve(), args.root.resolve(), Path(tmp))
