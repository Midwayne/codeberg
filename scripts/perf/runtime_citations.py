"""Check file citation selection and line windows through both listeners."""

import json
from urllib.parse import urlencode

from .runtime_api import request, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports

INNER = "one\ntwo\nthree"
OUTER = "pub fn chunk() -> usize { 1 }\n"


def fixture(home):
    prepare(home, 1, 1)
    outer = home / "sample"
    inner = outer / "nested"
    inner.mkdir()
    (inner / "lib.rs").write_text(INNER)
    (home / "other" / "lib.rs").write_text("other")
    (outer / "outside").symlink_to(home / "other" / "lib.rs")
    (outer / "inside").symlink_to("lib.rs")
    (inner / "long.txt").write_text("x" * 70_000 + "\n" + "z\n" * 300 + "last")
    (outer / "wide.txt").write_text("a" * 70_000 + "\ntarget")

    # Explicit nested roots keep catalog order on rediscovery.
    path = home / "projects.json"
    catalog = json.loads(path.read_text())
    project = catalog["projects"][0]
    project.pop("directory")
    project["roots"].append({"key": "inner", "root": str(inner)})
    path.write_text(json.dumps(catalog))
    return inner


def seed_reference(home, path="lib.rs"):
    directory = home / "projects" / PROJECT / "learning" / "knowledge" / "flows"
    directory.mkdir(parents=True)
    timestamp = "2025-01-01T00:00:00Z"
    artifact = dict(
        id="fixture",
        title="Sample",
        category="flows",
        slug="sample",
        created_at=timestamp,
        updated_at=timestamp,
        last_verified_at=timestamp,
        repositories=["sample"],
        source_refs=[dict(repo=str(home / "sample"), path=path)],
        source_interactions=[],
        source_commits={},
        confidence="high",
        status="active",
    )
    record = directory / "sample.md"
    record.write_text(f"---\n{json.dumps(artifact)}\n---\n\nSample.\n")
    return record


def expected(repo, path, content, total, start=1, **extra):
    return dict(
        repo=repo,
        path=path,
        content=content,
        totalLines=total,
        startLine=start,
        **extra,
    )


def cases(inner):
    outer = expected("sample", "lib.rs", OUTER, 2)
    nested = expected("inner", "lib.rs", INNER, 3)
    yield "lib.rs", 1, dict(outer, alsoIn=["inner"])
    yield "./lib.rs", 3, dict(nested, alsoIn=["sample"])
    yield "lib.rs", 100, dict(outer, alsoIn=["inner"])
    yield "sample/lib.rs", 3, outer
    yield str(inner / "lib.rs"), 2, nested
    yield "inner/lib.rs", 1, nested
    yield "inside", 1, dict(outer, path="inside")
    yield "wide.txt", 2, expected("sample", "wide.txt", "target", 2, 2)
    yield "wide.txt", 1, expected("sample", "wide.txt", "a" * 65536, 2, truncated=True)
    yield "long.txt", 302, expected("inner", "long.txt", "z\n" * 200 + "last", 302, 102)
    for path in ("outside", "missing.rs", "../other/lib.rs"):
        yield path, 1, None


def workload(inner):
    for path, line, result in cases(inner):
        if result is not None:
            yield PROJECT, path, line, result

    yield OTHER, "lib.rs", 1, expected("other", "lib.rs", "other", 1)


def citation(url, path, line, project=PROJECT, status=200):
    route = "/api/source?" + urlencode({"path": path, "line": line})
    with request(url, route, headers=selected(project), status=status) as response:
        return json.load(response) if response.status == 200 else None


def replay(launcher, root, home, storage, owner):
    inner = fixture(home)
    observed = []
    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        for path, line, result in cases(inner):
            actual = citation(url, path, line, status=404 if result is None else 200)
            if actual != result:
                raise ValueError(f"citation mismatch at {path} line {line}")
            observed.append((PROJECT, path, line, actual))

        other = citation(url, "lib.rs", 1, OTHER)
        if other != expected("other", "lib.rs", "other", 1):
            raise ValueError("citation crossed projects")
        observed.append((OTHER, "lib.rs", 1, other))

        for query in ("path=", "path=lib.rs&line=0", "path=lib.rs&line=1.5"):
            with request(url, "/api/source?" + query, status=400):
                pass

    return observed


def verify(launcher, root, home, storage, owner):
    replay(launcher, root, home, storage, owner)


if __name__ == "__main__":
    run_cases(__doc__, verify, stores=("json",))
