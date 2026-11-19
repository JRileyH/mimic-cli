"""Running a flow (the server repo's docs/api.md, Flows) at the terminal: each step the server sends, asked with
questionary. Esc goes back a question (the last answer is dropped and the rest sent again);
an answer you gave before fills its question in when it comes round again (by its key).
What can be checked here (a number's range, how many to tick) is checked as you type; the
rest (formulas, slugs, ...) by the server after Enter, and then the question is asked again
with what you typed and why it didn't do.

show() is the one function that talks to the terminal: tests swap it for scripted answers.
"""

import json
import sys

import questionary
from prompt_toolkit.key_binding import KeyBindings, merge_key_bindings

from mimic_cli.http import ClientError, Server


class GoBack(Exception):
    """Esc: go back a question."""


def run_flow(server: Server, flow: str, ref: str | None = None) -> dict:
    """Ask every step of a flow; what the server says once it's done (saved, changes). Raises
    ClientError for a problem before the first question, KeyboardInterrupt for Ctrl-C."""
    answers: list[dict] = []
    remembered: dict[str, object] = {}  # by key: fills a question in when it comes round again
    tokens: dict = {}  # base_etag and fingerprint, from the first step on
    rejected: tuple[str, object] | None = None  # (why, what you typed): the question again
    while True:
        body = {"input": {"ref": ref} if ref is not None else None, "answers": answers, **tokens}
        answer = server.call("POST", f"/api/flows/{flow}", body=body, ok=(409, 412, 422))
        got = answer.json()
        if answer.status == 412:
            print_said([{"kind": "say", "text": f"{_first(got)} Starting again; Enter keeps the answers you gave."}])
            answers, tokens = [], {}
            continue
        if answer.status == 409:
            answers = answers[:got["step"]["index"]]
            continue
        if answer.status == 422:
            if not got.get("step"):
                raise ClientError(_first(got), 422, [problem["text"] for problem in got.get("problems", [])], got)
            step = got["step"]
            answers = answers[:step["index"]]
            typed = remembered.get(_key(step))
            rejected = (_first(got), typed)
            continue
        if got.get("done"):
            print_said(got.get("said", []))
            return got
        print_said(got["said"])
        tokens = {"base_etag": got.get("base_etag"), "fingerprint": got["fingerprint"]}
        step = got["step"]
        why, typed = rejected if rejected is not None else (None, None)
        rejected = None
        if why:
            questionary.print(f"  {why}", style="fg:ansired", file=sys.stdout)
        try:
            value = show(step, typed if why else remembered.get(_key(step)), can_go_back=bool(answers))
        except GoBack:
            answers = answers[:-1]
            continue
        remembered[_key(step)] = value
        answers = answers + [{"key": step["key"], "value": value}]


def print_said(said: list[dict]) -> None:
    for line in said:
        if line["kind"] == "section":
            # file= so it prints to the current stdout (prompt_toolkit otherwise keeps the first one it saw).
            questionary.print(f"\n-- {line['text']} --", style="bold", file=sys.stdout)
        else:
            print(line["text"])


def show(step: dict, prefill, can_go_back: bool):
    """Ask one step at the terminal; the answer as the API takes it."""
    kind = step["kind"]
    message = step["message"]
    label = message if message.endswith(("?", ":")) else f"{message}:"  # the server sends it bare
    if kind in ("text", "integer", "formula"):
        default = prefill if isinstance(prefill, str) else (step.get("default") or "")
        question = questionary.text(label, default=default, validate=lambda raw: _integer_problem(raw, step) if kind == "integer" else True)
    elif kind == "offer":
        default = prefill if isinstance(prefill, str) else ""
        question = questionary.text(f"{message} (Y/n/e)", default=default, validate=_offer_problem)
    elif kind == "confirm":
        question = questionary.confirm(label, default=prefill if isinstance(prefill, bool) else bool(step.get("default", True)))
    elif kind == "select":
        values = [option["value"] for option in step["options"]]
        default = prefill if prefill in values else (step.get("default") if step.get("default") in values else None)
        question = questionary.select(label, choices=[questionary.Choice(option["label"], value=option["value"]) for option in step["options"]],
                                      default=default)
    elif kind == "checkbox":
        ticked = prefill if isinstance(prefill, list) else step.get("ticked", [])
        question = questionary.checkbox(
            label, choices=[questionary.Choice(option["label"], value=option["value"], checked=option["value"] in ticked) for option in step["options"]],
            validate=lambda picked: _checkbox_problem(picked, step))
    else:
        raise ClientError(f"the server asked a question of a kind this command line doesn't know ({kind}): update mimic")
    if can_go_back:
        _add_back_key(question.application)
    return question.unsafe_ask()  # Ctrl-C raises KeyboardInterrupt


def _integer_problem(raw: str, step: dict):
    if raw.strip() == "":
        return True  # blank: the server says if one is needed
    try:
        value = int(raw.strip().replace("−", "-").removeprefix("+"))
    except ValueError:
        return "Please enter a whole number, like 3, +2 or -1."
    if step.get("min") is not None and value < step["min"]:
        return f"Must be at least {step['min']}."
    if step.get("max") is not None and value > step["max"]:
        return f"Must be at most {step['max']}."
    return True


def _offer_problem(raw: str):
    return True if raw.strip().lower() in ("", "y", "yes", "n", "no", "e", "edit") else "Type y (add it), n (skip it) or e (edit it first)."


def _checkbox_problem(picked: list, step: dict):
    exactly, at_most = step.get("exactly"), step.get("at_most")
    if exactly is not None and len(picked) != exactly:
        return f"Pick {exactly} (space to tick, enter when done)."
    if at_most is not None and len(picked) > at_most:
        return f"Pick at most {at_most} (space to untick)."
    return True


def _add_back_key(application) -> None:
    """Esc ends the prompt by raising GoBack."""
    bindings = KeyBindings()

    @bindings.add("escape", eager=True)  # eager: don't wait to see if Esc starts an Alt+key combination
    def _go_back(event):
        event.app.exit(exception=GoBack())

    application.key_bindings = merge_key_bindings([application.key_bindings, bindings])
    application.ttimeoutlen = 0.05  # how long a lone Esc waits for the rest of an arrow-key sequence


def _key(step: dict) -> str:
    return json.dumps(step["key"])


def _first(body: dict) -> str:
    problems = body.get("problems") or [{"text": "the server turned that down"}]
    return problems[0]["text"]
