"""Compare the local store with the isolated daemon reader in disposable homes."""

from .runtime_control_bench import benchmark
from .runtime_tools_bench import status, verify
from .runtime_tools_reader import READER


def verify_reader(children, selected):
    verify(children, selected)
    (daemon,) = [child for child in children[1:] if child.name() == "codeberg-d"]
    if (READER in daemon.cmdline()) != selected:
        raise ValueError("unexpected browser Tools reader")


if __name__ == "__main__":
    benchmark(__doc__, status, verify_reader, independent=True, reads=500)
