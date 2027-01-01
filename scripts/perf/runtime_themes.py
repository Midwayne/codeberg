"""Check saved browser themes without a configured chat model."""

import shutil
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright

from .runtime_api import request, running
from .runtime_fixture import fixture
from .runtime_session_cases import run_cases
from .runtime_startup import check_ports
from .runtime_worker_trace import PRELOAD, workers

GENERATE = "/api/themes/generate"
THEME = {"id": "custom-sample", "label": "Sample", "palette": {"background": "#121212"}}


def revisit(page, url):
    calls = []
    page.on("request", lambda req: calls.append(urlsplit(req.url).path))
    page.goto(url + "/docs/configuration")
    page.wait_for_selector('html[data-theme="graphite"]')
    page.evaluate(
        """theme => {
        localStorage.setItem('codeberg.theme', theme.id);
        localStorage.setItem('codeberg.custom-themes', JSON.stringify([theme]));
    }""",
        THEME,
    )
    page.reload()
    page.wait_for_selector('html[data-theme="custom-sample"]', timeout=5000)
    if GENERATE in calls:
        raise ValueError("restoring a saved theme requested generation")


def replay(launcher, root, home, storage, owner):
    fixture(home)
    with running(launcher, root, home, preload=PRELOAD, demo=False) as url:
        check_ports(url, launcher, web_owner=owner)
        with sync_playwright() as playwright:
            browser = playwright.chromium.launch(
                executable_path=shutil.which("chromium")
            )
            page = browser.new_page()
            initial = workers(home)
            revisit(page, url)
            viewed = workers(home)

            with request(
                url,
                GENERATE,
                method="POST",
                headers={"Origin": "https://invalid.example"},
                body={"prompt": "Synthetic"},
                status=403,
            ):
                pass

            with request(
                url, GENERATE, method="POST", body={"prompt": "Synthetic"}, status=502
            ):
                pass

            attempted = workers(home)
            stored = page.evaluate(
                "JSON.parse(localStorage.getItem('codeberg.custom-themes'))"
            )
            if stored != [THEME]:
                raise ValueError("failed generation changed the saved theme")
            browser.close()

    return f"workers for view +{viewed-initial}, unavailable generation +{attempted-viewed}"


if __name__ == "__main__":
    run_cases(__doc__, replay, stores=("json",))
