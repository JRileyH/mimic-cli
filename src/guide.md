# Using mimic: a guide for agents

`mimic` is the command line for a mimic server. Tabletop records go in as JSON: characters,
monsters, NPCs, spells, items, encounters, parties and dungeons. Out come printable cards,
character sheets, stat block images, Markdown notes and dungeon modules. The server checks,
renders and keeps the library. `mimic` only sends requests and saves what comes back.

This guide is how to drive the command, task by task. What goes *inside* a record is in the
server's docs, which are Markdown and need no key:

- https://mimic.unlaunched.dev/llms.txt: every doc page, one line each
- https://mimic.unlaunched.dev/llms-full.txt: all of them in one file
- https://mimic.unlaunched.dev/docs/rules.md: names, slugs, ids, formulas
- https://mimic.unlaunched.dev/docs/character.md (or `monster`, `npc`, `spell`, `item`,
  `encounter`, `party`, `dungeon`): every field of one type
- https://mimic.unlaunched.dev/docs/api.md: the HTTP API, which `mimic api` reaches

`mimic help <command>` lists every flag of a command.

## Ground rules

- **Add `--json` to every command.** Then stdout holds one JSON value and nothing else. Exit
  code 0 means it worked; 1 means anything else. Notes for people go to stderr.
- **Errors list every problem at once:**
  `{"ok": false, "error": "...", "status": 422, "problems": [{"text": "..."}]}`. Fix them all
  before trying again. `status` is the server's HTTP status, or null for a problem found locally.
- **Never ask for, read or print the API key.** If `mimic config --json` shows `"key": null`, or
  a command fails with status 401, tell the person to run `mimic auth` themselves. Status 403
  means the key is Read only: storing, deleting and the wizards need a Read & write key, made on
  the server's Account page.
- **Don't run the commands that ask questions at a terminal:** `create`, `level-up` and `edit`.
  Use `mimic flow` instead (Wizards, below).
- **Deleting is permanent,** and so is `store --force` over a record. Ask the person first.
- **A preview's URL opens without signing in.** Give it only to the person who asked.

## Naming things

`check`, `render` and `preview` take any number of inputs, separated by spaces:

```
<path, id, slug or name>[:count][=name]
```

- **A path** ends in `.json` or starts with `/`, `./`, `../` or `~/`. It's a file of your own,
  sent with the request. Files it names by path are sent along with it.
- **Anything else is looked up in the library:** the full id first (`monster-lizardfolk`), then
  a slug (`lizardfolk`) or a name (`"Lizardfolk"`, any case). What isn't there isn't found.
- **Always use the full id**, `<type>-<slug>`: in commands, and when one record names another.
  Slugs and names are short forms for people typing. They break when two types share one
  (`character-mayre` and `spell-mayre`), and the full id never does. `mimic list --json` gives
  every record's `id`.
- `:7` asks for seven of it. `=Gorrath` is the name a creature goes by. Quote an input with a
  space in it: `"captain.json=Captain Ru'Kesh"`.

`get`, `delete` and the wizards take one record from the library, named the same way.

## Is it set up?

```sh
mimic config --json
mimic info --json
```

`config` says which server requests go to and whether there's a key. `info` proves the key works,
and lists what the server can do: its record types, each type's wizards, and each output with
its options.

## Find and read records

```sh
mimic list --json
mimic list --type spell --json
mimic get character-mayre
mimic get character-mayre --out mayre.json
```

`list` gives `{"records": [{"id", "type", "slug", "name", "etag"}]}`. `get` prints the record
exactly as stored, and nothing else, so it can be piped. With `--json`, `get` wraps it as
`{"id", "type", "etag", "record"}`.

## Write a new record

1. Start from a complete example of the type, and the docs for its fields:

   ```sh
   mimic schema monster --example
   mimic schema monster
   ```

   The first prints a complete monster; the second its JSON Schema. Neither needs a key. Field
   meanings are at https://mimic.unlaunched.dev/docs/monster.md.
2. Write one record per file. Its `"type"` says what it is. A key the type doesn't have is an
   error. Name other records (a character's spells, an encounter's creatures) by their full
   id: `"spell-moonbeam"`, not `"moonbeam"`. A path to another file works for checking and rendering, but a stored record can't
   hold one.
3. Check it, and fix every problem until `"ok"` is true:

   ```sh
   mimic check owlbear.json --json
   ```

4. Store it:

   ```sh
   mimic store owlbear.json --json
   ```

   The answer is `{"id", "etag", "notes", "replaced"}`. Name the record by its `id` from
   now on. `notes` are names in
   it that don't find anything in the library yet. They aren't errors, and storing those
   records fixes them.

