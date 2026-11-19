"""The command line: every command a request to a real server on a free port, its files of
your own sent in bundles; config and auth; and the import boundary (the command line loads
none of the server)."""

import json
import subprocess
import sys
from pathlib import Path

import pytest
from typer.testing import CliRunner

from conftest import API_KEY, EXAMPLES, scripted
from mimic_cli import config, steps
from mimic_cli.cli import app

runner = CliRunner()


def write_json(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data))
    return path


def test_no_arguments_shows_the_commands():
    result = runner.invoke(app, [])
    for command in ("create", "level-up", "edit", "store", "check", "preview", "render", "config", "auth"):
        assert command in result.output
    assert "│ serve " not in result.output and "│ key " not in result.output  # the server's own: mimic-server's


def test_unknown_create_type_and_no_monster_wizard_yet():
    result = runner.invoke(app, ["create", "dragon"])
    assert result.exit_code == 1 and 'no wizard for "dragon"' in result.output
    result = runner.invoke(app, ["create", "monster"])
    assert "written by hand for now" in result.output and "Not saved." in result.output


def test_the_command_line_loads_none_of_the_server():
    code = ("import sys, mimic_cli.cli; print('\\n'.join(sorted(name for name in sys.modules if name.startswith('mimic') "
            "or name.split('.')[0] in ('pydantic', 'jinja2', 'weasyprint', 'fastapi', 'starlette', 'uvicorn', 'watchfiles', 'PIL'))))")
    loaded = subprocess.run([sys.executable, "-c", code], capture_output=True, text=True, check=True).stdout.split()
    assert loaded and all(name == "mimic_cli" or name.startswith("mimic_cli.") for name in loaded), loaded


# --- render ---


def test_render_reports_every_problem_and_makes_nothing(project_dir, served):
    broken = json.loads((project_dir / "library" / "character-example-druid.json").read_text())
    broken["attacks"][0]["damage"] = "[fyre]1d8"
    broken["level"] = 99
    (project_dir / "library" / "character-broken.json").write_text(json.dumps(broken))
    result = runner.invoke(app, ["render", "cards", "example-barbarian", "broken", "missing", "--out", "x.pdf"])
    assert result.exit_code == 1
    assert "Nothing made. Fix these first:" in result.output and 'nothing called "missing"' in result.output
    assert "character-broken: attacks[0].damage: " in result.output and "character-broken: level: " in result.output
    assert not (project_dir / "x.pdf").exists()


def test_render_cards_writes_the_pdf_and_says_where(project_dir, served):
    result = runner.invoke(app, ["render", "cards", "example-barbarian", "character-example-druid", "--out", "out/test.pdf"])
    assert result.exit_code == 0, result.output
    assert (project_dir / "out" / "test.pdf").read_bytes().startswith(b"%PDF")
    assert "out/test.pdf" in result.output and "10 folded card(s) on 3 page(s)" in result.output


def test_rendering_the_same_again_downloads_nothing_new(project_dir, served):
    assert runner.invoke(app, ["render", "image", "crocodile", "--out", "croc.png"]).exit_code == 0
    stamp = (project_dir / "croc.png").stat().st_mtime_ns
    result = runner.invoke(app, ["render", "image", "crocodile", "--out", "croc.png"])
    assert result.exit_code == 0 and (project_dir / "croc.png").stat().st_mtime_ns == stamp  # a 304: left as it is


def test_render_needs_an_out_path_of_the_right_kind(project_dir, served):
    result = runner.invoke(app, ["render", "cards", "example-druid"])
    assert result.exit_code != 0 and "--out" in result.output
    result = runner.invoke(app, ["render", "cards", "example-druid", "--out", "cards.png"])
    assert result.exit_code == 1 and "give a path ending in .pdf" in result.output
    assert sorted(path.name for path in project_dir.iterdir()) == ["library", "state"]  # (the server's own): nothing written here unless asked


