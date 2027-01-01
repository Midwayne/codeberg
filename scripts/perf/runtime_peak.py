"""Sample simultaneous resident bytes in the launcher's process tree."""

from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from threading import Event

import psutil


def resident(root):
    total = root.memory_info().rss
    for child in root.children(recursive=True):
        try:
            total += child.memory_info().rss
        except psutil.NoSuchProcess:
            continue
    return total


def peak(root, done):
    maximum = resident(root)
    while not done.wait(0.02):
        maximum = max(maximum, resident(root))
    return maximum


@contextmanager
def monitor(pid, output):
    if output is None:
        yield
        return

    done = Event()
    with ThreadPoolExecutor(max_workers=1) as pool:
        measurement = pool.submit(peak, psutil.Process(pid), done)
        try:
            yield
        finally:
            done.set()
        output["app_peak_rss"] = measurement.result()
