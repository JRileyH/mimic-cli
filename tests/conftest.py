"""Every command runs against a real mimic server on a free port, in this process. The server is
the mimic repo, installed for tests only from ../mimic (pyproject.toml, [tool.uv.sources]): this
package never imports it."""

import json
import shutil
import socket
import threading
import time
from pathlib import Path

import pytest

REPO_ROOT = Path(__file__).resolve().parent.parent
EXAMPLES = REPO_ROOT / "examples"
SAMPLE_IDS = ["character-example-barbarian", "character-example-druid"]
API_KEY = "test-key"


@pytest.fixture(autouse=True)
def library(tmp_path, monkeypatch) -> Path:
    """Every test gets its own empty library and state folder (the server's, and this command
    line's own), so none ever reads or writes your real ones."""
    folder = tmp_path / "library"
    folder.mkdir()
    monkeypatch.setenv("MIMIC_LIBRARY", str(folder))
    monkeypatch.setenv("MIMIC_STATE_DIR", str(tmp_path / "state"))
    return folder


@pytest.fixture(autouse=True)
def client_config(tmp_path, monkeypatch):
    """The command line's own settings (config.py) in the test's folder, never yours."""
    monkeypatch.setenv("XDG_CONFIG_HOME", str(tmp_path / "config"))
    monkeypatch.delenv("MIMIC_HOST", raising=False)
    monkeypatch.delenv("MIMIC_API_KEY", raising=False)


@pytest.fixture
def sample_paths() -> list[Path]:
    return [EXAMPLES / f"{sample_id}.json" for sample_id in SAMPLE_IDS]


@pytest.fixture
def project_dir(tmp_path, library, monkeypatch) -> Path:
    """A temporary working directory whose library/ (the test's library) holds copies of the
    sample characters."""
    for sample_id in SAMPLE_IDS:
        shutil.copy(EXAMPLES / f"{sample_id}.json", library)
    monkeypatch.chdir(tmp_path)
    return tmp_path


@pytest.fixture
def make_app(library, tmp_path):
    """make_app(): a mimic server app over the test's library and state folder, whose key is
    API_KEY (its hash in the state folder, as `mimic-server key` leaves it)."""
    import hashlib

    from mimic.server.app import create_app
    from mimic.server.keys import key_path
    from mimic.server.settings import Settings

    def make():
        state = tmp_path / "state"
        key_path(state).parent.mkdir(parents=True, exist_ok=True)
        key_path(state).write_text(hashlib.sha256(API_KEY.encode()).hexdigest() + "\n")
        return create_app(Settings(library=library, state=state))

    return make


class Running:
    """A real server on a free port, in this process."""

    def __init__(self, app):
        import uvicorn

        self.app = app
        sock = socket.socket()
        sock.bind(("127.0.0.1", 0))
        self.port = sock.getsockname()[1]
        self.url = f"http://127.0.0.1:{self.port}"
        self.server = uvicorn.Server(uvicorn.Config(app, log_level="warning", timeout_graceful_shutdown=1))
        self.thread = threading.Thread(target=self.server.run, kwargs={"sockets": [sock]}, daemon=True)
        self.thread.start()
        deadline = time.monotonic() + 10
        while not self.server.started and time.monotonic() < deadline:
            time.sleep(0.02)

    @property
    def state(self):
        """The server's own state (mimic's server/app.py Server)."""
        return self.app.state.server

    def request(self, method: str, path: str, body: dict | None = None) -> dict:
        import http.client

        connection = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        connection.request(method, path, body=json.dumps(body) if body is not None else None,
                           headers={"Authorization": f"Bearer {API_KEY}", "Content-Type": "application/json"})
        answer = connection.getresponse()
        data = answer.read()
        connection.close()
        return json.loads(data) if data else {}

    def stop(self):
        self.server.should_exit = True
        self.thread.join(timeout=10)


@pytest.fixture
def running(make_app):
    """running(): a real server on a free port, stopped when the test ends."""
    servers = []

    def start() -> Running:
        servers.append(Running(make_app()))
        return servers[-1]

    yield start
    for server in servers:
        server.stop()


@pytest.fixture
def served(running, monkeypatch) -> Running:
    """A real server, and the command line pointed at it (MIMIC_HOST, MIMIC_API_KEY)."""
    server = running()
    monkeypatch.setenv("MIMIC_HOST", server.url)
    monkeypatch.setenv("MIMIC_API_KEY", API_KEY)
    return server


def scripted(monkeypatch, rules: list) -> list:
    """Answer each step of a flow (steps.py) by the first rule whose fragment is in its message
    (an answer, a function of the step and what fills it in, or GoBack for Esc once), else as
    Enter does; the messages asked, in order."""
    from mimic_cli.steps import GoBack

    asked = []

    def fake_show(step, prefill, can_go_back):
        asked.append(step["message"])
        for fragment, value in rules:
            if fragment in step["message"]:
                if value is GoBack:
                    rules.remove((fragment, value))  # once
                    raise GoBack
                return value(step, prefill) if callable(value) else value
        if prefill is not None:
            return prefill
        kind = step["kind"]
        if kind in ("text", "integer", "formula", "offer"):
            return step.get("default") or ""
        if kind == "confirm":
            return step["default"]
        if kind == "select":
            return step.get("default") or step["options"][0]["value"]
        values = [option["value"] for option in step["options"]]
        return values[:step["exactly"]] if step.get("exactly") is not None else ([] if step.get("at_most") is not None else step.get("ticked", []))

    monkeypatch.setattr("mimic_cli.steps.show", fake_show)
    return asked
