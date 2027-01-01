"""Check a cancelled turn, reuse and post-dispatch failure on the Rust pipe."""

import shutil
import sys
import tempfile
from pathlib import Path

from .runtime_execution_startup import PRELUDE, READY, check, check_starts

READER = """
import { createInterface } from 'node:readline';

for await (const line of createInterface({ input: process.stdin })) {
    const { op, id } = JSON.parse(line);
    appendFileSync(new URL('./commands', import.meta.url), op + ' ' + id + '\\n');
    const reply = (frame) => console.log(JSON.stringify({version: 1, id, ...frame}));
"""

ANSWER = """
    if (op === 'cancel') {
        reply({type: 'end', status: 'cancelled'});
    } else {
        reply({type: 'event', data: {type: 'text-delta', delta: 'sample'}});
        if (id === 2) {
            reply({type: 'event', data: {type: 'finish'}});
            reply({type: 'end', status: 'completed'});
        }
    }
"""

FIRST = ["start 1"]
CANCEL = [*FIRST, "cancel 1"]
BOTH = [*CANCEL, "start 2"]


def replay(probe, node, bundle):
    check(probe, node, bundle, True, "--turns")

    for script, commands in [
        (ANSWER, BOTH),
        ("process.exit(1);", FIRST),
        ("reply({type: 'event', id: 7, data: {type: 'start'}});", FIRST),
        ("process.stdout.write('x'.repeat(65537));", FIRST),
        (ANSWER.replace("status: 'cancelled'", "status: 'completed'"), CANCEL),
        (ANSWER.replace("status: 'cancelled'", "status: 'failed'"), CANCEL),
        ("if (op === 'cancel') break;" + ANSWER, CANCEL),
        (ANSWER.replace("type: 'finish'", "type: 'text-end'"), BOTH),
        ("if (op === 'cancel') continue;" + ANSWER, CANCEL),
    ]:
        with tempfile.TemporaryDirectory() as directory:
            fixture = Path(directory) / "worker.mjs"
            fixture.write_text(PRELUDE + READY + READER + script + "\n}")

            check(probe, node, fixture, script == ANSWER, "--turns")
            check_starts(fixture, 1)
            observed = (fixture.parent / "commands").read_text().splitlines()
            assert observed == commands, observed


if __name__ == "__main__":
    if not __debug__:
        raise RuntimeError("enable assertions")

    replay(
        Path(sys.argv[1]).resolve(), shutil.which("node"), Path(sys.argv[2]).resolve()
    )
    print("turn replay passed")