def test_render_an_unknown_output_or_a_type_it_cant_make(project_dir, served):
    result = runner.invoke(app, ["render", "posters", "example-druid", "--out", "x.pdf"])
    assert result.exit_code == 1 and 'no output called "posters" (outputs: cards, image)' in result.output
    result = runner.invoke(app, ["render", "cards", "moonbeam", "--out", "x.pdf"])
    assert result.exit_code == 1 and "a spell on its own can't be made into cards yet" in result.output


def test_inputs_are_separated_by_spaces_not_commas(project_dir, served):
    result = runner.invoke(app, ["render", "cards", "example-druid,example-barbarian", "--out", "x.pdf"])
    assert result.exit_code == 1 and "separate several with spaces, not commas" in result.output


def test_render_counts_names_and_an_encounter(project_dir, served):
    write_json(project_dir / "ford.json", {"type": "encounter", "name": "Ford", "creatures": [{"creature": "crocodile", "count": 3}],
                                           "loot": [{"item": "potion-of-healing", "count": 2}, {"text": "38 gp"}]})
    result = runner.invoke(app, ["render", "cards", "ford.json", "crocodile=Old Snapjaw", "example-druid:2", "--out", "x.pdf"])
    assert result.exit_code == 0, result.output
    assert "14 folded card(s) on 4 page(s)" in result.output


def test_render_reports_problems_from_every_step_at_once(project_dir, served):
    write_json(project_dir / "ford.json", {"type": "encounter", "name": "Ford", "creatures": [{"creature": "ghost"}]})
    result = runner.invoke(app, ["render", "cards", "ford.json", "crocodile:0", "moonbeam", "missing.json", "--out", "x.pdf"])
    assert result.exit_code == 1
    for message in ('the count after ":" should be a whole number above 0, not "0"', "missing.json: file not found"):
        assert message in result.output
    result = runner.invoke(app, ["render", "cards", "ford.json", "moonbeam", "potion-of-healing=Bob", "--out", "x.pdf"])
    for message in ('ford.json: creatures[0].creature: no monster or NPC called "ghost"', 'goes by a name, not an item ("=Bob")',
                    "a spell on its own can't be made into cards yet"):
        assert message in result.output


def test_render_images_into_a_folder(project_dir, served):
    result = runner.invoke(app, ["render", "image", "crocodile", "crocodile=Old Snapjaw", "--out", "blocks/"])
    assert result.exit_code == 0, result.output
    assert sorted(path.name for path in (project_dir / "blocks").iterdir()) == ["crocodile.png", "old-snapjaw.png"]
    assert "Note: built-in monsters/crocodile.json" in result.output
    result = runner.invoke(app, ["render", "image", "crocodile", "crocodile=Old Snapjaw", "--out", "both.png"])
    assert result.exit_code == 1 and "that's one file, and there are 2 files: give a folder, e.g. --out both/" in result.output


# --- check ---


def test_check_lists_every_problem_including_missing_spells(project_dir, served):
    druid = json.loads((project_dir / "library" / "character-example-druid.json").read_text())
    druid["spellcasting"]["spells"] = ["Fireblast", "spells/zap.json"]
    write_json(project_dir / "hazel.json", druid)
    write_json(project_dir / "ford.json", {"type": "encounter", "name": "Ford", "creatures": [{"creature": "ghost"}]})
    result = runner.invoke(app, ["check", "hazel.json", "ford.json", "nobody"])
    assert result.exit_code == 1
    assert 'hazel.json: spellcasting.spells[0]: no spell called "Fireblast" in your library or the built-in data' in result.output
    assert "hazel.json: spellcasting.spells[1]: spells/zap.json: file not found" in result.output
    assert 'ford.json: creatures[0].creature: no monster or NPC called "ghost"' in result.output
    assert 'nothing called "nobody"' in result.output


def test_check_says_so_when_all_is_well(project_dir, served):
    write_json(project_dir / "ford.json", {"type": "encounter", "name": "Ford", "creatures": [{"creature": "crocodile", "count": 3}]})
    result = runner.invoke(app, ["check", "ford.json", "example-druid"])
    assert result.exit_code == 0, result.output
    assert "No problems: 2 input(s), 3 record(s) read." in result.output


