# mimic-cli

The `mimic` command line: tabletop records in, printable cards, character sheets, stat block
images and notes out. It reads your own files, sends them to a mimic server with what you ask
for, and saves what comes back. The server (https://mimic.unlaunched.dev) checks, renders and
keeps your library. This command renders nothing itself.

One binary, no runtime: built in Rust for macOS, Linux and Windows.

## Install

On macOS or Linux:

```sh
curl -fsSL https://github.com/JRileyH/mimic-cli/releases/latest/download/install.sh | sh
```

It downloads the binary for your computer from the latest GitHub release, checks its SHA-256 and
puts it in `~/.local/bin`. `MIMIC_INSTALL_DIR=/usr/local/bin` puts it elsewhere and
`MIMIC_VERSION=<tag>` picks a release; set them on the `sh` side of the pipe. Running it again
updates `mimic`.

On Windows, or to do it by hand, download `mimic-<target>` from
https://github.com/JRileyH/mimic-cli/releases/latest and put it on your `PATH`. To build it
yourself instead:

```sh
cargo install --path .        # `mimic` in ~/.cargo/bin
mimic version                 # the version on stdout, and the binary it ran from on stderr
```

## Set up

```sh
mimic auth                    # paste a key made at https://mimic.unlaunched.dev/account
```

`mimic auth` asks for the key without showing it, or reads it from stdin when that isn't a
terminal (`mimic auth < key.txt`). It tries the key before keeping it. A **Read only** key may list,
get, check, render and preview. Storing, deleting and the wizards need **Read & write**.

Requests go to https://mimic.unlaunched.dev unless you say otherwise. For a server on your own
computer, use `mimic config host http://localhost:8765` and then `mimic auth`.

### `~/.config/mimic`

Everything the command line keeps is in one folder, readable only by you:

```
~/.config/mimic/.env            MIMIC_HOST and MIMIC_API_KEY
~/.config/mimic/previews.json   which preview each set of inputs opened, so previewing them again updates that page
~/.config/mimic/flows/          a wizard's answers so far, so Ctrl-C or a dropped connection loses nothing
```

It's `$XDG_CONFIG_HOME/mimic` if you set `XDG_CONFIG_HOME`, and `MIMIC_HOME` moves it anywhere.
`MIMIC_HOST` and `MIMIC_API_KEY` in the environment win over
the file. Nothing is written to the folder you're in unless you ask for it with `--out`.

## Commands

```
mimic <command> <inputs...> [options]
```

| Command | What it does |
|---|---|
| `mimic list [--type T]` | Every record in your library: its id and name. |
| `mimic get <record> [--out PATH]` | A record's JSON, exactly as stored. |
| `mimic store <path> [--slug S] [--force]` | Check a file and keep it in your library, so its slug finds it from anywhere. |
| `mimic delete <record> [--yes]` | Delete a record from your library. |
| `mimic check <inputs...>` | Every problem with the files, the files and records they name, and their spells, items and forms. Exits 1 if there are any. |
| `mimic render <output> <inputs...> --out PATH [-o NAME=VALUE]` | Make files: `cards` (PDF), `image` (PNG per block), `markdown` (a note per input), `sheet` (character sheet PDF), `module` (dungeon PDF). |
| `mimic preview <inputs...> [--no-open]` | A live preview in the browser, a tab per output, reloading whenever what it shows changes. |
| `mimic create <type>` | A wizard makes a record and saves it: `character`, `monster`, `item`, `spell`, `encounter`, `party`. |
| `mimic level-up <character>` | One level up: the new features, choices and every change, then saves it. |
| `mimic edit <record>` | Change a character, monster or spell from a menu of parts. |
| `mimic flow <flow> [record] --answers JSON` | One step of any wizard as JSON, for scripts and agents. |
| `mimic auth [--host URL] [--remove]` | Keep an API key for the server. |
| `mimic config [host <url>]` | Show where requests go and which key they carry, or set the server. |
| `mimic info` | What the server can do: its types, wizards, outputs and each output's options. |
| `mimic schema [type] [--example]` | A record type's JSON Schema, or a complete example record. |
| `mimic api <path> [-X METHOD] [-d BODY] [-H 'Name: value']` | Any request to the API, with your key. |
| `mimic guide [--skill]` | How to use mimic, task by task, for AI agents; or their skill file. |
| `mimic version` | Which `mimic` this is. |

`mimic help <command>` explains any of them.

```sh
mimic store Notes/lizardfolk.json             # now "lizardfolk" works anywhere
mimic check Notes/ambush.json                 # every problem, or "No problems"
mimic preview george bear                     # several at once
mimic preview lizardfolk:7 crocodile          # 7 of the first
mimic preview "captain.json=Captain Ru'Kesh"  # a stat block as an NPC under that name
mimic render cards george potion-of-healing:2 --out session.pdf
mimic render cards george -o punch=true -o copies=george-combat:2 --out george.pdf
mimic render image Notes/ambush.json --out Stats/   # a block per creature and magic item
mimic render module the-drowned-cellar -o style=color --out cellar.pdf
```

**Inputs** are separated by spaces, so a name with a space needs quotes. Each one is a file or a
record, then optionally how many and the name it goes by:

```
<path, id, slug or name>[:count][=name]

lizardfolk.json:5                   five of its Monster card
"captain.json=Captain Ru'Kesh"      the captain's stat block as an NPC named Captain Ru'Kesh
red-sail-captain:2=Gorrath          two of them, named Gorrath
```

A path ends in `.json` or starts with `/`, `./`, `../` or `~/`. Anything else is looked up in
your library. A file that names another file by path brings it along. The server never reads your
disk.

**Output files** go where `--out` says, and its ending must match the output (`.pdf` for cards),
or it can be a `folder/` for several. `--out -` prints the one file made to stdout and nothing
else, to pipe into something: `mimic render markdown mayre.json --out - > Mayre.md`. Nothing is written until every file has downloaded. A file
you already have, unchanged, isn't downloaded again.

**Errors** list every problem at once, each with its file and field
(`george.json: attacks[0].damage: ...`), and the command exits 1 having made nothing.

In the wizards, **Esc** goes back one question, with your answers kept and filled in.

## For scripts and agents

**AI agents:** `mimic guide` prints how to use the command, task by task: which commands to run,
in what order, and what each answer means. It's built into the binary, so it always matches the
version installed. Any agent that can run a shell can read it.

For agents that load skills (the `SKILL.md` format), install the skill that points to it:

```sh
mkdir -p ~/.claude/skills/mimic                     # or your agent's skills folder
mimic guide --skill > ~/.claude/skills/mimic/SKILL.md
```

For other agents, add a line to their instructions (`AGENTS.md`, or wherever they read them):
"For tabletop records, use the `mimic` command line; run `mimic guide` first." The skill's source
is `skills/mimic/SKILL.md`; the guide's is `src/guide.md`. `cargo test` checks that every command
either one shows is one `mimic` takes.

- **`--json`** on any command prints what happened as JSON on stdout. Errors print too, as
  `{"ok": false, "error": ..., "status": ..., "problems": [{"text": ...}]}`. The exit code is 0
  for success and 1 for anything else.
- **Wizards** can't ask an agent questions at a terminal, so `mimic flow` runs them a step at a
  time. Each call sends every answer so far and prints the server's next step, or the end. See
  `mimic flow --help`.

  ```sh
  mimic flow level-up george                       # the first question: step.key, step.kind, step.options
  mimic flow level-up george --answers '[{"key": [...], "value": "8"}]' \
    --base-etag <from the step> --fingerprint <from the step>
  ```
- **Writing records:** `mimic schema monster` gives the JSON Schema and `mimic schema monster
  --example` gives a complete monster. Check a file with `mimic check file.json` before
  `mimic store`. The record formats are documented at https://mimic.unlaunched.dev/docs (also as
  https://mimic.unlaunched.dev/llms.txt).
- **Anything else** the API does is `mimic api`, for example
  `mimic api /api/files/<sha256>`. The API is documented at
  https://mimic.unlaunched.dev/docs/api.
- `mimic preview --no-open` (or `MIMIC_NO_OPEN=1`) prints the page's address without opening a
  browser.

## Development

```sh
cargo test                                   # unit tests, then every command against a mock server
cargo clippy --all-targets -- -D warnings
cargo build --release                        # target/release/mimic
```

The tests never touch a real server. The mock answers with the docs' own examples
(`tests/fixtures/responses`), and `tests/contract.rs` checks those answers against the server's
OpenAPI spec (`tests/fixtures/openapi.json`). It also checks the requests the command line builds
and every route it calls. When the server changes, `scripts/refresh-spec.sh` fetches the spec again
(no key needed), and the contract tests show what no longer fits.

**Releases:** set the version in `Cargo.toml`, then push a tag of the same number
(`git tag 0.1.0 && git push origin 0.1.0`). `.github/workflows/release.yml` builds macOS (arm64,
x86_64), Linux (x86_64, arm64; static musl) and Windows (x86_64, arm64) binaries and attaches them
and `install.sh` to the GitHub release. For a tag made on GitHub (with a release), run the workflow
from the Actions tab and give it the tag.

```
src/
  main.rs, lib.rs   the entry point
  cli.rs            the commands and their arguments (clap)
  commands.rs       what each command does
  client.rs         requests, and the server's problems as errors
  api.rs            the server's answers, as types
  flow.rs           the wizards, a step at a time
  guide.rs, guide.md  `mimic guide`: how to use it, for agents
  ask.rs            a wizard's questions at the terminal (inquire; Esc goes back)
  bundle.rs         your own files, and the files they name by path, sent with a request
  inputs.rs         inputs as typed (<ref>[:count][=name]), slugs, paths as messages show them
  out.rs            where --out puts what the server made
  home.rs           ~/.config/mimic
  error.rs, style.rs
skills/mimic/SKILL.md  the agent skill (`mimic guide --skill` prints it)
tests/
  cli.rs            every command, as the binary, against a mock server
  contract.rs       the mocks and the requests, against the OpenAPI spec
  fixtures/         the spec, and the docs' examples
```
