"""Exercise process-wide project settings without changing the test runner's environment."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request


def check_picker(home, request):
    # A private PATH prevents the test from ever opening a real desktop dialog.
    picker = home / "zenity"
    picker.write_text("""#!/bin/sh
case "$4" in
  --filename=*/cancel/) exit 1 ;;
  --filename=*/invalid/) echo relative ;;
  *)
    : > "$CODEBERG_HOME/open"
    while [ ! -e "$CODEBERG_HOME/release" ]; do /bin/sleep 0.02; done
    printf '%s\\n' "${4#--filename=}" ;;
esac
""")
    picker.chmod(0o700)

    def pick(name, status=200):
        path = home / name
        path.mkdir(exist_ok=True)
        return request("projects/pick-directory", "POST", {"initialPath": str(path)}, status)

    name = "team's $(literal) folder"
    with ThreadPoolExecutor(max_workers=1) as pool:
        first = pool.submit(pick, name)
        try:
            for _ in range(100):
                if (home / "open").exists():
                    break
                time.sleep(0.02)
            assert (home / "open").exists()
            assert pick("cancel", 409)["code"] == "PICKER_BUSY"
        finally:
            (home / "release").touch()
        assert first.result()["path"] == str(home / name)

    assert pick("cancel") == {"cancelled": True}
    assert pick("invalid", 502)["code"] == "INVALID_DIRECTORY"


def check_projects(binary, home):
    root = home / "repo"
    root.mkdir()
    env = dict(os.environ, CODEBERG_HOME=str(home), CODEBERG_HTTP_PORT="0",
               CODEBERG_ROOTS=f"repo\t{root}", CODEBERG_VECTOR="false",
               CBERG_MODEL="inherited", CBERG_EMBED_BACKEND="invalid",
               CBERG_INDEX_BACKEND="qdrant", CBERG_VECTORDB_URL="",
               PATH=str(home), DISPLAY=":0")
    proc = subprocess.Popen([binary], env=env, stderr=subprocess.PIPE, text=True)
    try:
        address = proc.stderr.readline().strip().removeprefix("Listening on ")

        def request(route, method="GET", body=None, status=200):
            data = None if body is None else json.dumps(body).encode()
            req = urllib.request.Request(f"http://{address}/{route}", method=method,
                                         data=data, headers={"Content-Type": "application/json"})
            try:
                response = urllib.request.urlopen(req, timeout=5)
            except urllib.error.HTTPError as error:
                response = error
            with response:
                assert response.status == status, (route, response.status)
                return json.load(response)

        catalog = request("projects")
        assert not catalog["vectorsEnabled"]
        names = {t["name"] for t in request("tools")["tools"]}
        assert "find_symbol" in names and not names.intersection({"search", "hybrid_search"})

        # A missing provider URL must abort deletion before local history is lost.
        project = catalog["defaultId"]
        history = home / "projects" / project / "history"
        history.parent.mkdir(parents=True, exist_ok=True)
        history.write_text("conversation")
        request(f"projects/{project}", "DELETE", {"mode": "all"}, 500)
        assert request("projects") == catalog
        assert history.read_text() == "conversation"
        assert json.loads((home / "projects.json").read_text())["defaultId"] == project

        if sys.platform == "linux":
            check_picker(home, request)
    finally:
        proc.terminate()
        proc.wait(timeout=5)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        check_projects(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
