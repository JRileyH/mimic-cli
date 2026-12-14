---
name: mimic
description: Work with tabletop RPG records (characters, monsters, NPCs, spells, items, encounters, parties, dungeons) through the `mimic` command line and its server. Write, check and store record JSON; turn records into Markdown notes, printable cards, character sheets, stat block images or dungeon modules; preview them in a browser; and step through the create, level-up and edit wizards. Use when the person mentions mimic or their mimic library, or wants any of those from tabletop records.
---

# mimic

Before using `mimic`, run:

```sh
mimic guide
```

It prints how to use the installed version, task by task: which commands to run, in what order,
and what each answer means. Follow it over anything here.

If `mimic` isn't installed, ask the person whether to install it. On macOS or Linux it's one line,
which puts it in `~/.local/bin`:

```sh
curl -fsSL https://github.com/JRileyH/mimic-cli/releases/latest/download/install.sh | sh
```

On Windows, it's `mimic-<target>.exe` from https://github.com/JRileyH/mimic-cli/releases/latest.

What goes inside a record (every field of each type, and the rules for names and formulas) is
in the server's docs, which are Markdown:

- https://mimic.unlaunched.dev/llms.txt lists every page.
- https://mimic.unlaunched.dev/llms-full.txt is all of them in one file.

The rules that matter most, from the guide:

- Add `--json` to every command. Exit code 1 means it didn't work, and the JSON lists every
  problem.
- Never ask for or handle the API key. If there's none, or it's turned down, ask the person to
  run `mimic auth`.
- Don't run `create`, `level-up` or `edit`: they need a terminal. Use `mimic flow`.
- Always name library records by their full id (`character-mayre`, `spell-moonbeam`), in
  commands and inside records. Short slugs and names are for people typing.
- Ask before `mimic delete` or `mimic store --force`.
