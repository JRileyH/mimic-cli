"""The command line: `mimic <command> <inputs...> [options]`. Every command is a request to the
server `mimic config host` points at (the server repo's docs/api.md).

    Data
      mimic create character                  a wizard builds one, saved in your library
      mimic level-up <character>              one level up: new features, choices, what changes
      mimic edit <character>                  change what changes in a campaign (a menu of parts)
      mimic store <path> [--slug SLUG]        check a file and keep it in your library
      mimic check <inputs...>                 list every problem; exit 1 if there are any

    Output
      mimic preview <inputs...>               a live preview in the browser
      mimic render <output> <inputs...> --out PATH
                                              make an output file: mimic render cards droink --out droink.pdf

    Server
      mimic config [host <url>]               which server requests go to
      mimic auth                              keep the key for that server (mimic-server key, on it, makes one)

An input is a file of your own named by its path, or a record in your library or the built-in
data by its slug or name; then how many and the name it goes by: <ref>[:count][=name]
(common.py). Several inputs are separated by spaces, so shell globs work. Files of your own are
sent with each request (bundle.py): the server keeps them only as temporary files.
"""

import functools
import hashlib
import json
import shlex
import webbrowser
from pathlib import Path
from typing import Annotated

import typer

from mimic_cli import COMMAND_NAME
from mimic_cli import config
from mimic_cli.bundle import read_bundle
from mimic_cli.files import is_folder, out_problem
from mimic_cli.http import ClientError, Server
from mimic_cli.common import display_path, library_id, looks_like_path, slug_problem, slugify, state_dir

DATA = "Data: make and keep records"
OUTPUT = "Output: make things from records"
SERVER = "Server: where mimic runs"
INPUTS_HELP = (
    "Files: a path (ending in .json), or a slug or name from your library or the built-in data;"
    " then :count for how many, and =name for the name a creature goes by: lizardfolk.json:5, \"captain.json=Captain Ru'Kesh\"."
)
WIZARD_TYPES = ["character", "monster"]
MONSTER_HOW_TO = (
    "Monsters are written by hand for now: copy examples/monster-example-lizardfolk.json anywhere, change it, "
    f"and preview it by its path. To use it by its slug, keep it in your library: {COMMAND_NAME} store <path>."
    " The server's docs/records.md lists every field."
)

app = typer.Typer(
    add_completion=False,
    no_args_is_help=True,
    pretty_exceptions_enable=False,
    help=f"Tabletop data in, visual outputs out. Every command is: {COMMAND_NAME} <command> <inputs...> \\[options]",
)


def command(name: str, panel: str):
    """A command; a server that can't be reached or says no is an error message, not a traceback."""

    def wrap(function):
        @functools.wraps(function)
        def run(*args, **kwargs):
            try:
                return function(*args, **kwargs)
            except ClientError as error:
                if len(error.problems) > 1:
                    fail_with_list("The server said:", error.problems)
                fail(str(error))

        return app.command(name, rich_help_panel=panel)(run)

    return wrap


# ---------------------------------------------------------------------------
# Data
# ---------------------------------------------------------------------------


@command("create", DATA)
def create(
    type_name: Annotated[str, typer.Argument(metavar="TYPE", help=f"What to create: {', '.join(WIZARD_TYPES)}.", show_default=False)],
):
    """Create a record with an interactive wizard, saved in your library."""
    chosen = type_name.strip().lower()
    if chosen not in WIZARD_TYPES:
        fail(f'there\'s no wizard for "{type_name}" (available: {", ".join(WIZARD_TYPES)})')
    if chosen == "monster":
        typer.echo(MONSTER_HOW_TO)
        typer.echo("Not saved.")
        return
    done = flow("create-character")
    for saved in done["saved"]:
        if saved["id"].startswith("character-"):
            typer.echo(f"Preview it with: {COMMAND_NAME} preview {shlex.quote(saved['id'].removeprefix('character-'))}")


