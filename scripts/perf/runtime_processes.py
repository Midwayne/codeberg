"""Linux process accounting for an isolated launcher and Chromium tree."""

import json
import time
from collections import Counter
from pathlib import Path

import psutil


class Tree:
    def __init__(self, launcher, browser):
        self.launcher = psutil.Process(launcher)
        self.browser = psutil.Process(browser)
        self.labels = {}
        self.counts = Counter()

    def label(self, proc, role):
        if proc not in self.labels:
            self.counts[role] += 1
            index = self.counts[role]
            self.labels[proc] = role if index == 1 else f"{role}{index}"

        return self.labels[proc]

    def snapshot(self):
        samples = {}
        for root, name in ((self.launcher, "launcher"), (self.browser, "browser")):
            for proc in [root, *root.children(recursive=True)]:
                try:
                    if proc.status() == psutil.STATUS_ZOMBIE:
                        continue

                    role = name
                    if proc != root:
                        role = (
                            "browser_child"
                            if name == "browser"
                            else application_role(proc, root)
                        )

                    samples[self.label(proc, role)] = counters(proc)
                except (psutil.NoSuchProcess, ProcessLookupError, FileNotFoundError):
                    if proc == root:
                        raise

        return samples


def application_role(proc, root):
    if proc.ppid() == root.pid:
        return {"codeberg-d": "daemon", "node": "node"}.get(
            Path(proc.exe()).name, "helper"
        )
    return "helper"


def counters(proc):
    cpu = proc.cpu_times()
    switches = 0
    for status in Path(f"/proc/{proc.pid}/task").glob("*/status"):
        try:
            for line in status.read_text().splitlines():
                if line.startswith("voluntary_ctxt_switches:"):
                    switches += int(line.split()[1])
        except (FileNotFoundError, ProcessLookupError):
            continue
    return round(cpu.user + cpu.system, 4), proc.memory_info().rss, switches


def summarize(samples):
    names = set().union(*samples)
    result = {}
    for name in sorted(names):
        previous = samples[0].get(name, (0, 0, 0))
        cpu = switches = 0
        for sample in samples[1:]:
            if name in sample:
                current = sample[name]
                cpu += max(0, current[0] - previous[0])
                switches += max(0, current[2] - previous[2])
                previous = current

        rss = [sample.get(name, (0, 0, 0))[1] for sample in samples]
        result[name] = dict(
            cpu_s=round(cpu, 4), switches=switches, peak_rss=max(rss), final_rss=rss[-1]
        )

    for group in ("app", "chromium"):
        members = {
            name
            for name in names
            if name.startswith("browser") == (group == "chromium")
        }
        rss = [
            sum(sample[k][1] for k in members.intersection(sample))
            for sample in samples
        ]
        result[group] = dict(
            cpu_s=round(sum(result[k]["cpu_s"] for k in members), 4),
            switches=sum(result[k]["switches"] for k in members),
            peak_rss=max(rss),
            final_rss=rss[-1],
            peak_children=max(len(members.intersection(sample)) for sample in samples)
            - 1,
        )
    return result


def sample(tree, output, phase, seconds, interval, done=None):
    start = time.monotonic()
    snapshots = []
    while True:
        elapsed = time.monotonic() - start
        snapshot = tree.snapshot()
        snapshots.append(snapshot)
        record = dict(phase=phase, seconds=round(elapsed, 3), processes=snapshot)
        print(json.dumps(record, separators=(",", ":")), file=output, flush=True)
        if elapsed >= seconds or (done and done()):
            break
        time.sleep(min(seconds - elapsed, interval))

    return dict(seconds=round(elapsed, 3), usage=summarize(snapshots))
