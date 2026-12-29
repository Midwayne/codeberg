"""Check project-local canvas polling with identical chat names and revisions."""

import json
from time import monotonic

from .runtime_api import events, read, request, running, submission
from .runtime_browse import OTHER, prepare
from .runtime_fixture import PROJECT
from .runtime_matrix import convert_store
from .runtime_projects import selected
from .runtime_session_cases import run_matrix, stack_parser
from .runtime_startup import check_ports
from .runtime_worker_trace import PRELOAD, workers

SCENE = "/api/canvas/scene?chat=seed"


def seed(home, project, color):
    folder = home / "projects" / project / "canvas"
    folder.mkdir()
    (folder / "settings.json").write_text('{"enabled":true}')
    scene = dict(
        type="excalidraw",
        version=2,
        source="codeberg",
        name="chat-seed",
        elements=[],
        files={},
        appState={"viewBackgroundColor": color},
        revision=1,
        updatedAt="2026-01-01T00:00:00.000Z",
    )
    (folder / "chat-seed.excalidraw").write_text(json.dumps(scene))
    return scene


def generate(url):
    body = submission("diagram", "plain")
    body["messages"][0]["metadata"] = {"codeberg": {"diagram": True}}
    with request(url, "/api/chat", method="POST", body=body) as response:
        kinds = [event["type"] for event in events(response)]
        if "finish" not in kinds or "error" in kinds:
            raise ValueError(f"unexpected demo events: {kinds}")


def replay(launcher, root, home, storage, owner):
    sessions = prepare(home, 1, 1)
    if storage == "sqlite":
        for session in sessions:
            original = session.parent.with_name("original")
            session.parent.rename(original)
            convert_store(root, home, storage, original, session.parent)

    first = seed(home, PROJECT, "#112233")
    second = seed(home, OTHER, "#ffffff")

    with running(launcher, root, home, preload=PRELOAD) as url:
        check_ports(url, launcher, web_owner=owner)
        initial = workers(home)
        started = monotonic()
        with request(url, SCENE) as response:
            tag = response.headers["ETag"]
            if not tag or json.load(response) != first:
                raise ValueError("incorrect initial scene")

        condition = {"If-None-Match": tag}
        with request(url, SCENE, headers=condition, status=304) as response:
            if response.read():
                raise ValueError("unchanged scene poll returned a body")

        if read(url, SCENE, headers=condition | selected(OTHER)) != second:
            raise ValueError("second project returned the first scene")

        view_ms = (monotonic() - started) * 1000
        viewed = workers(home)
        started = monotonic()
        generate(url)
        turn_ms = (monotonic() - started) * 1000
        generated = workers(home)

        changed = first | {"appState": {"viewBackgroundColor": "#abcdef"}}
        updated = read(url, SCENE, method="POST", body=changed)
        if updated["revision"] != 2 or read(url, SCENE, headers=condition) != updated:
            raise ValueError("edited scene did not invalidate the cached revision")

        with request(url, SCENE, method="POST", body=changed, status=409):
            pass

    with running(launcher, root, home) as url:
        if (
            read(url, SCENE) != updated
            or read(url, SCENE, headers=selected(OTHER)) != second
        ):
            raise ValueError("restart lost or mixed saved scenes")

    return (
        f"workers at startup {initial}, viewing +{viewed-initial} in {view_ms:.1f}ms, "
        f"demo turn +{generated-viewed} in {turn_ms:.1f}ms"
    )


if __name__ == "__main__":
    parser = stack_parser(__doc__)
    parser.add_argument("--sqlite-only", action="store_true")
    args = parser.parse_args()
    run_matrix(args, replay, ("sqlite",) if args.sqlite_only else ("json", "sqlite"))
