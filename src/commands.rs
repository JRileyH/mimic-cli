//! What each command does. Every one is requests to the server `mimic config` shows; nothing is
//! written to the folder you're in unless you ask for it with `--out`.

use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use inquire::{Confirm, Password, PasswordDisplayMode};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::api::{
    CheckResult, Meta, Preview, RecordList, RecordSaved, RecordSummary, RenderResult,
};
use crate::bundle::{read_bundle, Bundle};
use crate::cli::{Cli, Command};
use crate::client::{parse, problem_error, problems_of, segment, Client};
use crate::error::{Error, Result};
use crate::flow::{self, Memory};
use crate::home::{self, Source, API_KEY, HOST};
use crate::inputs::{display_path, library_id, looks_like_path, slug_problem, slugify};
use crate::out::{is_folder, out_problem};
use crate::{ask, VERSION};

const TIMEOUT: Duration = Duration::from_secs(300);

pub fn dispatch(cli: Cli) -> Result<()> {
    let json = cli.json;
    match cli.command {
        Command::List { type_name } => list(json, type_name),
        Command::Get { reference, out } => get(json, &reference, out),
        Command::Store { path, slug, force } => store(json, &path, slug, force),
        Command::Delete { reference, yes } => delete(json, &reference, yes),
        Command::Check { inputs } => check(json, &inputs),
        Command::Render {
            output,
            inputs,
            out,
            options,
        } => render(json, &output, &inputs, &out, &options),
        Command::Preview { inputs, no_open } => preview(json, &inputs, no_open),
        Command::Create { type_name } => create(json, &type_name),
        Command::LevelUp { character } => level_up(json, &character),
        Command::Edit { reference } => edit(json, &reference),
        Command::Flow {
            name,
            reference,
            answers,
            base_etag,
            fingerprint,
        } => flow_step(
            &name,
            reference.as_deref(),
            &answers,
            base_etag,
            fingerprint,
        ),
        Command::Auth { host, remove } => auth(json, host, remove),
        Command::Config { name, value } => config(json, name, value),
        Command::Info => info(json),
        Command::Schema { kind, example } => schema(&kind, example),
        Command::Api {
            path,
            method,
            data,
            headers,
        } => api(&path, method, data, &headers),
        Command::Guide { skill } => guide(skill),
        Command::Version => version(json),
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The server, with its key.
fn connect() -> Result<Client> {
    let host = home::host();
    let Some(key) = home::api_key() else {
        return Err(Error::msg(format!(
            "no API key for {host} yet: make one at {host}/account, then run `mimic auth`"
        )));
    };
    Ok(Client::new(&host, Some(key), TIMEOUT))
}

fn print_json(value: &Value) {
    println!("{}", serde_json::to_string_pretty(value).expect("JSON"));
}

fn cwd() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// A `--data`/`--answers` value: the text itself, `@file`, or `-` for stdin.
fn read_arg(value: &str) -> Result<String> {
    if value == "-" {
        let mut text = String::new();
        io::stdin()
            .read_to_string(&mut text)
            .map_err(|error| Error::msg(format!("can't read stdin: {error}")))?;
        return Ok(text);
    }
    if let Some(path) = value.strip_prefix('@') {
        return fs::read_to_string(path)
            .map_err(|error| Error::msg(format!("{path}: can't be read: {error}")));
    }
    Ok(value.to_string())
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// `https://x/` -> `https://x`, or why it isn't a server's URL.
fn normalize_host(value: &str) -> Result<String> {
    let value = value.trim().trim_end_matches('/');
    if !(value.starts_with("https://") || value.starts_with("http://")) {
        return Err(Error::msg(format!(
            "\"{value}\": give a URL starting with https:// (or http://)"
        )));
    }
    Ok(value.to_string())
}

/// A record in the library, by its id, slug or name.
fn resolve(client: &Client, reference: &str) -> Result<RecordSummary> {
    let reference = reference.trim();
    if looks_like_path(reference) {
        return Err(Error::msg(format!(
            "\"{reference}\" is a path: this works on a record in your library. Store it first \
             (mimic store {reference}), then name it by its slug"
        )));
    }
    let records = client.get::<RecordList>("/api/records")?.records;
    if let Some(record) = records.iter().find(|record| record.id == reference) {
        return Ok(record.clone());
    }
    let lower = reference.to_lowercase();
    let slugged = slugify(reference);
    let tests: [&dyn Fn(&RecordSummary) -> bool; 3] = [
        &|record| record.slug == reference,
        &|record| record.name.to_lowercase() == lower,
        &|record| !slugged.is_empty() && record.slug == slugged,
    ];
    for test in tests {
        let found: Vec<&RecordSummary> = records.iter().filter(|record| test(record)).collect();
        match found.as_slice() {
            [] => continue,
            [one] => return Ok((*one).clone()),
            several => {
                return Err(Error::list(
                    format!("\"{reference}\" is more than one record: give its full id:"),
                    several
                        .iter()
                        .map(|record| format!("{}  ({})", record.id, record.name))
                        .collect(),
                ))
            }
        }
    }
    Err(Error::msg(format!(
        "nothing called \"{reference}\" in your library (mimic list shows what's there)"
    )))
}

fn meta(client: &Client) -> Result<Meta> {
    client.get("/api")
}

// ---------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------

fn list(json: bool, type_name: Option<String>) -> Result<()> {
    let client = connect()?;
    let path = match &type_name {
        Some(kind) => format!("/api/records?type={}", segment(kind.trim())),
        None => "/api/records".to_string(),
    };
    let answer = client.get_json(&path)?;
    if json {
        print_json(&answer);
        return Ok(());
    }
    let records: RecordList = parse(answer)?;
    let width = records
        .records
        .iter()
        .map(|record| record.id.len())
        .max()
        .unwrap_or(0);
    for record in &records.records {
        println!("{:width$}  {}", record.id, record.name);
    }
    eprintln!("{} record(s)", records.records.len());
    Ok(())
}

fn get(json: bool, reference: &str, out: Option<PathBuf>) -> Result<()> {
    let client = connect()?;
    let record = resolve(&client, reference)?;
    let reply = client.call(
        "GET",
        &format!("/api/records/{}", segment(&record.id)),
        None,
        &[],
        &[],
    )?;
    if let Some(out) = out {
        if let Some(parent) = out.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(&out, &reply.body)
            .map_err(|error| Error::msg(format!("{}: {error}", out.display())))?;
        if json {
            print_json(
                &json!({"id": record.id, "etag": reply.etag.or(Some(record.etag)), "path": display_path(&out)}),
            );
        } else {
            println!("{}", display_path(&out));
        }
        return Ok(());
    }
    if json {
        let text = String::from_utf8_lossy(&reply.body).into_owned();
        let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        print_json(
            &json!({"id": record.id, "type": record.kind, "etag": reply.etag.or(Some(record.etag)), "record": parsed}),
        );
        return Ok(());
    }
    let mut stdout = io::stdout();
    stdout.write_all(&reply.body)?;
    if !reply.body.ends_with(b"\n") && stdout.is_terminal() {
        println!();
    }
    Ok(())
}

fn store(json: bool, file: &str, slug: Option<String>, force: bool) -> Result<()> {
    if !looks_like_path(file) {
        return Err(Error::msg(format!(
            "\"{file}\": give the path to a file (ending in .json). Storing a published monster, \
             spell or item from the web by its name or a link is planned, not here yet."
        )));
    }
    let path = crate::inputs::expand_tilde(file);
    let shown = display_path(&path);
    let text = match fs::read(&path) {
        Ok(bytes) => String::from_utf8(bytes)
            .map_err(|_| Error::msg(format!("{shown}: can't be read: it isn't UTF-8 text")))?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(Error::msg(format!("{shown}: file not found")))
        }
        Err(error) => return Err(Error::msg(format!("{shown}: can't be read: {error}"))),
    };
    let raw: Value = serde_json::from_str(&text).map_err(|error| {
        let message = error.to_string();
        let message = message
            .split(" at line ")
            .next()
            .unwrap_or(&message)
            .to_string();
        Error::list(
            "Not stored:",
            vec![format!(
                "{shown}: invalid JSON at line {}, column {}: {message}",
                error.line(),
                error.column()
            )],
        )
    })?;
    let Some(type_name) = raw
        .get("type")
        .and_then(Value::as_str)
        .filter(|kind| !kind.is_empty())
    else {
        return Err(Error::list(
            "Not stored:",
            vec![format!(
                "{shown}: \"type\" is missing: say what this file is, e.g. \"type\": \"monster\""
            )],
        ));
    };
    let slug =
        slug.unwrap_or_else(|| slugify(raw.get("name").and_then(Value::as_str).unwrap_or("")));
    if let Some(problem) = slug_problem(&slug) {
        return Err(Error::msg(format!("--slug \"{slug}\": {problem}")));
    }
    let record_id = library_id(type_name, &slug);
    let client = connect()?;
    let headers = if force {
        vec![]
    } else {
        vec![("If-None-Match".to_string(), "*".to_string())]
    };
    let reply = client.send(
        "PUT",
        &format!("/api/records/{}", segment(&record_id)),
        Some((text.into_bytes(), "application/json")),
        &headers,
    )?;
    match reply.status {
        412 => {
            return Err(Error::msg(format!(
            "{record_id} is in your library already: give another --slug, or --force to replace it"
        )))
        }
        422 => {
            let mut problems = problems_of(&reply.json()?);
            if problems
                .iter()
                .any(|problem| problem.contains("not by a file path"))
            {
                problems.push("Store each of those first and name it by its slug.".into());
            }
            return Err(Error::list("Not stored. Fix these first:", problems));
        }
        status if status >= 400 => return Err(problem_error(&reply, client.host())),
        _ => {}
    }
    let replaced = reply.status == 200;
    let saved: RecordSaved = reply.parse()?;
    if json {
        // For scripts and agents, which name records by their full id: no shorter name to find.
        print_json(
            &json!({"id": saved.id, "etag": saved.etag, "notes": saved.notes, "replaced": replaced}),
        );
        return Ok(());
    }
    // For a person: the slug alone, unless a record of another type has the same one.
    let by_slug: CheckResult = client.post("/api/check", &json!({"inputs": [{"ref": slug}]}))?;
    let use_as = if by_slug.ok {
        slug.clone()
    } else {
        saved.id.clone()
    };
    println!(
        "{} {}",
        if replaced { "Replaced" } else { "Stored" },
        saved.id
    );
    for note in &saved.notes {
        eprintln!("  Note: {note}");
    }
    println!("Use it from anywhere as: {use_as}");
    Ok(())
}

fn delete(json: bool, reference: &str, yes: bool) -> Result<()> {
    let client = connect()?;
    let record = resolve(&client, reference)?;
    if !yes {
        if !io::stdin().is_terminal() {
            return Err(Error::msg(format!(
                "delete {} for good? Add --yes to say so (there's no terminal to ask at)",
                record.id
            )));
        }
        let sure = Confirm::new(&format!(
            "Delete {} ({}) from your library? It can't be undone.",
            record.id, record.name
        ))
        .with_default(false)
        .prompt()
        .map_err(|_| Error::Cancelled)?;
        if !sure {
            println!("Not deleted.");
            return Ok(());
        }
    }
    let headers = vec![("If-Match".to_string(), record.etag.clone())];
    let reply = client.call(
        "DELETE",
        &format!("/api/records/{}", segment(&record.id)),
        None,
        &headers,
        &[412],
    )?;
    if reply.status == 412 {
        return Err(Error::msg(format!(
            "{} changed while this was running: look at it again first",
            record.id
        )));
    }
    if json {
        print_json(&json!({"ok": true, "deleted": record.id}));
    } else {
        println!("Deleted {}", record.id);
    }
    Ok(())
}

fn check(json: bool, inputs: &[String]) -> Result<()> {
    let (bundle, local) = read_bundle(inputs, &cwd());
    let result = if bundle.inputs.is_empty() {
        CheckResult::default()
    } else {
        connect()?.post::<CheckResult>("/api/check", &bundle.to_value())?
    };
    let mut problems: Vec<Value> = local
        .iter()
        .map(|text| json!({"text": text, "label": null, "field": null}))
        .collect();
    for problem in &result.problems {
        let value = serde_json::to_value(problem).expect("JSON");
        if !problems.iter().any(|seen| seen["text"] == value["text"]) {
            problems.push(value);
        }
    }
    if json {
        print_json(&json!({
            "ok": problems.is_empty(),
            "problems": problems,
            "inputs": bundle.inputs.len(),
            "records_read": result.records_read,
        }));
        return if problems.is_empty() {
            Ok(())
        } else {
            Err(Error::Reported)
        };
    }
    if !problems.is_empty() {
        let texts = problems
            .iter()
            .map(|problem| problem["text"].as_str().unwrap_or_default().to_string())
            .collect();
        return Err(Error::list("Problems:", texts));
    }
    println!(
        "No problems: {} input(s), {} record(s) read.",
        bundle.inputs.len(),
        result.records_read
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Outputs
// ---------------------------------------------------------------------------

/// `--out -`: the file itself on stdout, and nothing else.
const STDOUT: &str = "-";

/// Whether a file of this media type is safe to print at a terminal. Unknown counts as text.
fn is_text(media_type: &str) -> bool {
    media_type.is_empty() || media_type.starts_with("text/") || media_type.ends_with("json")
}

/// `--option NAME=VALUE`s as the output's options say they're typed (`GET /api`).
pub fn render_options(meta: &Meta, output: &str, raw: &[String]) -> Result<Map<String, Value>> {
    let Some(info) = meta.outputs.iter().find(|info| info.name == output) else {
        let names: Vec<&str> = meta.outputs.iter().map(|info| info.name.as_str()).collect();
        return Err(Error::msg(format!(
            "there's no output called \"{output}\" (there are: {})",
            names.join(", ")
        )));
    };
    let mut options = Map::new();
    for item in raw {
        let Some((name, value)) = item.split_once('=') else {
            return Err(Error::msg(format!(
                "--option {item}: give NAME=VALUE, e.g. --option punch=true"
            )));
        };
        let (name, value) = (name.trim(), value.trim());
        let Some(option) = info.options.get(name) else {
            let known: Vec<&str> = info.options.keys().map(String::as_str).collect();
            let known = if known.is_empty() {
                "none".to_string()
            } else {
                known.join(", ")
            };
            return Err(Error::msg(format!(
                "--option {name}: {output} has no option called that (its options: {known})"
            )));
        };
        let wrong = |what: &str| Error::msg(format!("--option {name}={value}: {name} is {what}"));
        let parsed = match option.kind.as_str() {
            "boolean" => match value.to_lowercase().as_str() {
                "true" | "yes" | "1" | "on" => Value::Bool(true),
                "false" | "no" | "0" | "off" => Value::Bool(false),
                _ => return Err(wrong("true or false")),
            },
            "integer" => value
                .parse::<i64>()
                .map(Value::from)
                .map_err(|_| wrong("a whole number"))?,
            "string" => Value::String(value.to_string()),
            "keys" if value.starts_with('[') => serde_json::from_str(value)
                .map_err(|_| wrong("a list of keys: a,b or [\"a\",\"b\"]"))?,
            "keys" => Value::Array(
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|key| !key.is_empty())
                    .map(|key| Value::String(key.into()))
                    .collect(),
            ),
            "counts" if value.starts_with('{') => {
                serde_json::from_str(value).map_err(|_| wrong("counts by key: a:2,b:1"))?
            }
            "counts" => {
                let mut counts = Map::new();
                for pair in value
                    .split(',')
                    .map(str::trim)
                    .filter(|pair| !pair.is_empty())
                {
                    let (key, count) = pair
                        .rsplit_once([':', '='])
                        .ok_or_else(|| wrong("counts by key: a:2,b:1"))?;
                    let count: i64 = count
                        .trim()
                        .parse()
                        .map_err(|_| wrong("counts by key: a:2,b:1"))?;
                    counts.insert(key.trim().to_string(), Value::from(count));
                }
                Value::Object(counts)
            }
            _ => serde_json::from_str(value).unwrap_or_else(|_| Value::String(value.to_string())),
        };
        options.insert(name.to_string(), parsed);
    }
    Ok(options)
}

fn render(
    json: bool,
    output: &str,
    inputs: &[String],
    out: &str,
    raw_options: &[String],
) -> Result<()> {
    const HEADING: &str = "Nothing made. Fix these first:";
    let to_stdout = out == STDOUT;
    if to_stdout && json {
        return Err(Error::msg(
            "--out - writes the file itself to stdout, so there's no room for --json: leave one out",
        ));
    }
    let (bundle, problems) = read_bundle(inputs, &cwd());
    if !problems.is_empty() {
        return Err(Error::list(HEADING, problems));
    }
    let client = connect()?;
    let output = output.trim().to_lowercase();
    let mut body = bundle.to_value();
    body["output"] = Value::String(output.clone());
    if !raw_options.is_empty() {
        body["options"] = Value::Object(render_options(&meta(&client)?, &output, raw_options)?);
    }
    let reply = client.call("POST", "/api/renders", Some(&body), &[], &[422])?;
    if reply.status == 422 {
        return Err(Error::list(HEADING, problems_of(&reply.json()?)));
    }
    let answer = reply.json()?;
    let result: RenderResult = parse(answer.clone())?;
    let names: Vec<String> = result
        .artifacts
        .iter()
        .map(|artifact| artifact.name.clone())
        .collect();
    if to_stdout {
        let [artifact] = result.artifacts.as_slice() else {
            return Err(Error::list(
                HEADING,
                vec![format!(
                    "--out -: that made {} files, and stdout takes one: give a folder, e.g. --out {output}/",
                    names.len()
                )],
            ));
        };
        let mut stdout = io::stdout();
        if stdout.is_terminal() && !is_text(&artifact.media_type) {
            return Err(Error::list(
                HEADING,
                vec![format!(
                    "--out -: {} isn't text ({}): pipe it into something, or give --out a file",
                    artifact.name, artifact.media_type
                )],
            ));
        }
        let got = client.call("GET", &artifact.url, None, &[], &[])?;
        stdout.write_all(&got.body)?;
        stdout.flush()?;
        if !result.summary.is_empty() {
            eprintln!("{}", result.summary);
        }
        for warning in &result.warnings {
            eprintln!("  Note: {warning}");
        }
        return Ok(());
    }
    if let Some(problem) = out_problem(out, &names, &output) {
        return Err(Error::list(HEADING, vec![problem]));
    }
    let targets: Vec<PathBuf> = if is_folder(out) {
        names.iter().map(|name| Path::new(out).join(name)).collect()
    } else {
        vec![PathBuf::from(out)]
    };
    // Every file in hand before any is written. One that's there already, the same, isn't sent again.
    let mut downloaded = Vec::new();
    for (target, artifact) in targets.iter().zip(&result.artifacts) {
        let headers = match fs::read(target) {
            Ok(data) if target.is_file() => vec![(
                "If-None-Match".to_string(),
                format!("\"{}\"", sha256_hex(&data)),
            )],
            _ => vec![],
        };
        let got = client.call("GET", &artifact.url, None, &headers, &[])?;
        downloaded.push((
            target,
            if got.status == 304 {
                None
            } else {
                Some(got.body)
            },
        ));
    }
    let mut written = Vec::new();
    for (target, data) in downloaded {
        if let Some(data) = data {
            if let Some(parent) = target
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
            {
                fs::create_dir_all(parent)
                    .map_err(|error| Error::msg(format!("{}: {error}", parent.display())))?;
            }
            fs::write(target, data)
                .map_err(|error| Error::msg(format!("{}: {error}", target.display())))?;
        }
        written.push(display_path(target));
    }
    if json {
        print_json(&json!({
            "files": written,
            "summary": result.summary,
            "warnings": result.warnings,
            "artifacts": answer["artifacts"],
        }));
        return Ok(());
    }
    for path in &written {
        println!("{path}");
    }
    if !result.summary.is_empty() {
        eprintln!("{}", result.summary);
    }
    for warning in &result.warnings {
        eprintln!("  Note: {warning}");
    }
    Ok(())
}

/// Which preview each set of inputs opened, per server, so previewing the same inputs again updates
/// that page instead of opening another (`~/.config/mimic/previews.json`).
struct PreviewsOpened {
    known: Map<String, Value>,
}

impl PreviewsOpened {
    const FILE: &'static str = "previews.json";
    const KEEP: usize = 200;

    fn load() -> Self {
        let known = match home::read_json(Self::FILE) {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        PreviewsOpened { known }
    }

    fn key(host: &str, bundle: &Bundle) -> String {
        format!(
            "{host} {}",
            serde_json::to_string(&bundle.inputs).expect("JSON")
        )
    }

    fn get(&self, key: &str) -> Option<String> {
        self.known
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    fn keep(mut self, key: String, id: &str) {
        self.known.shift_remove(&key);
        self.known.insert(key, Value::String(id.to_string()));
        let extra = self.known.len().saturating_sub(Self::KEEP);
        let kept: Map<String, Value> = self.known.into_iter().skip(extra).collect();
        let _ = home::write_json(Self::FILE, &Value::Object(kept)); // forgetting only opens a new page next time
    }
}

fn preview(json: bool, inputs: &[String], no_open: bool) -> Result<()> {
    // Only the files need to exist here. Invalid ones still open: the page shows their problems.
    let (bundle, problems) = read_bundle(inputs, &cwd());
    if !problems.is_empty() {
        return Err(Error::list("Can't preview:", problems));
    }
    let client = connect()?;
    let body = bundle.to_value();
    let remembered = PreviewsOpened::load();
    let key = PreviewsOpened::key(client.host(), &bundle);
    let mut shown = None;
    if let Some(id) = remembered.get(&key) {
        let reply = client.call(
            "PUT",
            &format!("/api/previews/{}", segment(&id)),
            Some(&body),
            &[],
            &[404],
        )?;
        if reply.status == 200 {
            shown = Some(reply.json()?);
        }
    }
    let shown = match shown {
        Some(shown) => {
            drop(remembered);
            shown
        }
        None => {
            let made = client
                .call("POST", "/api/previews", Some(&body), &[], &[])?
                .json()?;
            let id = made
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            remembered.keep(key, &id);
            made
        }
    };
    let page: Preview = parse(shown.clone())?;
    if json {
        print_json(&shown);
    } else {
        println!("{}", page.url);
    }
    if page.open_pages > 0 {
        eprintln!("It's open already: that page updates by itself.");
    } else if !no_open && webbrowser::open(&page.url).is_err() {
        eprintln!("Open it in a browser: {}", page.url);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Wizards
// ---------------------------------------------------------------------------

/// Run a flow at the terminal; what the server said once it was done.
fn interactive(
    client: &Client,
    flow_name: &str,
    reference: Option<&str>,
    heading: &str,
) -> Result<flow::Done> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        let target = reference
            .map(|reference| format!(" {reference}"))
            .unwrap_or_default();
        return Err(Error::msg(format!(
            "this wizard asks questions at a terminal, and there isn't one. A script or an agent can \
             step through it with `mimic flow {flow_name}{target}` (see `mimic flow --help`)"
        )));
    }
    let mut memory = Memory::for_flow(flow_name, reference);
    if !memory.is_empty() {
        println!("Picking up where you left off: your earlier answers are filled in.");
    }
    match flow::run(
        client,
        flow_name,
        reference,
        &mut ask::Terminal,
        &mut memory,
    ) {
        Ok(done) => {
            memory.forget();
            if done.saved.is_empty() {
                println!("Not saved.");
            }
            for saved in &done.saved {
                println!("Saved {}", saved.id);
            }
            for change in &done.changes {
                println!("  {change}");
            }
            Ok(done)
        }
        Err(Error::Cancelled) => {
            println!("\nCancelled. Nothing was saved; your answers are kept for next time.");
            Err(Error::Reported)
        }
        Err(Error::Api {
            problems, message, ..
        }) => Err(Error::list(
            heading,
            if problems.is_empty() {
                vec![message]
            } else {
                problems
            },
        )),
        Err(error) => Err(error),
    }
}

fn done_json(done: &flow::Done) -> Value {
    json!({
        "saved": done.saved.iter().map(|saved| json!({"id": saved.id, "etag": saved.etag})).collect::<Vec<_>>(),
        "changes": done.changes,
    })
}

fn create(json: bool, type_name: &str) -> Result<()> {
    let client = connect()?;
    let type_name = type_name.trim().to_lowercase();
    let flow_name = format!("create-{type_name}");
    let meta = meta(&client)?;
    let flows = meta.flows();
    if !flows.contains(&flow_name.as_str()) {
        let kinds: Vec<&str> = flows
            .iter()
            .filter_map(|flow| flow.strip_prefix("create-"))
            .collect();
        return Err(Error::msg(format!(
            "there's no wizard for \"{type_name}\" (there are: {})",
            kinds.join(", ")
        )));
    }
    let done = interactive(&client, &flow_name, None, "Can't create that:")?;
    if json {
        print_json(&done_json(&done));
        return Ok(());
    }
    for saved in &done.saved {
        if let Some(slug) = saved.id.strip_prefix(&format!("{type_name}-")) {
            println!("Preview it with: mimic preview {slug}");
        }
    }
    Ok(())
}

fn level_up(json: bool, character: &str) -> Result<()> {
    if looks_like_path(character) {
        return Err(Error::msg(format!(
            "mimic level-up works on a character in your library: store it first (mimic store {character}), \
             then name it by its slug"
        )));
    }
    let client = connect()?;
    let done = interactive(&client, "level-up", Some(character), "Can't level up:")?;
    if json {
        print_json(&done_json(&done));
    } else if !done.saved.is_empty() {
        println!("New cards: mimic preview {character}");
    }
    Ok(())
}

fn edit(json: bool, reference: &str) -> Result<()> {
    let client = connect()?;
    let record = resolve(&client, reference)?;
    let meta = meta(&client)?;
    let flows = meta.flows_for(&record.kind);
    let Some(flow_name) = flows.iter().find(|flow| flow.starts_with("edit")) else {
        return Err(Error::msg(format!(
            "there's no wizard to edit a {} yet",
            record.kind
        )));
    };
    let done = interactive(&client, flow_name, Some(&record.id), "Can't edit:")?;
    if json {
        print_json(&done_json(&done));
    }
    Ok(())
}

fn flow_step(
    name: &str,
    reference: Option<&str>,
    answers: &str,
    base_etag: Option<String>,
    fingerprint: Option<String>,
) -> Result<()> {
    let text = read_arg(answers)?;
    let answers: Value = serde_json::from_str(&text)
        .map_err(|error| Error::msg(format!("--answers isn't JSON: {error}")))?;
    let Value::Array(answers) = answers else {
        return Err(Error::msg(
            "--answers: give a JSON list: [{\"key\": [...], \"value\": ...}, ...]",
        ));
    };
    let client = connect()?;
    let body = flow::request_body(
        reference,
        &answers,
        &flow::Tokens {
            base_etag,
            fingerprint,
        },
    );
    let reply = client.call(
        "POST",
        &format!("/api/flows/{}", segment(name)),
        Some(&body),
        &[],
        &[409, 412, 422],
    )?;
    let answer = reply.json()?;
    print_json(&answer);
    if reply.status >= 400 {
        eprintln!(
            "{}",
            crate::style::red_err(&format!(
                "{}: {}",
                reply.status,
                crate::client::first_problem(&answer)
            ))
        );
        return Err(Error::Reported);
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

/// The key, asked for without showing it, or read from stdin when that isn't a terminal.
fn read_key(host: &str) -> Result<String> {
    let key = if io::stdin().is_terminal() {
        Password::new(&format!("API key for {host}"))
            .without_confirmation()
            .with_display_mode(PasswordDisplayMode::Masked)
            .with_help_message(&format!(
                "make one at {host}/account (Read & write to store records and run wizards)"
            ))
            .prompt()
            .map_err(|_| Error::Cancelled)?
    } else {
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|error| Error::msg(format!("can't read the key from stdin: {error}")))?;
        line
    };
    let key = key.trim().to_string();
    if key.is_empty() {
        return Err(Error::msg(format!(
            "no key given: make one at {host}/account"
        )));
    }
    Ok(key)
}

fn auth(json: bool, host_flag: Option<String>, remove: bool) -> Result<()> {
    if remove {
        let path = home::save(API_KEY, None)?;
        if json {
            print_json(&json!({"ok": true, "removed": true, "file": display_path(&path)}));
        } else {
            println!("Key removed from {}", display_path(&path));
        }
        return Ok(());
    }
    let host = match &host_flag {
        Some(host) => normalize_host(host)?,
        None => home::host(),
    };
    let key = read_key(&host)?;
    let client = Client::new(&host, Some(key.clone()), Duration::from_secs(20));
    let meta: Meta = match client.get("/api") {
        Ok(meta) => meta,
        Err(Error::Api { status: 401, .. }) => {
            return Err(Error::msg(format!(
                "that key doesn't work on {host}: it may be mistyped, revoked or expired. Make a new one at {host}/account"
            )))
        }
        Err(error) => return Err(error),
    };
    if host_flag.is_some() {
        home::save(HOST, Some(&host))?;
    }
    let path = home::save(API_KEY, Some(&key))?;
    if json {
        print_json(
            &json!({"ok": true, "host": host, "server_version": meta.version, "file": display_path(&path)}),
        );
    } else {
        println!("That key works on {host} (mimic {}).", meta.version);
        println!("Kept in {} (readable only by you).", display_path(&path));
    }
    if matches!(home::setting(API_KEY), Some((_, Source::Environment))) {
        eprintln!("Note: MIMIC_API_KEY is set in your environment, and it wins over the file.");
    }
    if host_flag.is_some() && matches!(home::setting(HOST), Some((_, Source::Environment))) {
        eprintln!("Note: MIMIC_HOST is set in your environment, and it wins over the file.");
    }
    Ok(())
}

fn source_name(source: Source) -> &'static str {
    match source {
        Source::Environment => "from the environment",
        Source::File => "from the file",
        Source::Default => "the default",
    }
}

fn config(json: bool, name: Option<String>, value: Option<String>) -> Result<()> {
    match (name.as_deref(), value) {
        (None, _) => {
            let (host, host_source) = home::host_and_source();
            let key = home::setting(API_KEY);
            if json {
                print_json(&json!({
                    "host": host,
                    "host_source": source_name(host_source),
                    "key": key.as_ref().map(|(key, _)| home::masked(key)),
                    "key_source": key.as_ref().map(|(_, source)| source_name(*source)),
                    "file": display_path(&home::env_path()),
                    "home": display_path(&home::dir()),
                }));
                return Ok(());
            }
            println!("host: {host} ({})", source_name(host_source));
            match &key {
                Some((key, source)) => {
                    println!("key:  {} ({})", home::masked(key), source_name(*source))
                }
                None => println!("key:  (none: run mimic auth)"),
            }
            println!("file: {}", display_path(&home::env_path()));
            Ok(())
        }
        (Some("host"), None) => {
            let host = home::host();
            if json {
                print_json(&json!({"host": host}));
            } else {
                println!("{host}");
            }
            Ok(())
        }
        (Some("host"), Some(value)) => {
            let host = normalize_host(&value)?;
            let path = home::save(HOST, Some(&host))?;
            if json {
                print_json(&json!({"host": host, "file": display_path(&path)}));
            } else {
                println!("host: {host} (in {})", display_path(&path));
            }
            if matches!(home::setting(HOST), Some((_, Source::Environment))) {
                eprintln!(
                    "Note: MIMIC_HOST is set in your environment, and it wins over the file."
                );
            }
            if home::api_key().is_none() {
                eprintln!("Now keep its key: mimic auth");
            }
            Ok(())
        }
        (Some(other), _) => Err(Error::msg(format!(
            "\"{other}\": the one setting is host: mimic config host <url>"
        ))),
    }
}

fn info(json: bool) -> Result<()> {
    let client = connect()?;
    let answer = client.get_json("/api")?;
    if json {
        print_json(&answer);
        return Ok(());
    }
    let meta: Meta = parse(answer)?;
    println!("mimic {} at {}", meta.version, client.host());
    println!("\nTypes, and their wizards:");
    for info in &meta.types {
        let flows = if info.flows.is_empty() {
            "-".to_string()
        } else {
            info.flows.join(", ")
        };
        println!("  {:<10} {flows}", info.name);
    }
    println!("\nOutputs (mimic render <output> ...):");
    for output in &meta.outputs {
        println!("  {:<10} {}", output.name, output.summary);
        println!("  {:<10} of: {}", "", output.renders.join(", "));
        for (name, option) in &output.options {
            println!(
                "  {:<10} --option {name}=<{}> (default {}): {}",
                "", option.kind, option.default, option.description
            );
        }
    }
    Ok(())
}

fn schema(kind: &str, example: bool) -> Result<()> {
    let kind = kind.trim().to_lowercase();
    let (folder, what) = if example {
        ("examples", "example")
    } else {
        ("schema", "schema")
    };
    // The docs hold none of your data: no key.
    let client = Client::new(&home::host(), None, Duration::from_secs(60));
    let reply = client.call(
        "GET",
        &format!("/docs/{folder}/{}.json", segment(&kind)),
        None,
        &[],
        &[404],
    )?;
    if reply.status == 404 {
        let any = if example {
            ""
        } else {
            ", or record for any of them"
        };
        return Err(Error::msg(format!(
            "no {what} for \"{kind}\": the types are character, monster, npc, spell, item, encounter, party, dungeon{any}"
        )));
    }
    io::stdout().write_all(&reply.body)?;
    if !reply.body.ends_with(b"\n") {
        println!();
    }
    Ok(())
}

fn api(path: &str, method: Option<String>, data: Option<String>, headers: &[String]) -> Result<()> {
    let client = connect()?;
    let path = if path.starts_with('/') || path.starts_with("http") {
        path.to_string()
    } else {
        format!("/{path}")
    };
    let method = method
        .map(|method| method.to_uppercase())
        .unwrap_or_else(|| if data.is_some() { "POST" } else { "GET" }.into());
    let mut sent = Vec::new();
    for header in headers {
        let Some((name, value)) = header.split_once(':') else {
            return Err(Error::msg(format!("-H {header}: give 'Name: value'")));
        };
        sent.push((name.trim().to_string(), value.trim().to_string()));
    }
    let body = match data {
        Some(data) => Some((read_arg(&data)?.into_bytes(), "application/json")),
        None => None,
    };
    let reply = client.send(&method, &path, body, &sent)?;
    let mut stdout = io::stdout();
    match serde_json::from_slice::<Value>(&reply.body) {
        Ok(value) if reply.is_json() => print_json(&value),
        _ => stdout.write_all(&reply.body)?,
    }
    if reply.status >= 400 {
        eprintln!(
            "{}",
            crate::style::red_err(&format!("HTTP {}", reply.status))
        );
        return Err(Error::Reported);
    }
    Ok(())
}

fn guide(skill: bool) -> Result<()> {
    let text = if skill {
        crate::guide::SKILL.to_string()
    } else {
        crate::guide::text(&home::host())
    };
    io::stdout().write_all(text.as_bytes())?;
    Ok(())
}

fn version(json: bool) -> Result<()> {
    let exe = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "?".into());
    if json {
        print_json(&json!({"version": VERSION, "executable": exe}));
    } else {
        println!("mimic {VERSION}");
        eprintln!("Running from {exe}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> Meta {
        parse(json!({
            "app": "mimic", "version": "0.1.0", "fingerprint": "f", "types": [],
            "outputs": [{"name": "cards", "summary": "", "media_type": "application/pdf", "renders": [], "options": {
                "punch": {"type": "boolean", "default": false, "description": ""},
                "leave_out": {"type": "keys", "default": [], "description": ""},
                "copies": {"type": "counts", "default": {}, "description": ""}}},
              {"name": "module", "summary": "", "media_type": "application/pdf", "renders": [], "options": {
                "style": {"type": "string", "default": "print", "description": ""}}}]
        }))
        .unwrap()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn options_are_typed_as_the_server_says() {
        let options = render_options(
            &meta(),
            "cards",
            &strings(&["punch=yes", "leave_out=a, b", "copies=george:2,bear=3"]),
        )
        .unwrap();
        assert_eq!(
            Value::Object(options),
            json!({"punch": true, "leave_out": ["a", "b"], "copies": {"george": 2, "bear": 3}})
        );
        let options = render_options(&meta(), "module", &strings(&["style=color"])).unwrap();
        assert_eq!(options["style"], "color");
    }

    #[test]
    fn options_that_wont_do() {
        let fails = |output: &str, raw: &str| {
            render_options(&meta(), output, &strings(&[raw]))
                .unwrap_err()
                .to_string()
        };
        assert!(fails("cards", "punch").contains("NAME=VALUE"));
        assert!(fails("cards", "punch=maybe").contains("true or false"));
        assert!(fails("cards", "style=x").contains("its options: copies, leave_out, punch"));
        assert!(
            fails("nope", "a=b").contains("no output called \"nope\" (there are: cards, module)")
        );
    }

    #[test]
    fn hosts() {
        assert_eq!(normalize_host(" https://x.dev/ ").unwrap(), "https://x.dev");
        assert!(normalize_host("x.dev").is_err());
    }
}
