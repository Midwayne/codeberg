"""Deterministic embedding worker for performance benchmarks.

Speaks the binary protocol of scripts/embedding_worker.py without a model:
each text becomes a hashed bag of identifier tokens, so a query shares
dimensions with bodies that mention the same words. Inference cost is
simulated with $CBERG_BENCH_EMBED_MS (milliseconds per text, default 0) so
benchmarks isolate the daemon's own work unless a model-like delay is wanted.
"""

import os
import re
import struct
import sys
import time
import zlib

DIMENSIONS = int(os.environ.get("CBERG_BENCH_EMBED_DIM", "384"))
DELAY = float(os.environ.get("CBERG_BENCH_EMBED_MS", "0")) / 1000
TOKEN = re.compile(rb"[A-Za-z_][A-Za-z0-9_]{2,}")


def exact(n):
    data = sys.stdin.buffer.read(n)

    if len(data) != n:
        raise EOFError()

    return data


def vector(text):
    values = [0.0] * DIMENSIONS
    values[0] = 1.0

    for token in TOKEN.findall(text[:4096]):
        values[zlib.crc32(token.lower()) % DIMENSIONS] += 1.0

    return values


def serve():
    task_protocol = os.environ.get("CBERG_EMBED_BACKEND") in (
        "sentence-transformers",
        "gemma-mlx",
    )
    row = struct.Struct(f"={DIMENSIONS}f")

    sys.stdout.buffer.write(b"READY %d\n" % DIMENSIONS)
    sys.stdout.buffer.flush()

    while header := sys.stdin.buffer.read(4):
        count = struct.unpack("=I", header)[0]

        if task_protocol:
            count &= 0x7FFFFFFF

        texts = [exact(struct.unpack("=I", exact(4))[0]) for _ in range(count)]

        if DELAY:
            time.sleep(DELAY * count)

        for text in texts:
            sys.stdout.buffer.write(row.pack(*vector(text)))

        sys.stdout.buffer.flush()


if __name__ == "__main__":
    serve()