def test_a_file_names_its_own_files_by_path(project_dir, served):
    write_json(project_dir / "notes" / "imp.json", json.loads((EXAMPLES / "monster-example-lizardfolk.json").read_text()) | {"name": "Bog Imp"})
    write_json(project_dir / "notes" / "ford.json", {"type": "encounter", "name": "Ford", "creatures": [{"creature": "imp.json", "count": 2}]})
    result = runner.invoke(app, ["render", "image", "notes/ford.json", "--out", "imp.png"])
    assert result.exit_code == 0, result.output
    assert (project_dir / "imp.png").read_bytes().startswith(b"\x89PNG")


# --- store ---


def test_store_keeps_a_file_in_the_library_under_its_name(project_dir, served):
    monster = json.loads((EXAMPLES / "monster-example-lizardfolk.json").read_text())
    write_json(project_dir / "notes" / "scout.json", {**monster, "name": "Marsh Scout"})
    result = runner.invoke(app, ["store", "notes/scout.json"])
    assert result.exit_code == 0, result.output
    assert (project_dir / "library" / "monster-marsh-scout.json").read_text() == (project_dir / "notes" / "scout.json").read_text()  # as written
    assert "Stored monster-marsh-scout" in result.output and "Use it from anywhere as: marsh-scout" in result.output
    assert runner.invoke(app, ["render", "cards", "marsh-scout:2", "--out", "x.pdf"]).exit_code == 0


def test_store_wont_overwrite_without_force_and_takes_a_slug(project_dir, served):
    write_json(project_dir / "imp.json", json.loads((EXAMPLES / "monster-example-lizardfolk.json").read_text()))
    assert runner.invoke(app, ["store", "imp.json", "--slug", "imp"]).exit_code == 0
    result = runner.invoke(app, ["store", "imp.json", "--slug", "imp"])
    assert result.exit_code == 1 and "monster-imp is in your library already" in result.output and "--force" in result.output
    assert runner.invoke(app, ["store", "imp.json", "--slug", "imp", "--force"]).exit_code == 0
    result = runner.invoke(app, ["store", "imp.json", "--slug", "Bad Slug"])
    assert result.exit_code == 1 and "lowercase letters" in result.output


def test_store_refuses_a_file_that_names_others_by_path(project_dir, served):
    write_json(project_dir / "notes" / "benny.json", {"type": "npc", "name": "Benny", "stats": "../imp.json"})
    result = runner.invoke(app, ["store", "notes/benny.json"])
    assert result.exit_code == 1
    assert 'npc-benny: stats: "../imp.json": a stored record names others by id, slug or name, not by a file path' in result.output
    assert "Store each of those first and name it by its slug." in result.output
    assert not (project_dir / "library" / "npc-benny.json").exists()


def test_store_checks_the_file_first_and_takes_only_a_path(project_dir, served):
    write_json(project_dir / "broken.json", {"type": "monster", "name": "Half"})
    result = runner.invoke(app, ["store", "broken.json"])
    assert result.exit_code == 1 and "monster-half: hp: required field is missing" in result.output
    (project_dir / "bad.json").write_text('{"type": "monster",\n "name": }')
    result = runner.invoke(app, ["store", "bad.json"])
    assert result.exit_code == 1 and "bad.json: invalid JSON at line 2" in result.output
    result = runner.invoke(app, ["store", "Mimic"])
    assert result.exit_code == 1 and "give the path to a file" in result.output


# --- preview ---


@pytest.fixture
def opened(monkeypatch) -> list:
    """The pages the browser was asked to open."""
    pages = []
    monkeypatch.setattr("webbrowser.open", pages.append)
    return pages


