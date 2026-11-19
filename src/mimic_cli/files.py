"""Where --out says to save what the server made: a file, or a folder for several. The
command (cli.py render) writes nothing until every file is in hand and --out fits them."""

import os
from pathlib import Path


def is_folder(out: str) -> bool:
    """`--out` names a folder: it ends in "/", is a folder already, or has no file ending."""
    return out.endswith(("/", os.sep)) or Path(out).is_dir() or Path(out).suffix == ""


def out_problem(out: str, names: list[str], output: str) -> str | None:
    """A problem with --out for files with these names (made by `output`), or None."""
    if is_folder(out) or not names:
        return None
    suffix = Path(names[0]).suffix.lower()
    if Path(out).suffix.lower() != suffix:
        return f"--out: {output} makes {suffix} files: give a path ending in {suffix}, or a folder (ending in /)"
    if len(names) > 1:
        return f"--out {out}: that's one file, and there are {len(names)} files: give a folder, e.g. --out {Path(out).with_suffix('')}/"
    return None