@command("level-up", DATA)
def level_up(
    character: Annotated[str, typer.Argument(metavar="CHARACTER", help="A character in your library: its slug or name.", show_default=False)],
):
    """Raise a character one level: offers the new features, shows every change, saves it."""
    done = flow("level-up", stored_character(character, "level up"))
    if done["saved"]:
        typer.echo(f"New cards: {COMMAND_NAME} preview {shlex.quote(character)}")


@command("edit", DATA)
def edit(
    character: Annotated[str, typer.Argument(metavar="CHARACTER", help="A character in your library: its slug or name.", show_default=False)],
):
    """Change a character: weapons, armor, spells, items, ... (a menu of parts). Saves it."""
    flow("edit", stored_character(character, "edit"))


@command("store", DATA)
def store(
    file: Annotated[str, typer.Argument(metavar="PATH", help="The file to keep: a path, ending in .json.", show_default=False)],
    slug: Annotated[str | None, typer.Option("--slug", help="Its slug in your library. Default: its name, as a slug.", show_default=False)] = None,
    force: Annotated[bool, typer.Option("--force", help="Replace a record already in your library under that slug.")] = False,
):
    """Check a file and keep it in your library, where its slug finds it from anywhere."""
    if not looks_like_path(file):
        fail(f'"{file}": give the path to a file (ending in .json). Storing a published monster, spell or item'
             " from the web by its name or a link is planned, not here yet.")
    path = Path(file).expanduser()
    shown = display_path(path)
    try:
        text = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        fail(f"{shown}: file not found")
    except (OSError, UnicodeDecodeError) as error:
        fail(f"{shown}: can't be read: {error}")
    try:
        raw = json.loads(text)
    except json.JSONDecodeError as error:
        fail_with_list("Not stored:", [f"{shown}: invalid JSON at line {error.lineno}, column {error.colno}: {error.msg}"])
    type_name = raw.get("type") if isinstance(raw, dict) else None
    if not isinstance(type_name, str) or not type_name:
        fail_with_list("Not stored:", [f'{shown}: "type" is missing: say what this file is, e.g. "type": "monster"'])
    slug = slug if slug is not None else slugify(str(raw.get("name", "")))
    problem = slug_problem(slug)
    if problem:
        fail(f'--slug "{slug}": {problem}')
    record_id = library_id(type_name, slug)
    server = connect()
    answer = server.call("PUT", f"/api/records/{record_id}", text=text, headers={} if force else {"If-None-Match": "*"}, ok=(412, 422))
    if answer.status == 412:
        fail(f"{record_id} is in your library already: give another --slug, or --force to replace it")
    if answer.status == 422:
        problems = [problem["text"] for problem in answer.json().get("problems", [])]
        if any("not by a file path" in problem for problem in problems):
            problems.append("Store each of those first and name it by its slug.")
        fail_with_list("Not stored. Fix these first:", problems)
    typer.echo(f"Stored {record_id}")
    for note in answer.json().get("notes", []):
        typer.echo(f"  Note: {note}", err=True)
    by_slug = server.post("/api/check", {"inputs": [{"ref": slug}]})
    typer.echo(f"Use it from anywhere as: {slug if by_slug['ok'] else record_id}")


@command("check", DATA)
def check(
    inputs: Annotated[list[str], typer.Argument(metavar="INPUTS", help=INPUTS_HELP, show_default=False)],
):
    """List every problem with records, the records they name, and their spells, items and forms. Exits 1 if there are any."""
    bundle, problems = read_bundle(inputs)
    result = connect().post("/api/check", bundle) if bundle["inputs"] else {"problems": [], "records_read": 0}
    problems += [problem["text"] for problem in result["problems"]]
    if problems:
        fail_with_list("Problems:", list(dict.fromkeys(problems)))
    typer.echo(f"No problems: {len(bundle['inputs'])} input(s), {result['records_read']} record(s) read.")


