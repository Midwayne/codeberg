"""Project deletion must respect a source read blocked after HTTP disconnect."""

import array
import errno
import fcntl
import os
import termios

from .runtime_api import read, request, running
from .runtime_citations import OUTER, citation, fixture
from .runtime_fixture import PROJECT
from .runtime_session_cases import run_cases, until
from .runtime_source_stream import pending
from .runtime_startup import check_ports


def drained(stream):
    count = array.array("i", [0])
    fcntl.ioctl(stream.fileno(), termios.FIONREAD, count)
    return count[0] == 0


def remove(url, expected):
    return read(
        url,
        f"/api/projects/{PROJECT}",
        method="DELETE",
        body={"mode": "index"},
        status=expected,
    )


def require_busy(url):
    busy = remove(url, 409)
    if busy.get("code") != "PROJECT_BUSY":
        raise ValueError("expected the daemon deletion gate")


def replay(launcher, root, home, storage, owner):
    fixture(home)
    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        path = home / "sample" / "stream.txt"
        os.mkfifo(path)

        with pending(url, path) as (client, stream):
            stream.write(b"first\n")
            until(lambda: drained(stream))
            remove(url, 409)

            client.close()
            # Once the web handler exits, the daemon must still report the blocked read.
            until(lambda: remove(url, 409).get("code") == "PROJECT_BUSY", seconds=3)

            read(url, "/api/project/retry", method="POST")
            require_busy(url)

            offline = home / "offline"
            path.parent.rename(offline)
            try:
                with request(url, "/api/project/status", status=503):
                    pass
                require_busy(url)
            finally:
                offline.rename(path.parent)

        until(lambda: drained_reader(path))
        if citation(url, "sample/lib.rs", 1)["content"] != OUTER:
            raise ValueError("blocked deletion changed project access")

        result = remove(url, 200)
        if any(p["id"] == PROJECT for p in result["projects"]):
            raise ValueError("project remained after reading stopped")

        citation(url, "sample/lib.rs", 1, status=404)


def drained_reader(path):
    try:
        fd = os.open(path, os.O_WRONLY | os.O_NONBLOCK)
    except OSError as error:
        if error.errno == errno.ENXIO:
            return True
        raise

    os.close(fd)
    return False


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
