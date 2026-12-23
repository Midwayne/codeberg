"""Read training spans from the Rust backend, restricted to eligible source files."""
import json
from pathlib import Path
import subprocess

DEFINITIONS = {"function", "method", "class", "struct", "interface"}
SKIP_DIRS = {".git", "node_modules", "vendor", "third_party", "build", "dist", "target", "__pycache__"}


def source_files(root):
    """Tracked files for a git checkout, otherwise a filtered walk."""
    root = Path(root)
    try:
        out = subprocess.run(["git", "-C", str(root), "ls-files", "-z"], check=True,
                             capture_output=True).stdout.decode()
        files = [root / p for p in out.split("\0") if p]
    except (OSError, subprocess.CalledProcessError):
        files = [p for p in root.rglob("*") if p.is_file()]

    for path in sorted(files):
        rel = path.relative_to(root)
        if path.is_file() and not any(part in SKIP_DIRS or part.startswith(".") for part in rel.parts[:-1]):
            yield path


def chunk_repo(backend, repo, root, max_bytes=1_000_000):
    eligible = {p.relative_to(root).as_posix() for p in source_files(root)
                if not p.is_symlink() and p.stat().st_size <= max_bytes}
    result = subprocess.run([str(backend.resolve()), "--export-chunks", repo, str(root)],
                            stdout=subprocess.PIPE, check=True, encoding="utf-8")
    rows = (json.loads(line) for line in result.stdout.splitlines())
    return [row for row in rows if row["path"] in eligible]
