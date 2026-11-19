"""Where the command line sends its requests, and the key it sends: a small hidden file only
you can read, ~/.config/mimic/.env (or $XDG_CONFIG_HOME/mimic/.env):

    MIMIC_HOST=https://mimic.example.com     the server (`mimic config host` sets it)
    MIMIC_API_KEY=mimic_...                   from `mimic-server key` on that server (`mimic auth` keeps it)

The same names in the environment win over the file.
"""

import os
from pathlib import Path

HOST = "MIMIC_HOST"
API_KEY = "MIMIC_API_KEY"


def config_path() -> Path:
    home = os.environ.get("XDG_CONFIG_HOME", "").strip()
    return (Path(home).expanduser() if home else Path.home() / ".config") / "mimic" / ".env"


def read_file() -> dict[str, str]:
    values = {}
    try:
        lines = config_path().read_text(encoding="utf-8").splitlines()
    except OSError:
        return values
    for line in lines:
        name, equals, value = line.strip().partition("=")
        if equals and name and not name.startswith("#"):
            values[name.strip()] = value.strip()
    return values


def setting(name: str) -> str:
    return os.environ.get(name, "").strip() or read_file().get(name, "")


def host() -> str:
    """The server's URL (no trailing slash), or "" when none is set."""
    return setting(HOST).rstrip("/")


def api_key() -> str:
    return setting(API_KEY)


def save(name: str, value: str) -> Path:
    """Set one value in the file (readable only by you), keeping the rest."""
    values = read_file()
    if value:
        values[name] = value
    else:
        values.pop(name, None)
    path = config_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(".tmp")
    descriptor = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as file:
        file.write("".join(f"{key}={item}\n" for key, item in values.items()))
    temporary.replace(path)
    return path


def masked(key: str) -> str:
    return f"{key[:6]}...{key[-4:]}" if len(key) > 12 else ("(set)" if key else "(none)")