def test_preview_opens_a_page_and_the_same_inputs_again_update_it(project_dir, served, opened):
    result = runner.invoke(app, ["preview", "example-druid", "character-example-barbarian:2", "crocodile:3=Old Snapjaw"])
    assert result.exit_code == 0, result.output
    (url,) = opened
    assert url.startswith(served.url + "/s/") and url in result.output
    preview_id = url.rstrip("/").rsplit("/", 1)[-1]
    assert served.request("GET", f"/api/previews/{preview_id}")["inputs"] == [
        {"ref": "example-druid", "count": 1, "name": ""}, {"ref": "character-example-barbarian", "count": 2, "name": ""},
        {"ref": "crocodile", "count": 3, "name": "Old Snapjaw"}]
    session = served.state.previews.get(preview_id)
    served.state.previews.page_opened(session)  # the page is open in the browser
    again = runner.invoke(app, ["preview", "example-druid", "character-example-barbarian:2", "crocodile:3=Old Snapjaw"])
    assert again.exit_code == 0 and url in again.output and "It's open already" in again.output
    assert opened == [url]  # no new tab


def test_preview_opens_even_if_a_file_is_invalid(project_dir, served, opened):
    (project_dir / "broken.json").write_text("{ not json")
    result = runner.invoke(app, ["preview", "broken.json"])
    assert result.exit_code == 0, result.output
    assert len(opened) == 1


def test_preview_needs_its_files(project_dir, served, opened):
    result = runner.invoke(app, ["preview", "nobody.json", "example-druid", "ghost.json"])
    assert result.exit_code == 1 and "nobody.json: file not found" in result.output and "ghost.json: file not found" in result.output
    assert opened == []


def test_no_server_yet_says_how_to_set_one(project_dir):
    result = runner.invoke(app, ["check", "example-druid"])
    assert result.exit_code == 1 and "no server yet: mimic config host <its URL>, then mimic auth" in result.output


def test_a_server_that_cant_be_reached_says_so(project_dir, monkeypatch):
    monkeypatch.setenv("MIMIC_HOST", "http://127.0.0.1:9")
    monkeypatch.setenv("MIMIC_API_KEY", "x")
    result = runner.invoke(app, ["check", "example-druid"])
    assert result.exit_code == 1 and "can't reach the server at http://127.0.0.1:9" in result.output


# --- flows at the terminal ---


def test_level_up_at_the_terminal(project_dir, served, monkeypatch):
    barbarian = project_dir / "library" / "character-example-barbarian.json"
    barbarian.write_text(json.dumps(json.loads(barbarian.read_text()) | {"max_hp": 35}))
    # "0" is turned down by the server (it must be at least 1): asked again with it filled in, the answer is 9.
    asked = scripted(monkeypatch, [("HP gained", lambda step, prefill: "9" if prefill == "0" else "0"), ("Save these changes", True)])
    result = runner.invoke(app, ["level-up", "example-barbarian"])
    assert result.exit_code == 0, result.output
    assert "Works out to 0; must be at least 1." in result.output
    assert "Saved character-example-barbarian" in result.output and "New cards: mimic preview example-barbarian" in result.output
    saved = json.loads(barbarian.read_text())
    assert (saved["level"], saved["max_hp"]) == (4, 44)
    assert asked.count("HP gained (fixed value 10, or your d12 roll +3 CON)") == 2


def test_esc_goes_back_a_question(project_dir, served, monkeypatch):
    asked = scripted(monkeypatch, [("Save these changes", steps.GoBack)])
    result = runner.invoke(app, ["level-up", "example-druid"])
    assert result.exit_code == 0, result.output
    save = next(message for message in asked if "Save these changes" in message)
    before_save = asked[asked.index(save) - 1]
    assert asked[asked.index(save) + 1] == before_save  # asked again, then on to Save once more


def test_level_up_problems_before_the_first_question(project_dir, served):
    result = runner.invoke(app, ["level-up", "nobody"])
    assert result.exit_code == 1 and "Can't level up:" in result.output and 'no character called "nobody"' in result.output
    result = runner.invoke(app, ["level-up", "notes/george.json"])
    assert result.exit_code == 1 and "store it first" in result.output


