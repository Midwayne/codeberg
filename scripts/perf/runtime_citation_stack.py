"""Exercise the source reader with the real private agent on disposable homes."""

import shlex
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_citation_admission import replay as admission
from .runtime_citation_bench import workload
from .runtime_citations import citation, fixture, replay
from .runtime_session_cases import stack_parser
from .runtime_shell import application, paused_agent
from .runtime_source_delete import replay as deletion
from .runtime_source_stream import replay as stream


def opt_in(root, directory):
    for name in ("agent", "backend", "scripts", "Makefile", "Cargo.toml"):
        (directory / name).symlink_to(root / name)

    target = Path("target/release/codeberg-d")
    daemon = directory / target
    daemon.parent.mkdir(parents=True)
    real = shlex.quote(str(root / target))
    daemon.write_text(f"""#!/bin/sh
if [ "$1" = "--web-socket-v1" ]; then
    set -- "$@" --source-reader-v1
fi
exec {real} "$@"
""")
    daemon.chmod(0o700)


def check_owner(launcher, root, home):
    inner = fixture(home)
    with application(launcher, root, home, None) as (url, process):
        with paused_agent(process):
            for project, path, line, expected in workload(inner):
                if citation(url, path, line, project) != expected:
                    raise ValueError("citation changed while the agent was suspended")


def compare(launcher, root, candidate):
    with TemporaryDirectory() as home:
        check_owner(launcher, candidate, Path(home))

    for check in (replay, stream, deletion):
        with TemporaryDirectory() as temp:
            home = Path(temp)
            (home / "config").write_text("CODEBERG_WEB_RUNTIME=rust\n")
            check(launcher, candidate, home, "json", "codeberg-d")

    # Neither real listener emits the disposable benchmark marker.
    with TemporaryDirectory() as before, TemporaryDirectory() as after:
        baseline = admission(launcher, root, Path(before), False)
        actual = admission(launcher, candidate, Path(after), False)
        if baseline != actual:
            raise ValueError("source errors or project selection changed")


if __name__ == "__main__":
    args = stack_parser(__doc__).parse_args()
    with TemporaryDirectory() as package:
        candidate = Path(package)
        root = args.root.resolve()
        opt_in(root, candidate)
        compare(args.launcher.resolve(), root, candidate)

    print("private citation ownership, errors, stream and deletion passed")
