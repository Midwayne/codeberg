"""Compare skill summaries across project switches and filesystem edits."""

import json
import subprocess
from functools import partial
from pathlib import Path

from .runtime_api import read, running
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_projects import selected
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports


def summary(name, description, scope="global", enabled=True):
    return dict(name=name, description=description, scope=scope, enabled=enabled)


def document(root, folder, text):
    file = root / "skills" / folder / "SKILL.md"
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(text)
    return file


def seed(home):
    project = home / "projects" / PROJECT
    document(home / ".agents", "shared", "User")
    document(home, "shared", "Global")
    document(project, "local", "---\nname: shared\ndescription: Project\n---\n")
    (project / "skills-disabled.json").write_text('{"disabled":["shared", 42]}')

    document(home, "fallback", "# Heading\n\nBody\n text\n\nOther paragraph")
    document(home, "a/b/c/d/deep", "At limit")
    document(home, "a/b/c/d/e/hidden", "Too deep")
    document(home, "alias", "---\nname: &n hidden\ndescription: *n\n---\nFallback")
    document(
        home,
        "yaml",
        "\ufeff---\r\nname: Zebra\r\ndescription: >-\r\n  One\r\n  two\r\n---\r\n",
    )
    document(home, "empty", "# Only heading")
    document(home / "sample", "repository", "Outside roots")
    for ignored in ("build", "dist", ".git", "node_modules"):
        document(home, ignored, "Ignored")

    target = document(home / "outside", "link", "Outside")
    skills = home / "skills"
    (skills / "dir-link").symlink_to(target.parent)
    (skills / "file-link").mkdir()
    (skills / "file-link" / "SKILL.md").symlink_to(target)

    secret = document(home, "private", "Unreadable")
    secret.chmod(0)
    try:
        secret.read_bytes()
    except PermissionError:
        return
    raise RuntimeError("run without privileges to test permission denial")


def scenarios(home):
    project = home / "projects" / PROJECT
    override = project / "skills" / "local" / "SKILL.md"
    disabled = project / "skills-disabled.json"
    common = summary("shared", "Global")
    personal = summary("shared", "Project", "project", False)
    fallback = summary("fallback", "Body text")
    deep = summary("deep", "At limit")

    def listing(shared):
        return [
            summary("alias", "Fallback"),
            deep,
            fallback,
            shared,
            summary("Zebra", "One two"),
        ]

    yield PROJECT, listing(personal)
    yield OTHER, listing(common)

    disabled.write_text("invalid")
    override.unlink()
    yield PROJECT, listing(common)

    (home / "skills" / "shared" / "SKILL.md").unlink()
    yield PROJECT, listing(summary("shared", "User"))


def compare(reader, home, project, expected):
    result = subprocess.check_output(
        [reader, home, home / "projects" / project, "en-US"], timeout=10
    )
    if json.loads(result) != expected:
        raise ValueError(f"{project}: Rust returned {result!r} instead of {expected!r}")


def replay(launcher, root, home, storage, owner, *, reader=None):
    prepare(home, 1, 1)
    seed(home)

    with running(launcher, root, home) as url:
        check_ports(url, launcher, web_owner=owner)
        for project, expected in scenarios(home):
            actual = read(url, "/api/extensions", headers=selected(project))["skills"]
            if actual != expected:
                raise ValueError(f"{project}: {actual!r} != {expected!r}")

            if reader:
                compare(reader, home, project, actual)


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--reader", type=Path)
    args = parser.parse_args()
    run_matrix(args, partial(replay, reader=args.reader), stores=("json",))