The slug is the record's name made into a slug unless `--slug` gives another. If a record of
that type already has the slug, `store` fails and stores nothing; `--force` replaces it.

## Change a record by hand

```sh
mimic get character-mayre --out mayre.json
mimic check mayre.json --json
mimic store mayre.json --slug mayre --force --json
```

Edit the file between `get` and `check`. Give `store` the slug the record already has (its
`slug` in `mimic list --json`). Without it, a changed name makes a new slug, and a second record
instead of replacing the first.

For a character, a monster or a spell, the edit wizards change it with the rules applied, and
`level-up` raises a character one level (Wizards, below).

## Turn JSON into a Markdown note

Without storing it:

```sh
mimic render markdown Notes/mayre.json --out Notes/
```

The file goes to the server with the request. It isn't added to the library, but the server
keeps a copy as a temporary file while a preview or cached render uses it, and for 7 days after.

Storing it first, so the library has it and other records can name it:

```sh
mimic store Notes/mayre.json --json
mimic render markdown character-mayre --out Notes/
```

Each input makes one `.md` note, named as a notes app would save it (`Mayre.md`). An encounter
is one note: its creatures, its loot table and their stat blocks.

To read the note without a file, or pass it on, use `--out -` (Pipes, below):

```sh
mimic render markdown Notes/mayre.json --out -
```

## Pipes

These print the thing itself on stdout, with nothing around it, so they can feed another
command:

- `mimic render <output> <inputs> --out -`: the file that was made. One file only: an input
  that makes several (an image per stat block) is a problem, so render those into a folder.
  It can't be combined with `--json`. A PDF or PNG won't print at a terminal; pipe it instead.
- `mimic get <record>`: the record's JSON, exactly as stored.
- `mimic schema <type>` and `mimic schema <type> --example`: a schema, or an example record.
- `mimic preview <inputs> --no-open`: the page's URL.
- `mimic guide`: this guide.

Summaries and warnings still go to stderr, and exit code 1 still means it failed.

```sh
mimic get character-mayre > mayre.json
mimic render markdown character-mayre --out - > "Notes/Mayre.md"
mimic list --type spell --json | jq -r '.records[].id'
```

Several commands read stdin where a value can be `-`: `mimic flow --answers -`,
`mimic api --data -` and `mimic auth`. `check`, `store` and `render` take files by path, not
stdin.

## Make other outputs

```sh
mimic render cards character-mayre item-potion-of-healing:2 --out session.pdf
mimic render cards character-mayre -o punch=true --out mayre.pdf
mimic render sheet character-mayre --out mayre-sheet.pdf
mimic render image monster-lizardfolk --out Stats/
mimic render module dungeon-the-drowned-cellar -o style=color --out cellar.pdf
```

`mimic info --json` lists every output, which types it renders, and its options (`-o
NAME=VALUE`). `--out` is a file whose ending fits what's made (`.pdf` for cards), or a folder
(ending in `/`) for several files. If anything has problems, nothing is written. With `--json`
the answer is `{"files", "summary", "warnings", "artifacts"}`. `warnings` don't stop anything.

## Show the person

```sh
mimic preview character-mayre monster-lizardfolk:3 --no-open --json
```

The answer is `{"id", "url", "open_pages"}`: give the person the `url`. The page has a tab per
output and reloads by itself whenever what it shows changes. Previewing the same inputs again
updates that page instead of making another. `--no-open` keeps a browser from opening on this
machine; leave it out when the person is sitting at it.

## Wizards, a step at a time

`mimic info --json` lists each type's wizards (`create-character`, `level-up`, `edit`,
`edit-monster`, ...). Start one:

```sh
mimic flow create-spell
mimic flow level-up character-mayre
```

Each call prints the server's next question, or the end. To answer, call again with every answer
so far plus the new one, and the `base_etag` and `fingerprint` the question came with:

```sh
mimic flow level-up character-mayre --answers @answers.json --base-etag 5d41 --fingerprint 41ab
```

`--answers` takes JSON text, `@file` or `-` for stdin. Nothing is saved until the last answer.
On exit 1, the server turned an answer down. A 422 lists the problems and asks again. A 409
means: drop the answers from the step's `index` on. A 412 means: start again. `mimic flow
--help` has the details. Choices about the person's own character, like which feat to take,
are theirs: ask them.

## Delete a record

```sh
mimic delete character-mayre --yes --json
```

It can't be undone: ask the person first. Previews that used it say it's gone.

## Anything else

```sh
mimic api /api/records?type=spell
mimic api /api/check --data @bundle.json
```

`mimic api` sends any request to the API with the key, and prints the answer. `--data` takes
JSON text, `@file` or `-` for stdin. The routes are in
https://mimic.unlaunched.dev/docs/api.md.
