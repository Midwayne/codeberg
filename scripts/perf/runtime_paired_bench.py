"""Compare consecutive Tools and update status reads on disposable development builds."""

from .runtime_control_bench import benchmark
from .runtime_paired_updates import PAIRED
from .runtime_tools_bench import status as tools
from .runtime_tools_reader_bench import verify_reader
from .runtime_update_bench import status as updates
from .runtime_update_check import FLAG as CHECK
from .runtime_update_restart import FLAG as RESTART


def status(url):
    return tools(url), updates(url)


def verify(children, selected):
    verify_reader(children, selected)
    (daemon,) = [child for child in children[1:] if child.name() == "codeberg-d"]
    if any((flag in daemon.cmdline()) != selected for flag in (PAIRED, CHECK, RESTART)):
        raise ValueError("unexpected update selection")

    if selected:
        for child in children[1:]:
            if any(
                key.startswith(("CODEBERG_UPDATE_CONTROL_", "CODEBERG_SEARCH_CONTROL_"))
                for key in child.environ()
            ):
                raise ValueError("private control environment reached child")


if __name__ == "__main__":
    benchmark(__doc__, status, verify, independent=True, reads=200)
