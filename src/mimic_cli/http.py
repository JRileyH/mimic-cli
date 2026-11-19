"""Requests to the server (the server repo's docs/api.md): JSON in and out, the key on each
one. Only the standard library."""

import json
import urllib.error
import urllib.request
from dataclasses import dataclass, field


class ClientError(Exception):
    """The server couldn't be reached, or said no. `problems`: the texts it sent, if any."""

    def __init__(self, message: str, status: int = 0, problems: list[str] | None = None, body: dict | None = None):
        super().__init__(message)
        self.status = status
        self.problems = problems or []
        self.body = body or {}


@dataclass
class Answer:
    status: int
    headers: dict = field(default_factory=dict)
    data: bytes = b""

    def json(self) -> dict:
        return json.loads(self.data or b"{}")


@dataclass(frozen=True)
class Server:
    url: str  # "https://mimic.example.com", "http://localhost:8765"
    key: str

    def call(self, method: str, path: str, body: dict | None = None, text: str | None = None, headers: dict | None = None,
             timeout: float = 300, ok: tuple[int, ...] = ()) -> Answer:
        """One request. A status of 400 or more raises ClientError, unless it's in `ok`."""
        sent_headers = {"Authorization": f"Bearer {self.key}", "Accept": "application/json", **(headers or {})}
        data = None
        if body is not None:
            data = json.dumps(body).encode("utf-8")
            sent_headers["Content-Type"] = "application/json"
        elif text is not None:
            data = text.encode("utf-8")
            sent_headers["Content-Type"] = "application/json"
        request = urllib.request.Request(self.url + path, data=data, method=method, headers=sent_headers)
        try:
            with urllib.request.urlopen(request, timeout=timeout) as response:
                return Answer(response.status, dict(response.headers), response.read())
        except urllib.error.HTTPError as error:
            answer = Answer(error.code, dict(error.headers), error.read())
            if error.code in ok or error.code == 304:
                return answer
            raise problem_error(answer, self.url) from None
        except (urllib.error.URLError, OSError, ValueError) as error:
            raise ClientError(f"can't reach the server at {self.url}: {getattr(error, 'reason', error)}") from None

    def get(self, path: str, **options) -> dict:
        return self.call("GET", path, **options).json()

    def post(self, path: str, body: dict, **options) -> dict:
        return self.call("POST", path, body=body, **options).json()


def problem_error(answer: Answer, url: str) -> ClientError:
    try:
        body = answer.json()
    except ValueError:
        body = {}
    problems = [str(problem.get("text", "")) for problem in body.get("problems", []) if isinstance(problem, dict)]
    if answer.status == 401:
        message = f"the server at {url} wants a key: run mimic auth (mimic-server key on the server makes one)"
    else:
        message = problems[0] if len(problems) == 1 else f"the server said {answer.status}"
    return ClientError(message, answer.status, problems, body)
