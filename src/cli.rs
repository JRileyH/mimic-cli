//! The commands and their arguments. What each does is in `commands.rs`.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

const INPUTS: &str = "\
Inputs: each is a file of your own by its path (ending in .json), or a record in your library by
its id, slug or name; then :count for how many, and =name for the name a creature goes by:
  lizardfolk:7  \"captain.json=Captain Ru'Kesh\"  red-sail-captain:2=Gorrath  Notes/ambush.json
Files a file names by path are sent along with it.";

const HELP: &str = "\
{about}

{usage-heading} {usage}

Records (your library):
  list        Every record in your library: mimic list --type monster
  get         A record's JSON, exactly as stored
  store       Check a file and keep it in your library
  delete      Delete a record from your library
  check       Every problem with records and what they name; exits 1 if there are any

Outputs:
  render      Make files: cards and sheets (PDF), images (PNG), notes (Markdown), modules (PDF)
  preview     A live preview in the browser that reloads when what it shows changes

Wizards:
  create      Make a record with a wizard: character, monster, item, spell, encounter, party
  level-up    Raise a character one level
  edit        Change a character, monster or spell from a menu of parts
  flow        One step of any wizard as JSON, for scripts and agents

Server:
  auth        Keep an API key for the server (in ~/.config/mimic/.env)
  config      Show where requests go, or set the server: mimic config host <url>
  info        What the server can do: its types, wizards, outputs and their options
  schema      A record type's JSON Schema, or a complete example of one
  api         Send any request to the API and print the answer

  guide       How to use mimic, task by task: for AI agents (--skill: their skill file)
  version     Which mimic this is
  help        Help for any command: mimic help render

{options}
{after-help}";

const AFTER: &str = "\
Every command takes --json to print what happened as JSON on stdout (errors too), for scripts
and agents. Settings and state live in ~/.config/mimic (MIMIC_HOME moves it); MIMIC_HOST and
MIMIC_API_KEY in the environment win over ~/.config/mimic/.env.

AI agents: run `mimic guide` first.
Docs: https://mimic.unlaunched.dev/docs";

#[derive(Debug, Parser)]
#[command(
    name = "mimic",
    version,
    about = "Tabletop records in; cards, images, sheets and notes out, from a mimic server.",
    help_template = HELP,
    after_help = AFTER,
    arg_required_else_help = true
)]
pub struct Cli {
    /// Print what happened as JSON on stdout, errors too (for scripts and agents)
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Every record in your library: its id and name.
    List {
        /// Only this type: character, monster, npc, spell, item, encounter, party, dungeon
        #[arg(long = "type", short = 't', value_name = "TYPE")]
        type_name: Option<String>,
    },

    /// A record's JSON, exactly as stored.
    Get {
        /// The record: its id (monster-lizardfolk), slug (lizardfolk) or name ("Lizardfolk")
        #[arg(value_name = "RECORD")]
        reference: String,
        /// Write it to this file instead of printing it
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
    },

    /// Check a file and keep it in your library, where its slug finds it from anywhere.
    Store {
        /// The file to keep (ending in .json)
        #[arg(value_name = "PATH")]
        path: String,
        /// Its slug in your library. Default: its name, as a slug
        #[arg(long)]
        slug: Option<String>,
        /// Replace a record already in your library under that slug
        #[arg(long)]
        force: bool,
    },

    /// Delete a record from your library.
    Delete {
        /// The record: its id, slug or name
        #[arg(value_name = "RECORD")]
        reference: String,
        /// Don't ask first (needed when there's no terminal to ask at)
        #[arg(long, short = 'y')]
        yes: bool,
    },

    /// List every problem with records, the records they name, and their spells, items and
    /// forms. Exits 1 if there are any.
    #[command(after_help = INPUTS)]
    Check {
        #[arg(required = true, value_name = "INPUTS")]
        inputs: Vec<String>,
    },

