"""Check which listener owns the launcher lifetime in disposable installations."""

import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from urllib.request import urlopen

import psutil

from .runtime_fixture import browser_url, launch
from .runtime_session_cases import stack_parser
from .runtime_shell import application
from .runtime_startup import check_ports


def child(process, executable):
    matches = []
    for candidate in psutil.Process(process.pid).children():
        try:
            if Path(candidate.exe()).name == executable:
                matches.append(candidate)
        except psutil.NoSuchProcess:
            continue

    (match,) = matches
    return match


def lose_listener(process, daemon):
    agent = child(process, "node")
    args = daemon.cmdline()
    socket = Path(args[args.index("--web-socket-v1") + 1])

    daemon.terminate()
    try:
        status = process.wait(timeout=20)
    except subprocess.TimeoutExpired as error:
        raise RuntimeError("launcher outlived its web listener") from error

    if status == 0 or agent.is_running() or socket.parent.exists():
        raise RuntimeError("listener failure left an agent, socket or clean exit")


def check_page(url):
    with urlopen(url, timeout=5) as response:
        if response.status != 200 or not response.read():
            raise RuntimeError("browser page unavailable")


def replay(launcher, root, home, rust):
    if rust:
        (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")

    with (home / "log").open("wb") as log:
        process = launch(launcher, home, root=root, log=log, demo=False)
        try:
            url = browser_url(process, home)
            check_ports(url, launcher, web_owner="codeberg-d" if rust else "node")
            daemon = child(process, "codeberg-d")

            if rust:
                lose_listener(process, daemon)
            else:
                daemon.terminate()
                daemon.wait(timeout=10)
                check_page(url)
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=25)

    if rust:
        with application(launcher, root, home, None) as (url, _):
            check_page(url)


if __name__ == "__main__":
    args = stack_parser(__doc__).parse_args()
    for rust in (False, True):
        with TemporaryDirectory() as directory:
            replay(args.launcher.resolve(), args.root.resolve(), Path(directory), rust)
    print("listener failure cleanup passed")
