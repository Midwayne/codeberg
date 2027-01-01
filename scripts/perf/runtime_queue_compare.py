"""Compare a stopped catalog with the set of handlers restored at launch."""

import json
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from .runtime_queues import observe, queues
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_session_rollback import contents


def compare(root, home, count):
    ids, expected = queues(root, home, count)
    before = contents(home)
    reader = root / "target/release/examples/queue_compare"
    output = subprocess.check_output([reader, home], timeout=30)
    if json.loads(output) != {"pending": expected, "failed": [ids[1]]}:
        raise ValueError("offline queue discovery missed a candidate or probe failure")

    if contents(home) != before:
        raise ValueError("offline queue discovery changed the synthetic home")
    return ids, expected


def replay(launcher, root, home, storage, owner):
    ids, expected = compare(root, home, 100)
    observe(launcher, root, home, owner, ids, expected)


if __name__ == "__main__":
    args = stack_parser(__doc__).parse_args()
    run_matrix(args, replay, stores=("json",))

    with TemporaryDirectory() as directory:
        compare(args.root.resolve(), Path(directory), 10_000)
    print("10,000 project offline scan passed")