    /// Make output files from records.
    #[command(
        after_help = "Examples:\n  mimic render cards george potion-of-healing:2 --out session.pdf\n  mimic render cards george --option punch=true --out george.pdf\n  mimic render image \"captain.json=Captain Ru'Kesh\" --out captain.png\n  mimic render image Notes/ambush.json --out Stats/\n  mimic render markdown lizardfolk --out Notes/\n  mimic render markdown Notes/mayre.json --out - | head -20\n  mimic render sheet george --out george-sheet.pdf\n  mimic render module the-drowned-cellar --option style=color --out cellar.pdf\n\n`mimic info` lists every output and its options.\n\n"
    )]
    Render {
        /// What to make: cards, image, markdown, sheet, module (mimic info lists them)
        output: String,
        #[arg(required = true, value_name = "INPUTS")]
        inputs: Vec<String>,
        /// Where to write it: session.pdf, captain.png, a folder/ for several files, or - for
        /// the file itself on stdout and nothing else (one file only)
        #[arg(long, value_name = "PATH")]
        out: String,
        /// An output's option: punch=true, style=color, leave_out=a,b, copies=key:2 (repeatable)
        #[arg(long = "option", short = 'o', value_name = "NAME=VALUE")]
        options: Vec<String>,
    },

    /// Open a live preview in the browser, a tab per output. It reloads by itself whenever what
    /// it shows changes; previewing the same inputs again updates the page you have open.
    #[command(after_help = INPUTS)]
    Preview {
        #[arg(required = true, value_name = "INPUTS")]
        inputs: Vec<String>,
        /// Print the page's address without opening a browser
        #[arg(long, env = "MIMIC_NO_OPEN", value_parser = clap::builder::FalseyValueParser::new())]
        no_open: bool,
    },

    /// Make a record with a wizard, saved in your library.
    Create {
        /// What to make: character, monster, item, spell, encounter, party
        #[arg(value_name = "TYPE")]
        type_name: String,
    },

    /// Raise a character in your library one level: offers the new features, shows every
    /// change, saves it.
    LevelUp {
        /// A character in your library: its id, slug or name
        #[arg(value_name = "CHARACTER")]
        character: String,
    },

    /// Change a character, monster or spell in your library, from a menu of parts. Saves it.
    Edit {
        /// The record: its id, slug or name
        #[arg(value_name = "RECORD")]
        reference: String,
    },

    /// One step of a wizard, as JSON: for scripts and agents, which can't answer questions at
    /// a terminal.
    #[command(long_about = FLOW_ABOUT)]
    Flow {
        /// The flow: create-character, level-up, edit, edit-monster, ... (mimic info lists them)
        name: String,
        /// The record it works on, for level-up and the edit flows
        #[arg(value_name = "RECORD")]
        reference: Option<String>,
        /// Every answer so far, as a JSON list: '[{"key": [...], "value": ...}]', @file, or - for stdin
        #[arg(long, default_value = "[]", value_name = "JSON")]
        answers: String,
        /// The base_etag the last step sent back
        #[arg(long)]
        base_etag: Option<String>,
        /// The fingerprint the last step sent back
        #[arg(long)]
        fingerprint: Option<String>,
    },

    /// Keep an API key for the server, in ~/.config/mimic/.env (readable only by you).
    #[command(
        long_about = "Keep an API key for the server, in ~/.config/mimic/.env (readable only by you).\n\n\
        Make a key on the server's Account page (https://mimic.unlaunched.dev/account): Read only \
        may list, get, check, render and preview; storing, deleting and the wizards need Read & \
        write. It asks for the key without showing it, or reads it from stdin when that isn't a \
        terminal (`mimic auth < key.txt`). The key is tried before it's kept."
    )]
    Auth {
        /// The server, if it isn't the one `mimic config` shows (it's kept too)
        #[arg(long, value_name = "URL")]
        host: Option<String>,
        /// Forget the key instead
        #[arg(long)]
        remove: bool,
    },

    /// Show where requests go and which key they carry, or set the server.
    Config {
        /// What to set: host
        #[arg(value_name = "SETTING")]
        name: Option<String>,
        /// A server's URL: https://mimic.unlaunched.dev, http://localhost:8765
        #[arg(value_name = "VALUE")]
        value: Option<String>,
    },

    /// What the server can do: its record types, wizards, outputs and their options.
    Info,

    /// A record type's JSON Schema (to check a file before storing it), or with --example a
    /// complete record of that type.
    Schema {
        /// character, monster, npc, spell, item, encounter, party, dungeon; or record for any of them
        #[arg(value_name = "TYPE", default_value = "record")]
        kind: String,
        /// A complete example record instead of the schema
        #[arg(long)]
        example: bool,
    },

    /// Send any request to the API, with your key, and print the answer.
    #[command(
        after_help = "Examples:\n  mimic api /api/records?type=spell\n  mimic api /api/check --data '{\"inputs\": [{\"ref\": \"lizardfolk\"}]}'\n  mimic api -X DELETE /api/previews/q8Zr2mX4kT9vB1nC5pL7wA\n\nThe API: https://mimic.unlaunched.dev/docs/api"
    )]
    Api {
        /// The path: /api/records
        path: String,
        /// The method. Default: GET, or POST with --data
        #[arg(long, short = 'X')]
        method: Option<String>,
        /// The body: JSON text, @file, or - for stdin
        #[arg(long, short = 'd', value_name = "BODY")]
        data: Option<String>,
        /// A header to send: 'If-Match: <etag>' (repeatable)
        #[arg(long = "header", short = 'H', value_name = "NAME: VALUE")]
        headers: Vec<String>,
    },

    /// How to use mimic, task by task, for AI agents: which commands to run, in what order, and
    /// what their answers mean. Needs no key.
    #[command(
        after_help = "Install it as an agent skill:\n  mkdir -p ~/.claude/skills/mimic\n  mimic guide --skill > ~/.claude/skills/mimic/SKILL.md\n\n(Or the skills folder your agent reads.) The skill tells the agent to run `mimic guide`."
    )]
    Guide {
        /// Print the agent skill (SKILL.md) that points to this guide, instead
        #[arg(long)]
        skill: bool,
    },

    /// Which mimic this is: its version on stdout, and where it runs from on stderr.
    Version,
}

const FLOW_ABOUT: &str = "\
One step of a wizard, as JSON: for scripts and agents, which can't answer questions at a terminal.

The server keeps nothing between steps. Each call sends every answer so far and prints what the
server says next, exactly as it said it:

  {\"said\": [...], \"step\": {\"index\": 0, \"key\": [...], \"kind\": \"select\", \"options\": [...]},
   \"base_etag\": \"...\", \"fingerprint\": \"...\"}    the next question
  {\"done\": true, \"saved\": [{\"id\": ..., \"etag\": ...}], \"changes\": [...]}  the end

To answer, call again with the answers so far plus {\"key\": <the step's key>, \"value\": <answer>},
and the base_etag and fingerprint the step sent. An answer is a string (text, formula, integer),
true/false (confirm), an option's value (select), a list of values (checkbox), or an object by
field name (form). The last question saves; nothing is saved before it.

  mimic flow level-up george
  mimic flow level-up george --answers '[{\"key\": [\"HP gained ...\", 1], \"value\": \"8\"}]' \\
      --base-etag 5d41... --fingerprint 41ab...

Exits 0 for a question or the end; 1 if the server turned an answer down (422: its problems and the
step again; 409: drop the answers from the step's index on; 412: start again).

More: https://mimic.unlaunched.dev/docs/api (Flows)";