def test_ctrl_c_saves_nothing(project_dir, served, monkeypatch):
    def interrupted(step, prefill, can_go_back):
        raise KeyboardInterrupt

    monkeypatch.setattr(steps, "show", interrupted)
    before = (project_dir / "library" / "character-example-druid.json").read_text()
    result = runner.invoke(app, ["edit", "example-druid"])
    assert result.exit_code == 1 and "Cancelled. Nothing was saved." in result.output
    assert (project_dir / "library" / "character-example-druid.json").read_text() == before


# --- config and auth ---


def test_config_shows_and_sets_the_host(monkeypatch):
    result = runner.invoke(app, ["config"])
    assert "host: (none)" in result.output and "key:  (none)" in result.output
    result = runner.invoke(app, ["config", "host", "https://mimic.example.com/"])
    assert result.exit_code == 0 and "Now keep its key: mimic auth" in result.output
    assert config.host() == "https://mimic.example.com"
    assert config.config_path().stat().st_mode & 0o777 == 0o600
    assert runner.invoke(app, ["config", "host", "mimic.example.com"]).exit_code == 1
    monkeypatch.setenv("MIMIC_HOST", "http://elsewhere:1")  # the environment wins
    assert config.host() == "http://elsewhere:1"


def test_auth_keeps_a_key_that_works(running):
    server = running()
    result = runner.invoke(app, ["auth"])
    assert result.exit_code == 1 and "no server yet" in result.output  # a host first
    runner.invoke(app, ["config", "host", server.url])
    result = runner.invoke(app, ["auth"], input="wrong\n")
    assert result.exit_code == 1 and "that key doesn't work" in result.output
    result = runner.invoke(app, ["auth"], input=f"{API_KEY}\n")
    assert result.exit_code == 0, result.output
    assert config.api_key() == API_KEY and API_KEY not in result.output  # kept, never echoed
    assert runner.invoke(app, ["check", "moonbeam"]).exit_code == 0  # and used


# --- flows: edit and level-up ---


def test_edit_saves_the_card(project_dir, served, monkeypatch):
    menu = iter(["Name and notes", "Done: review and save"])
    scripted(monkeypatch, [("What do you want to change?", lambda step, prefill: next(menu)), ("Name", "Barb"), ("Save these changes?", True)])
    result = runner.invoke(app, ["edit", "example-barbarian"])
    assert result.exit_code == 0, result.output
    assert "Name: Example Barbarian -> Barb" in result.output and "Saved character-example-barbarian" in result.output
    assert json.loads((project_dir / "library" / "character-example-barbarian.json").read_text())["name"] == "Barb"


def test_level_up_saves_the_card(project_dir, served, monkeypatch):
    scripted(monkeypatch, [("Ability Score Improvement", "+2 to one score"), ("Save", True)])
    result = runner.invoke(app, ["level-up", "example-barbarian"])
    assert result.exit_code == 0, result.output
    assert "Saved character-example-barbarian" in result.output
    saved = json.loads((project_dir / "library" / "character-example-barbarian.json").read_text())
    assert saved["level"] == 4 and saved["abilities"]["str"]["score"] == 18


@pytest.mark.parametrize(
    "changes, message",
    [
        ({"level": 20}, "Example Barbarian is already level 20"),
        ({"class": "Fighter", "subclass": "", "hit_dice": "3d10", "max_hp": 30, "bonus_actions": [], "combat_traits": [], "traits": [],
          "weapon_mastery": None},
         'there\'s no rules data for class "Fighter"'),
    ],
)
def test_level_up_refuses(project_dir, served, changes, message):
    path = project_dir / "library" / "character-example-barbarian.json"
    data = json.loads(path.read_text())
    data.update(changes)
    path.write_text(json.dumps(data))
    result = runner.invoke(app, ["level-up", "example-barbarian"])
    assert result.exit_code == 1
    assert message in result.output
    assert json.loads(path.read_text()) == data  # untouched