# ---------------------------------------------------------------------------
# Output
# ---------------------------------------------------------------------------


@command("preview", OUTPUT)
def preview(
    inputs: Annotated[list[str], typer.Argument(metavar="INPUTS", help=INPUTS_HELP, show_default=False)],
):
    """Open a live preview in the browser, a tab per output. It reloads whenever what it shows changes."""
    # Only the files need to exist here. Invalid ones still open: the page shows their problems.
    bundle, problems = read_bundle(inputs)
    if problems:
        fail_with_list("Can't preview:", problems)
    server = connect()
    remembered = PreviewsOpened(server.url)
    known = remembered.get(bundle["inputs"])
    shown = None
    if known is not None:
        answer = server.call("PUT", f"/api/previews/{known}", body=bundle, ok=(404,))
        shown = answer.json() if answer.status == 200 else None
    if shown is None:
        shown = server.post("/api/previews", bundle)
        remembered.keep(bundle["inputs"], shown["id"])
    typer.echo(shown["url"])
    if shown["open_pages"]:
        typer.echo("It's open already: that page updates by itself.", err=True)
    else:
        webbrowser.open(shown["url"])


@command("render", OUTPUT)
def render(
    output_name: Annotated[str, typer.Argument(metavar="OUTPUT", help="What to make: cards, image.", show_default=False)],
    inputs: Annotated[list[str], typer.Argument(metavar="INPUTS", help=INPUTS_HELP, show_default=False)],
    out: Annotated[str, typer.Option("--out", metavar="PATH", help="Where to write it: session.pdf; captain.png, or a folder/ for several images.", show_default=False)],
):
    """Make output files: render cards droink lizardfolk --out session.pdf; render image captain.json --out captain.png"""
    bundle, problems = read_bundle(inputs)
    if problems:
        fail_with_list("Nothing made. Fix these first:", problems)
    server = connect()
    answer = server.call("POST", "/api/renders", body={"output": output_name.strip().lower(), **bundle}, ok=(422,))
    if answer.status == 422:
        fail_with_list("Nothing made. Fix these first:", [problem["text"] for problem in answer.json()["problems"]])
    result = answer.json()
    artifacts = result["artifacts"]
    problem = out_problem(out, [artifact["name"] for artifact in artifacts], output_name)
    if problem:
        fail_with_list("Nothing made. Fix these first:", [problem])
    targets = [Path(out) / artifact["name"] for artifact in artifacts] if is_folder(out) else [Path(out)]
    downloaded = []
    for target, artifact in zip(targets, artifacts):
        headers = {"If-None-Match": f'"{_sha256(target)}"'} if target.is_file() else {}
        got = server.call("GET", artifact["url"], headers=headers)
        downloaded.append((target, None if got.status == 304 else got.data))  # 304: what's there is it already
    for target, data in downloaded:  # every file in hand before any is written
        if data is not None:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        typer.echo(display_path(target))
    typer.echo(result["summary"], err=True)
    for warning in result["warnings"]:
        typer.echo(f"  Note: {warning}", err=True)


# ---------------------------------------------------------------------------
# Server
# ---------------------------------------------------------------------------


@command("config", SERVER)
def configure(
    name: Annotated[str | None, typer.Argument(metavar="[host]", help="What to set: host.", show_default=False)] = None,
    value: Annotated[str | None, typer.Argument(metavar="[VALUE]", help="A server's URL: https://mimic.example.com.", show_default=False)] = None,
):
    """Show where requests go, or set it: mimic config host https://mimic.example.com."""
    if name is None:
        typer.echo(f"host: {config.host() or '(none)'}")
        typer.echo(f"key:  {config.masked(config.api_key())}")
        typer.echo(f"file: {display_path(config.config_path())}")
        return
    if name != "host" or value is None:
        fail("say what to set: mimic config host <url>")
    value = value.strip().rstrip("/")
    if not value.startswith(("http://", "https://")):
        fail(f'"{value}": give a URL starting with https:// (or http://)')
    path = config.save(config.HOST, value)
    typer.echo(f"host: {value} (in {display_path(path)})")
    if not config.api_key():
        typer.echo(f"Now keep its key: {COMMAND_NAME} auth", err=True)


