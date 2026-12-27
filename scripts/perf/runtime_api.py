"""HTTP replay on the synthetic launcher's loopback web listener only."""

import json
from contextlib import contextmanager
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from .runtime_fixture import PROJECT, browser_url, launch


@contextmanager
def running(binary, root, home, **options):
    (home / "url").unlink(missing_ok=True)
    with (home / "launcher.log").open("ab") as log:
        process = launch(binary, home, root=root, log=log, **options)
        try:
            yield browser_url(process, home)
        finally:
            process.terminate()
            if process.wait(timeout=30):
                raise RuntimeError("nonzero launcher exit")


def request(url, path, *, method="GET", body=None, status=200, headers=None):
    base = {"X-Codeberg-Project": PROJECT, "Content-Type": "application/json"}
    data = json.dumps(body).encode() if body is not None else None
    req = Request(url + path, data=data, method=method, headers=base | (headers or {}))
    try:
        response = urlopen(req, timeout=15)
    except HTTPError as error:
        response = error

    if response.status != status:
        response.close()
        raise ValueError(
            f"{method} {path} expected {status}, received {response.status}"
        )
    return response


def read(url, path, **options):
    with request(url, path, **options) as response:
        return json.load(response)


def submission(name, text):
    message = {"id": "input", "role": "user", "parts": [{"type": "text", "text": text}]}
    return {"id": name, "requestId": "first", "messages": [message]}


def events(response):
    for line in response:
        if not line.startswith(b"data: "):
            continue
        if line.strip() == b"data: [DONE]":
            return
        yield json.loads(line[6:])

    raise ValueError("event stream ended without terminal marker")
