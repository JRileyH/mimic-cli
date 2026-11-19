# mimic-cli

The `mimic` command line: tabletop records in, printable cards and book-style images out. It
reads your own files, sends them to a mimic server along with what you ask, and saves what
comes back. The server (the mimic repo, live at https://mimic.unlaunched.dev) checks,
renders and keeps your library; this command renders nothing itself.

## Setup

```sh
uv tool install --editable .                   # a `mimic` command on your PATH, from this checkout
mimic config host https://mimic.unlaunched.dev
mimic auth                                     # paste the server's key
```

The key comes from the server, made where it runs: on the VPS,
`docker exec golem-mimic-web-1 mimic-server key` prints a new one (the old one stops
working). `mimic auth` keeps it in `~/.config/mimic/.env`, readable only by you;
`MIMIC_HOST` and `MIMIC_API_KEY` in the environment win over that file. To use a server on
your own computer instead, run it from the mimic repo (`docker build -t mimic . && docker run
--rm -p 8765:8765 mimic`, or `uv run mimic-server`), make it a key there, and point `config
host` at `http://localhost:8765`.

Run it from any folder: name files by their path, or by their slug if they're in your
library. Nothing is written to the folder you're in unless you ask for it with `--out`.

## Commands

Every command has the same shape:

```
mimic <command> <inputs...> [options]
```

**Data** commands make and keep files; **output** commands make things from them;
**server** commands say which server they go to. `mimic --help` lists them, and `mimic <command>
--help` explains one.

| Command | What it does |
|---|---|
| `mimic create <type>` | A wizard builds a record and saves it in your library. Types: `character` (`monster` says how to write one by hand). |
| `mimic level-up <character>` | One level up of a character in your library: the new features, choices and what changes, then saves it. |
| `mimic edit <character>` | Change what changes during a campaign (weapons, armor, spells, items, ...), from a menu. |
| `mimic store <path> [--slug SLUG] [--force]` | Check a file and keep it in your library, so its slug finds it from anywhere. |
| `mimic check <inputs...>` | List every problem with the files, the files they name, and their spells, items and forms. Exits 1 if there are any. |
| `mimic preview <inputs...>` | A live preview in the browser, a tab per output, reloading whenever what it shows changes. Returns right away. |
| `mimic render <output> <inputs...> --out <path>` | Make output files. Outputs: `cards` (a PDF to print), `image` (a PNG per block: `--out x.png`, or a `folder/` for several). |
| `mimic config [host <url>]` | Show where requests go, or set it: the server's URL. |
| `mimic auth` | Keep the key for the server `config host` points at. |

```sh
mimic create character                       # wizard -> your library: character-<slug>.json
mimic level-up george                        # one level up
mimic edit george                            # a menu of parts to change
mimic store Notes/lizardfolk.json            # keep a copy in your library: now "lizardfolk" works anywhere
mimic check Notes/ambush.json                # every problem, or "No problems"
mimic preview george                         # live preview in the browser
mimic preview george bear                    # ...several at once, one row each
mimic preview lizardfolk:7 crocodile         # monsters too, 7 of the first
mimic preview "captain.json=Captain Ru'Kesh" # a stat block as an NPC under that name
mimic preview Notes/ambush.json              # an encounter: its creatures and its loot
mimic preview Notes/Monsters/*.json          # a shell glob works too
mimic render cards george bear potion-of-healing:2 --out session.pdf
mimic render image "captain.json=Captain Ru'Kesh" --out captain-ru-kesh.png
mimic render image Notes/ambush.json --out Stats/  # a stat block per creature, a block per magic item
```

**Inputs** are separated by spaces, so names with a space need quotes (`"Potion of
Healing"`). Each is a file, then optionally how many and the name it goes by:

```
<path or slug>[:count][=name]

lizardfolk.json:5                   five of its Monster card
"captain.json=Captain Ru'Kesh"      the captain's stat block as an NPC named Captain Ru'Kesh
red-sail-captain:2=Gorrath          two of them, named Gorrath
potion-of-healing:2                 two loot cards
```

Everything after the first `=` is the name (it can hold `:` and `=`); a `:` and a number at
the end of what's left is the count. A count sets how many of a thing's own cards print (a
monster's Monster card, a character's Character and Combat); its spells, forms and items
print once each, and the preview can change any of them. The same thing under the same
name, listed twice, adds up. Only a creature (a monster or an NPC) takes a name, and an
encounter has its counts inside it. The file itself is a path, a slug or a name: see the
server's `docs/records.md`, "Files, types and the library".

**Output files** go where `--out` says, and its ending must match the output (`.pdf` for
cards). Nothing is ever written to the current folder unless you ask. Rendering the same
thing again is quick: the server keeps what it rendered until something it used changes,
and a file you already have isn't written again.

**Errors** list every problem at once, each with its file and field
(`george.json: attacks[0].damage: ...`), and the command exits with status 1 having made
nothing.

In the `create` wizard and `level-up`, **Esc** goes back one question. Your answers
stay filled in, so you can go back as far as you like, change something, and press Enter
through the rest to get back to where you were.


## What the server does with it

The server's repo has the rest: `docs/records.md` (every field of every type of file),
`docs/outputs.md` (what each card and image shows, the preview page, printing),
`docs/flows.md` (what create, level-up and edit ask) and `docs/api.md` (the HTTP API this
command uses).

## Development

```sh
uv sync          # also installs the server from ../mimic, for the tests only
uv run pytest    # every command against a real server, in-process (WeasyPrint needs Pango: brew install pango)
```

```
src/mimic_cli/
  cli.py        the commands
  bundle.py     your own files, and the files they name by path, sent with a request
  steps.py      a flow's questions at the terminal (questionary; Esc goes back)
  http.py       requests, and the server's problems as errors
  config.py     the server's URL and key (~/.config/mimic/.env)
  files.py      saving what the server made where --out says
  common.py     inputs as typed (<ref>[:count][=name]), slugs; the server keeps the same rules
examples/       a character of each class with rules data, and two monsters
tests/
```

The command never imports the server (`tests/test_cli.py` checks). Its tests run against the
mimic repo at `../mimic`, so a change there can fail them: run them after pulling it.
