"""A bundle from files on this machine (the server repo's docs/api.md, Bundles): the inputs as typed, each file of your
own as raw text under the key you'd type it by, and what each path inside one means.

The server never reads a path: this side does. Each file's JSON is walked for strings that look
like a path (common.py looks_like_path), each is looked for from that file's folder, and a file
found there goes in the bundle too, with an entry in refs. Only files ending in .json are
followed, so a note that happens to look like a path ("/etc/hosts") never sends that file.
A path that finds nothing gets no entry: the server says it's not found, where it's written.
"""

import json
from pathlib import Path

from mimic_cli.common import InputError, display_path, looks_like_path, parse_input


def file_key(path: Path) -> str:
    """The key a file goes under: the path as you'd type it (common.py display_path)."""
    return display_path(path).replace("\\", "/")


def read_bundle(texts: list[str]) -> tuple[dict, list[str]]:
    """({"inputs", "files", "refs"}, problems): every input as typed, the files of your own they
    are or name, and every problem with the inputs or finding their files."""
    inputs = []
    files: dict[str, str] = {}
    refs: dict[str, dict[str, str]] = {}
    problems: list[str] = []
    for text in texts:
        try:
            spec = parse_input(text)
        except InputError as error:
            problems += error.messages
            continue
        ref = spec.ref
        if looks_like_path(ref):
            path = _absolute(Path(ref).expanduser(), Path.cwd())
            if not path.is_file():
                problems.append(f"{display_path(path)}: file not found")
                continue
            if path.suffix.lower() != ".json":
                problems.append(f"{display_path(path)}: a file of your own ends in .json")
                continue
            ref = _add(path, files, refs, problems)
        inputs.append({"ref": ref, "count": spec.count, "name": spec.name})
    return {"inputs": inputs, "files": files, "refs": refs}, problems


def _add(path: Path, files: dict, refs: dict, problems: list[str]) -> str:
    """Add a file and every file it names by path (each once); its key."""
    key = file_key(path)
    if key in files:
        return key
    try:
        text = path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        problems.append(f"{key}: can't be read: {error}")
        files[key] = ""
        return key
    files[key] = text
    try:
        data = json.loads(text)
    except ValueError:
        return key  # the server says where it's broken
    found = {}
    for written in _strings(data):
        written = written.strip()
        if not looks_like_path(written) or written in found:
            continue
        target = _absolute(Path(written).expanduser(), path.parent)
        if target.suffix.lower() == ".json" and target.is_file():
            found[written] = _add(target, files, refs, problems)
    if found:
        refs[key] = found
    return key


def _strings(data) -> list[str]:
    """Every string value in a JSON document, in order."""
    if isinstance(data, str):
        return [data]
    if isinstance(data, list):
        return [text for item in data for text in _strings(item)]
    if isinstance(data, dict):
        return [text for value in data.values() for text in _strings(value)]
    return []


def _absolute(path: Path, base: Path) -> Path:
    return (path if path.is_absolute() else base / path).resolve()