@command("auth", SERVER)
def auth():
    """Keep the key for the server `mimic config host` points at (mimic-server key, on it, makes one)."""
    host = config.host()
    if not host:
        fail(f"no server yet. Point at yours first: {COMMAND_NAME} config host https://...")
    key = typer.prompt(f"Key for {host}", hide_input=True).strip()
    try:
        Server(host, key).get("/api", timeout=15)
    except ClientError as error:
        if error.status == 401:
            fail(f"that key doesn't work on {host}")
        fail(str(error))
    path = config.save(config.API_KEY, key)
    typer.echo(f"Key kept in {display_path(path)} (readable only by you).")


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def connect() -> Server:
    """The server requests go to: the one `mimic config host` set, with its key."""
    host = config.host()
    if not host:
        fail(f"no server yet: {COMMAND_NAME} config host <its URL>, then {COMMAND_NAME} auth")
    key = config.api_key()
    if not key:
        fail(f"no key for {host}: run {COMMAND_NAME} auth")
    return Server(host, key)


def stored_character(ref: str, doing: str) -> str:
    if looks_like_path(ref):
        fail(f"{COMMAND_NAME} {doing.replace(' ', '-')} works on a character in your library: store it first ({COMMAND_NAME} store {shlex.quote(ref)}),"
             " then name it by its slug")
    return ref


def flow(name: str, ref: str | None = None) -> dict:
    """Run a flow at the terminal; what the server said once it was done."""
    from mimic_cli.steps import run_flow

    server = connect()
    try:
        done = run_flow(server, name, ref)
    except KeyboardInterrupt:
        typer.echo("\nCancelled. Nothing was saved.")
        raise typer.Exit(1)
    except ClientError as error:
        heading = {"level-up": "Can't level up:", "edit": "Can't edit:"}.get(name, "Can't do that:")
        fail_with_list(heading, error.problems or [str(error)])
    if not done["saved"]:
        typer.echo("Not saved.")
    for saved in done["saved"]:
        typer.echo(f"Saved {saved['id']}")
    return done


class PreviewsOpened:
    """Which preview each set of inputs opened, per server, so previewing the same inputs again
    updates that page instead of opening another (the command line's state folder)."""

    def __init__(self, server_url: str):
        self.path = state_dir() / "previews-opened.json"
        self.server_url = server_url

    def _all(self) -> dict:
        try:
            return json.loads(self.path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return {}

    def _key(self, inputs: list[dict]) -> str:
        return self.server_url + " " + json.dumps(inputs, sort_keys=True)

    def get(self, inputs: list[dict]) -> str | None:
        return self._all().get(self._key(inputs))

    def keep(self, inputs: list[dict], preview_id: str) -> None:
        known = self._all()
        known[self._key(inputs)] = preview_id
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self.path.write_text(json.dumps(dict(list(known.items())[-200:])), encoding="utf-8")


def _sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def fail(message: str) -> None:
    typer.secho(f"Error: {message}", fg="red", err=True)
    raise typer.Exit(1)


def fail_with_list(heading: str, messages: list[str]) -> None:
    typer.secho(heading, fg="red", err=True)
    for message in messages:
        typer.echo(f"  {message}", err=True)
    raise typer.Exit(1)


def main() -> None:
    """Console script entry point (see [project.scripts] in pyproject.toml)."""
    try:
        app(prog_name=COMMAND_NAME)
    except ClientError as error:
        typer.secho(f"Error: {error}", fg="red", err=True)
        for problem in error.problems[1:]:
            typer.echo(f"  {problem}", err=True)
        raise SystemExit(1) from None