# --- images ---

# Made up: nothing here is from a book.
BOG_HAG = {
    "type": "monster", "name": "Bog Hag", "source": "made up for tests", "size": "Medium", "kind": "Fey", "alignment": "neutral evil",
    "cr": "3", "ac": 15, "hp": 52, "hit_dice": "8d8+16", "speed": {"walk": 30, "swim": 30},
    "str": 16, "dex": 12, "con": 14, "int": 11, "wis": 13, "cha": 15,
    "saves": {"wis": 3}, "skills": {"perception": 3, "stealth": 3}, "senses": "Darkvision 60 ft",
    "defenses": {"resistances": ["cold"], "immunities": ["Charmed"]},
    "languages": "Common, Sylvan", "gear": "Rusted Sickle",
    "traits": [{"name": "Mire Stride", "text": "Ignores mud.", "raw_text": "The hag ignores Difficult Terrain made of mud or water."}],
    "multiattack": 2,
    "attacks": [
        {"name": "Claw", "to_hit": 5, "damage": "[slashing]1d8+3", "range": "5", "raw_text": "Melee Attack Roll: +5, reach 5 ft. Hit: 7 (1d8 + 3) Slashing damage."},
        {"name": "Sickle", "to_hit": 5, "damage": "[slashing]1d4+3", "range": "5,20/60"},
        {"name": "Bog Breath", "to_hit": "DC 12 CON", "damage": "[poison]2d6", "range": "Self (15-ft cone)"},
    ],
    "actions": [{"name": "Sink", "text": "Vanishes into the bog.", "uses": 1, "recharge": "SR"}],
    "reactions": [{"name": "Slip Away", "text": "Moves 10 ft when hit.", "raw_text": "When hit, the hag moves up to 10 feet without provoking Opportunity Attacks."}],
    "spellcasting": {"ability": "CHA", "save_dc": 12, "attack_bonus": 4, "slots": {"1": 2}, "per_day": {"Fog Cloud": 1},
                     "spells": ["Druidcraft", "Entangle", "Fog Cloud", "Not A Real Spell"]},
}


@pytest.fixture
def hag(tmp_path, monkeypatch) -> Path:
    monkeypatch.chdir(tmp_path)
    path = tmp_path / "bog-hag.json"
    path.write_text(json.dumps(BOG_HAG))
    return path


def test_render_one_image_to_a_file_and_several_to_a_folder(hag, served):
    result = runner.invoke(app, ["render", "image", "bog-hag.json", "--out", "hag.png"])
    assert result.exit_code == 0, result.output
    assert Path("hag.png").read_bytes().startswith(b"\x89PNG")
    assert "Note: bog-hag.json: multiattack: no multiattack_raw_text" in result.output  # warned, not failed
    result = runner.invoke(app, ["render", "image", "bog-hag.json", "bog-hag.json=Old Mother Gloop", "potion-of-healing:3", "--out", "blocks/"])
    assert result.exit_code == 0, result.output
    assert sorted(path.name for path in Path("blocks").iterdir()) == ["bog-hag.png", "old-mother-gloop.png", "potion-of-healing.png"]


def test_render_image_says_what_it_cant_do_and_writes_nothing(hag, served, sample_paths):
    result = runner.invoke(app, ["render", "image", "bog-hag.json", "potion-of-healing", "--out", "both.png"])
    assert result.exit_code == 1 and "that's one file, and there are 2 files: give a folder, e.g. --out both/" in result.output
    result = runner.invoke(app, ["render", "image", "bog-hag.json", "--out", "hag.jpg"])
    assert result.exit_code == 1 and "give a path ending in .png, or a folder" in result.output
    result = runner.invoke(app, ["render", "image", str(sample_paths[0]), "--out", "out/"])
    assert result.exit_code == 1 and "a character on its own can't be made into an image yet" in result.output
    assert sorted(path.name for path in Path.cwd().iterdir()) == ["bog-hag.json", "library", "state"]  # the test's own, nothing else
