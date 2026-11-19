"""Inputs as typed, slugs, and paths as messages show them. The server has its own copy of the
same rules (mimic's src/mimic/common.py): keep the two in step.

    parse_input()       "<ref>[:count][=name]", as typed: lizardfolk.json:5, "captain.json=Captain Ru'Kesh"
    looks_like_path()   whether a ref is a path (a file of your own) or a slug or name
    slugify(), slug_problem(), library_id()
    display_path()      a path as messages show it
    state_dir()         where the command line keeps its own state (which previews it opened)

Inputs as typed: split once on the first "=": everything after it is the name (it can hold
":" and "="). Then a trailing ":<count>" comes off what's left; a ":" can't be in a slug, so a
":" followed by anything without a "/" is a count, and a count that isn't a whole number above
0 is a problem.
"""

import os
import re
import unicodedata
from dataclasses import dataclass
from pathlib import Path

SLUG_PATTERN = re.compile(r"[a-z0-9][a-z0-9_-]*")
STATE_ENV = "MIMIC_STATE_DIR"


class InputError(ValueError):
    """Problems with inputs as typed: `messages`, one each."""

    def __init__(self, messages: list[str]):
        super().__init__("\n".join(messages))
        self.messages = messages


@dataclass(frozen=True)
class InputSpec:
    """One input as typed: "lizardfolk.json:5"."""

    ref: str
    count: int = 1
    name: str = ""  # the name it goes by: a monster under a name is an NPC


def parse_input(text: str) -> InputSpec:
    """ "lizardfolk.json:5=Scout" -> InputSpec("lizardfolk.json", 5, "Scout"). Raises InputError."""
    ref, equals, name = text.partition("=")
    name = name.strip()
    if equals and name == "":
        raise InputError([f'"{text}": nothing after "=": give the name it goes by, or leave the "=" off'])
    count = 1
    head, colon, tail = ref.rpartition(":")
    if colon and "/" not in tail:
        tail = tail.strip()
        if not tail.isdigit() or int(tail) < 1:
            raise InputError([f'"{text}": the count after ":" should be a whole number above 0, not "{tail}"'])
        ref, count = head, int(tail)
    ref = ref.strip()
    if ref == "":
        what = "whose stat block the name goes on" if equals else "which file"
        raise InputError([f'"{text}": no file: say {what}, e.g. "captain.json=Captain Ru\'Kesh"'])
    return InputSpec(ref, count, name)


def looks_like_path(ref: str) -> bool:
    """A path ends in ".json", or starts with "/", "./", "../" or "~/". A "/" alone doesn't make
    one: "Enlarge/Reduce" is a spell's name."""
    ref = ref.strip()
    return ref.lower().endswith(".json") or ref.startswith(("/", "./", "../", "~/"))


def library_id(type_name: str, slug: str) -> str:
    """"monster", "lizardfolk" -> "monster-lizardfolk": a record's id in the library."""
    return f"{type_name}-{slug}"


def slugify(name: str) -> str:
    """"Éowyn the Bold" -> "eowyn-the-bold"."""
    # Split accented letters into letter + accent, then drop anything non-ASCII.
    ascii_name = unicodedata.normalize("NFKD", name).encode("ascii", "ignore").decode("ascii")
    slug = re.sub(r"[^a-z0-9]+", "-", ascii_name.lower())
    return slug.strip("-")


def slug_problem(slug: str) -> str | None:
    """Return a message if the slug is not usable in a file name, else None."""
    if slug == "":
        return "the slug can't be empty"
    if not SLUG_PATTERN.fullmatch(slug):
        return "use lowercase letters, digits, '-' or '_' (starting with a letter or digit)"
    return None


def display_path(path: Path) -> str:
    """A path as messages show it: relative to the current folder when it's inside it, else
    from your home folder (~/...), else in full."""
    resolved = path.resolve()
    try:
        return str(resolved.relative_to(Path.cwd().resolve()))
    except ValueError:
        pass
    try:
        return str(Path("~") / resolved.relative_to(Path.home().resolve()))
    except ValueError:
        return str(path)


def state_dir() -> Path:
    """Where the command line keeps its own state: $MIMIC_STATE_DIR, else $XDG_STATE_HOME/mimic,
    else ~/.local/state/mimic. Never your files."""
    configured = os.environ.get(STATE_ENV, "").strip()
    if configured:
        return Path(configured).expanduser()
    state_home = os.environ.get("XDG_STATE_HOME", "").strip()
    return (Path(state_home).expanduser() if state_home else Path.home() / ".local" / "state") / "mimic"
