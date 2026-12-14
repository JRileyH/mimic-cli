//! Every command, run as the binary, against a mock server answering as the docs say the real one
//! does (tests/fixtures/responses, checked against the spec by contract.rs).

mod common;

use std::fs;

use clap::CommandFactory;
use common::{fixture, fixture_json, World, KEY};
use mockito::Matcher;
use predicates::prelude::*;
use serde_json::{json, Value};

fn stdout_of(assert: &assert_cmd::assert::Assert) -> String {
    String::from_utf8(assert.get_output().stdout.clone()).unwrap()
}

fn stderr_of(assert: &assert_cmd::assert::Assert) -> String {
    String::from_utf8(assert.get_output().stderr.clone()).unwrap()
}

fn json_out(assert: &assert_cmd::assert::Assert) -> Value {
    serde_json::from_slice(&assert.get_output().stdout).expect("stdout is JSON")
}

// ---------------------------------------------------------------------------
// The command line itself
// ---------------------------------------------------------------------------

#[test]
fn no_arguments_lists_every_command() {
    let world = World::new();
    let assert = world.mimic().assert().code(2);
    let help = format!("{}{}", stdout_of(&assert), stderr_of(&assert));
    for command in mimic::cli::Cli::command().get_subcommands() {
        let name = command.get_name();
        assert!(
            help.contains(&format!("\n  {name} ")),
            "`{name}` isn't in the help:\n{help}"
        );
    }
    assert!(help.contains("--json"));
}

#[test]
fn version_is_only_the_version_on_stdout() {
    let world = World::new();
    world
        .mimic()
        .arg("version")
        .assert()
        .success()
        .stdout(format!("mimic {}\n", env!("CARGO_PKG_VERSION")))
        .stderr(predicate::str::starts_with("Running from "));
}

#[test]
fn a_server_that_cant_be_reached_says_so() {
    let world = World::new();
    world
        .mimic()
        .env("MIMIC_HOST", "http://127.0.0.1:9")
        .arg("list")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "can't reach the server at http://127.0.0.1:9",
        ));
}

#[test]
fn no_key_says_how_to_get_one() {
    let world = World::new();
    world
        .mimic()
        .env_remove("MIMIC_API_KEY")
        .arg("list")
        .assert()
        .failure()
        .stderr(predicate::str::contains("/account, then run `mimic auth`"));
}

#[test]
fn a_key_the_server_turns_down_says_to_run_auth() {
    let mut world = World::new();
    world.json(
        "GET",
        "/api/records",
        401,
        r#"{"problems": [{"text": "no such key"}]}"#,
    );
    let assert = world.mimic().args(["list", "--json"]).assert().failure();
    assert!(stderr_of(&assert).contains("turned the key down"));
    assert!(stderr_of(&assert).contains("mimic auth"));
    let body = json_out(&assert);
    assert_eq!(body["ok"], false);
    assert_eq!(body["status"], 401);
}

// ---------------------------------------------------------------------------
// auth and config: ~/.config/mimic
// ---------------------------------------------------------------------------

#[test]
fn auth_tries_the_key_then_keeps_it_where_only_you_can_read_it() {
    let mut world = World::new();
    let tried = world
        .server
        .mock("GET", "/api")
        .match_header("authorization", "Bearer mimic_brand_new_key_9876")
        .with_header("content-type", "application/json")
        .with_body(fixture("meta"))
        .create();
    let url = world.server.url();
    world
        .mimic_from_file()
        .args(["auth", "--host", &url])
        .write_stdin("mimic_brand_new_key_9876\n")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "That key works on {url} (mimic 0.1.0)."
        )))
        .stdout(predicate::str::contains("~/.config/mimic/.env"));
    tried.assert();
    let env = world.mimic_home().join(".env");
    assert_eq!(
        fs::read_to_string(&env).unwrap(),
        format!("MIMIC_HOST={url}\nMIMIC_API_KEY=mimic_brand_new_key_9876\n")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&env).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(world.mimic_home())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }

    // From then on, the file is where the host and key come from.
    world
        .mimic_from_file()
        .arg("config")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "host: {url} (from the file)"
        )))
        .stdout(predicate::str::contains(
            "key:  mimic_…9876 (from the file)",
        ));

    world
        .mimic_from_file()
        .args(["auth", "--remove"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(&env).unwrap(),
        format!("MIMIC_HOST={url}\n")
    );
}

#[test]
fn auth_keeps_nothing_if_the_key_doesnt_work() {
    let mut world = World::new();
    world
        .server
        .mock("GET", "/api")
        .with_status(401)
        .with_body(r#"{"problems": [{"text": "revoked"}]}"#)
        .create();
    let url = world.server.url();
    world
        .mimic_from_file()
        .args(["auth", "--host", &url])
        .write_stdin("mimic_revoked_key_0000\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains(format!(
            "that key doesn't work on {url}"
        )));
    assert!(!world.mimic_home().join(".env").exists());
}

#[test]
fn auth_needs_a_key() {
    let world = World::new();
    world
        .mimic()
        .arg("auth")
        .write_stdin("\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("no key given"));
}

#[test]
fn config_starts_at_the_hosted_server_and_sets_another() {
    let world = World::new();
    world
        .mimic_from_file()
        .arg("config")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "host: https://mimic.unlaunched.dev (the default)",
        ))
        .stdout(predicate::str::contains("key:  (none: run mimic auth)"));
    world
        .mimic_from_file()
        .args(["config", "host", "http://localhost:8765/"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "host: http://localhost:8765 (in ~/.config/mimic/.env)",
        ))
        .stderr(predicate::str::contains("Now keep its key: mimic auth"));
    world
        .mimic_from_file()
        .args(["config", "host"])
        .assert()
        .success()
        .stdout("http://localhost:8765\n");
    world
        .mimic_from_file()
        .args(["config", "host", "localhost:8765"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "give a URL starting with https://",
        ));
}

#[test]
fn mimic_home_moves_everything() {
    let world = World::new();
    let elsewhere = world.home.path().join("elsewhere");
    world
        .mimic_from_file()
        .env("MIMIC_HOME", &elsewhere)
        .args(["config", "host", "https://example.test"])
        .assert()
        .success();
    assert!(elsewhere.join(".env").is_file());
    assert!(!world.mimic_home().exists());
}

#[test]
fn the_folder_is_config_mimic_and_follows_xdg_config_home() {
    let world = World::new();
    world
        .mimic_from_file()
        .env_remove("MIMIC_HOME")
        .args(["config", "host", "https://example.test"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(in ~/.config/mimic/.env)"));
    assert!(world.home.path().join(".config/mimic/.env").is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&world.home.path().join(".config/mimic")), 0o700);
        // ~/.config is everyone's: making it doesn't lock it down.
        assert_ne!(mode(&world.home.path().join(".config")), 0o700);
    }

    let xdg = world.home.path().join("xdg");
    world
        .mimic_from_file()
        .env_remove("MIMIC_HOME")
        .env("XDG_CONFIG_HOME", &xdg)
        .args(["config", "host", "https://other.test"])
        .assert()
        .success();
    assert!(xdg.join("mimic/.env").is_file());
}

// ---------------------------------------------------------------------------
// Records
// ---------------------------------------------------------------------------

#[test]
fn list_shows_ids_and_names() {
    let mut world = World::new();
    world.library();
    let assert = world.mimic().arg("list").assert().success();
    let out = stdout_of(&assert);
    assert!(out.contains("monster-lizardfolk  Lizardfolk\n"), "{out}");
    assert!(out.contains("character-george    George\n"), "{out}");
    assert!(stderr_of(&assert).contains("3 record(s)"));
}

#[test]
fn list_narrows_by_type_and_prints_json() {
    let mut world = World::new();
    world
        .server
        .mock("GET", "/api/records")
        .match_query(Matcher::UrlEncoded("type".into(), "spell".into()))
        .with_header("content-type", "application/json")
        .with_body(r#"{"records": [{"id": "spell-moonbeam", "type": "spell", "slug": "moonbeam", "name": "Moonbeam", "etag": "7d79"}]}"#)
        .create();
    let assert = world
        .mimic()
        .args(["list", "--type", "spell", "--json"])
        .assert()
        .success();
    assert_eq!(json_out(&assert)["records"][0]["id"], "spell-moonbeam");
}

#[test]
fn get_finds_a_record_by_id_slug_or_name_and_prints_it_as_stored() {
    let mut world = World::new();
    world.library().expect(3);
    let stored = "{\n  \"type\": \"monster\",\n    \"name\": \"Lizardfolk\"\n}\n";
    world
        .server
        .mock("GET", "/api/records/monster-lizardfolk")
        .with_header("etag", "\"5d41\"")
        .with_body(stored)
        .expect(3)
        .create();
    for reference in ["monster-lizardfolk", "lizardfolk", "lizardFOLK"] {
        world
            .mimic()
            .args(["get", reference])
            .assert()
            .success()
            .stdout(stored);
    }
}

#[test]
fn get_writes_to_out_and_says_where() {
    let mut world = World::new();
    world.library();
    world
        .server
        .mock("GET", "/api/records/spell-moonbeam")
        .with_body("{\"type\": \"spell\"}")
        .create();
    world
        .mimic()
        .args(["get", "Moonbeam", "--out", "spells/moonbeam.json"])
        .assert()
        .success()
        .stdout("spells/moonbeam.json\n");
    assert_eq!(
        fs::read_to_string(world.path("spells/moonbeam.json")).unwrap(),
        "{\"type\": \"spell\"}"
    );
}

#[test]
fn a_name_that_finds_several_records_lists_their_ids() {
    let mut world = World::new();
    world.json(
        "GET",
        "/api/records",
        200,
        r#"{"records": [
            {"id": "monster-wolf", "type": "monster", "slug": "wolf", "name": "Wolf", "etag": "a"},
            {"id": "npc-wolf", "type": "npc", "slug": "wolf", "name": "Wolf", "etag": "b"}]}"#,
    );
    world
        .mimic()
        .args(["get", "wolf"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "\"wolf\" is more than one record: give its full id:",
        ))
        .stderr(predicate::str::contains("  monster-wolf  (Wolf)"))
        .stderr(predicate::str::contains("  npc-wolf  (Wolf)"));
    world
        .mimic()
        .args(["get", "bear"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "nothing called \"bear\" in your library",
        ));
}

#[test]
fn store_sends_the_file_as_written_and_never_over_one_already_there() {
    let mut world = World::new();
    let text = "{\"type\": \"monster\",\n \"name\": \"Lizardfolk Shaman\"}\n";
    world.file("Notes/shaman.json", text);
    let put = world
        .server
        .mock("PUT", "/api/records/monster-lizardfolk-shaman")
        .match_header("authorization", format!("Bearer {KEY}").as_str())
        .match_header("if-none-match", "*")
        .match_body(Matcher::Exact(text.into()))
        .with_status(201)
        .with_body(fixture("record-saved"))
        .create();
    world
        .server
        .mock("POST", "/api/check")
        .match_body(Matcher::Json(
            json!({"inputs": [{"ref": "lizardfolk-shaman"}]}),
        ))
        .with_body(r#"{"ok": true, "problems": [], "records_read": 1, "files": {}}"#)
        .create();
    world
        .mimic()
        .args(["store", "Notes/shaman.json"])
        .assert()
        .success()
        .stdout("Stored monster-lizardfolk-shaman\nUse it from anywhere as: lizardfolk-shaman\n")
        .stderr(predicate::str::contains("Note: monster-lizardfolk-shaman: spellcasting.spells[3]: no spell called \"Shillelagh\""));
    put.assert();
}

#[test]
fn store_json_answers_with_the_id_and_asks_nothing_more() {
    let mut world = World::new();
    world.file(
        "Notes/shaman.json",
        r#"{"type": "monster", "name": "Lizardfolk Shaman"}"#,
    );
    world
        .server
        .mock("PUT", "/api/records/monster-lizardfolk-shaman")
        .with_status(201)
        .with_body(fixture("record-saved"))
        .create();
    let checked = world.server.mock("POST", "/api/check").expect(0).create();
    let assert = world
        .mimic()
        .args(["store", "Notes/shaman.json", "--json"])
        .assert()
        .success();
    let saved = fixture_json("record-saved");
    assert_eq!(
        json_out(&assert),
        json!({"id": saved["id"], "etag": saved["etag"], "notes": saved["notes"], "replaced": false})
    );
    checked.assert();
}

#[test]
fn store_says_when_the_slug_is_taken_and_force_replaces_it() {
    let mut world = World::new();
    world.file("wolf.json", r#"{"type": "monster", "name": "Dire Wolf"}"#);
    world
        .server
        .mock("PUT", "/api/records/monster-dire-wolf")
        .match_header("if-none-match", "*")
        .with_status(412)
        .create();
    world
        .mimic()
        .args(["store", "wolf.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "monster-dire-wolf is in your library already: give another --slug, or --force",
        ));

    world
        .server
        .mock("PUT", "/api/records/monster-wolfie")
        .match_header("if-none-match", Matcher::Missing)
        .with_status(200)
        .with_body(r#"{"id": "monster-wolfie", "etag": "e", "notes": []}"#)
        .create();
    world
        .server
        .mock("POST", "/api/check")
        .with_body(r#"{"ok": false, "problems": [{"text": "two"}], "records_read": 0}"#)
        .create();
    world
        .mimic()
        .args(["store", "wolf.json", "--slug", "wolfie", "--force"])
        .assert()
        .success()
        .stdout("Replaced monster-wolfie\nUse it from anywhere as: monster-wolfie\n");
}

#[test]
fn store_lists_the_servers_problems_and_what_to_do_about_paths() {
    let mut world = World::new();
    world.file("ambush.json", r#"{"type": "encounter", "name": "Ambush"}"#);
    world.json(
        "PUT",
        "/api/records/encounter-ambush",
        422,
        r#"{"problems": [{"text": "encounter-ambush: creatures[0]: name other records by id, slug or name, not by a file path", "label": null, "field": null}, {"text": "encounter-ambush: loot: unknown key"}]}"#,
    );
    world
        .mimic()
        .args(["store", "ambush.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Not stored. Fix these first:"))
        .stderr(predicate::str::contains(
            "  encounter-ambush: loot: unknown key",
        ))
        .stderr(predicate::str::contains(
            "  Store each of those first and name it by its slug.",
        ));
}

#[test]
fn store_checks_what_it_can_before_asking() {
    let world = World::new();
    world.file("broken.json", "{\n  \"type\": \"monster\",\n  oops\n}");
    world.file("untyped.json", r#"{"name": "X"}"#);
    world
        .mimic()
        .args(["store", "broken.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "broken.json: invalid JSON at line 3, column 3",
        ));
    world
        .mimic()
        .args(["store", "untyped.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("\"type\" is missing"));
    world
        .mimic()
        .args(["store", "lizardfolk"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("give the path to a file"));
    world
        .mimic()
        .args(["store", "untyped.json", "--slug", "Bad Slug"])
        .assert()
        .failure();
    world
        .mimic()
        .args(["store", "nope.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("nope.json: file not found"));
}

#[test]
fn delete_asks_unless_told_and_only_if_unchanged() {
    let mut world = World::new();
    world.library().expect(2);
    world
        .mimic()
        .args(["delete", "george"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "delete character-george for good? Add --yes",
        ));
    let deleted = world
        .server
        .mock("DELETE", "/api/records/character-george")
        .match_header("if-match", "0cc175b9c0f1b6a831c399e269772661")
        .with_status(204)
        .create();
    world
        .mimic()
        .args(["delete", "george", "--yes"])
        .assert()
        .success()
        .stdout("Deleted character-george\n");
    deleted.assert();
}

#[test]
fn check_sends_your_files_and_the_files_they_name() {
    let mut world = World::new();
    let ambush = r#"{"type": "encounter", "name": "Ambush", "creatures": [{"creature": "captain.json", "name": "Captain Ru'Kesh"}]}"#;
    let captain = r#"{"type": "monster", "name": "Red Sail Captain"}"#;
    world.file("Notes/ambush.json", ambush);
    world.file("Notes/captain.json", captain);
    let checked = world
        .server
        .mock("POST", "/api/check")
        .match_body(Matcher::Json(json!({
            "inputs": [{"ref": "lizardfolk", "count": 7, "name": ""}, {"ref": "Notes/ambush.json", "count": 1, "name": ""}],
            "files": {"Notes/ambush.json": ambush, "Notes/captain.json": captain},
            "refs": {"Notes/ambush.json": {"captain.json": "Notes/captain.json"}}
        })))
        .with_body(r#"{"ok": true, "problems": [], "records_read": 9, "files": {}}"#)
        .create();
    world
        .mimic()
        .args(["check", "lizardfolk:7", "Notes/ambush.json"])
        .assert()
        .success()
        .stdout("No problems: 2 input(s), 9 record(s) read.\n");
    checked.assert();
}

#[test]
fn check_lists_every_problem_and_exits_1() {
    let mut world = World::new();
    world.file("Notes/druid.json", r#"{"type": "character"}"#);
    world.json("POST", "/api/check", 200, &fixture("check-problems"));
    world
        .mimic()
        .args(["check", "Notes/druid.json", "missing.json"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("Problems:\n  missing.json: file not found\n  Notes/druid.json: spellcasting.spells[2]: no spell called \"Moonbem\""));

    let assert = world
        .mimic()
        .args(["check", "Notes/druid.json", "--json"])
        .assert()
        .code(1);
    let body = json_out(&assert);
    assert_eq!(body["ok"], false);
    assert_eq!(body["problems"][0]["field"], "spellcasting.spells[2]");
    assert_eq!(body["records_read"], 9);
}

// ---------------------------------------------------------------------------
// Outputs
// ---------------------------------------------------------------------------

const ARTIFACT: &str = "/api/artifacts/6f1e2d3c4b5a69788796a5b4c3d2e1f0/george.pdf";

#[test]
fn render_writes_the_file_and_says_where() {
    let mut world = World::new();
    let rendered = world
        .server
        .mock("POST", "/api/renders")
        .match_body(Matcher::Json(json!({
            "output": "cards", "files": {}, "refs": {},
            "inputs": [{"ref": "george", "count": 1, "name": ""}, {"ref": "potion-of-healing", "count": 2, "name": ""}]
        })))
        .with_body(fixture("render-cards"))
        .create();
    world
        .server
        .mock("GET", ARTIFACT)
        .match_header("if-none-match", Matcher::Missing)
        .with_body("%PDF-1.7 cards")
        .create();
    world
        .mimic()
        .args([
            "render",
            "cards",
            "george",
            "potion-of-healing:2",
            "--out",
            "session.pdf",
        ])
        .assert()
        .success()
        .stdout("session.pdf\n")
        .stderr(predicate::str::contains("14 folded card(s) on 4 page(s)"));
    rendered.assert();
    assert_eq!(
        fs::read_to_string(world.path("session.pdf")).unwrap(),
        "%PDF-1.7 cards"
    );
}

#[test]
fn rendering_the_same_again_downloads_nothing_new() {
    let mut world = World::new();
    world.file("session.pdf", "%PDF-1.7 cards");
    world.json("POST", "/api/renders", 200, &fixture("render-cards"));
    // The file already there is sent as its SHA-256, which is what the artifact's ETag is.
    let sha = {
        use sha2::{Digest, Sha256};
        Sha256::digest(b"%PDF-1.7 cards")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    };
    let asked = world
        .server
        .mock("GET", ARTIFACT)
        .match_header("if-none-match", format!("\"{sha}\"").as_str())
        .with_status(304)
        .create();
    world
        .mimic()
        .args(["render", "cards", "george", "--out", "session.pdf"])
        .assert()
        .success()
        .stdout("session.pdf\n");
    asked.assert();
    assert_eq!(
        fs::read_to_string(world.path("session.pdf")).unwrap(),
        "%PDF-1.7 cards"
    );
}

#[test]
fn render_needs_an_out_that_fits_and_writes_nothing_otherwise() {
    let mut world = World::new();
    world.json("POST", "/api/renders", 200, &fixture("render-cards"));
    let downloaded = world.server.mock("GET", ARTIFACT).expect(0).create();
    world
        .mimic()
        .args(["render", "cards", "george", "--out", "george.png"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Nothing made. Fix these first:\n  --out: cards makes .pdf files",
        ));
    downloaded.assert();
    assert!(!world.path("george.png").exists());
}

#[test]
fn render_images_into_a_folder() {
    let mut world = World::new();
    world.file(
        "captain.json",
        r#"{"type": "monster", "name": "Red Sail Captain"}"#,
    );
    let result = json!({
        "artifacts": [
            {"name": "captain-ru-kesh.png", "media_type": "image/png", "url": "/api/artifacts/k1/captain-ru-kesh.png", "bytes": 3},
            {"name": "potion.png", "media_type": "image/png", "url": "/api/artifacts/k1/potion.png", "bytes": 3}],
        "summary": "2 image(s)", "warnings": ["monster-x: traits[0] \"Hold Breath\": no raw_text, using the card text"], "files": {}
    });
    world
        .server
        .mock("POST", "/api/renders")
        .match_body(Matcher::PartialJson(json!({"output": "image", "inputs": [{"ref": "captain.json", "name": "Captain Ru'Kesh"}]})))
        .with_body(result.to_string())
        .create();
    world
        .server
        .mock("GET", "/api/artifacts/k1/captain-ru-kesh.png")
        .with_body("PNG1")
        .create();
    world
        .server
        .mock("GET", "/api/artifacts/k1/potion.png")
        .with_body("PNG2")
        .create();
    let assert = world
        .mimic()
        .args([
            "render",
            "image",
            "captain.json=Captain Ru'Kesh",
            "--out",
            "Stats/",
            "--json",
        ])
        .assert()
        .success();
    let body = json_out(&assert);
    assert_eq!(
        body["files"],
        json!(["Stats/captain-ru-kesh.png", "Stats/potion.png"])
    );
    assert_eq!(
        body["warnings"][0],
        "monster-x: traits[0] \"Hold Breath\": no raw_text, using the card text"
    );
    assert_eq!(
        fs::read_to_string(world.path("Stats/potion.png")).unwrap(),
        "PNG2"
    );
}

fn markdown_result(names: &[&str]) -> String {
    let artifacts: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "media_type": "text/markdown", "url": format!("/api/artifacts/k2/{name}"), "bytes": 9}))
        .collect();
    json!({"artifacts": artifacts, "summary": "1 note(s)", "warnings": ["character-mayre: no portrait"], "files": {}})
        .to_string()
}

#[test]
fn render_out_dash_prints_the_file_itself_and_nothing_else() {
    let mut world = World::new();
    world.file("mayre.json", r#"{"type": "character", "name": "Mayre"}"#);
    world
        .server
        .mock("POST", "/api/renders")
        .match_body(Matcher::PartialJson(
            json!({"output": "markdown", "inputs": [{"ref": "mayre.json"}]}),
        ))
        .with_body(markdown_result(&["Mayre.md"]))
        .create();
    world
        .server
        .mock("GET", "/api/artifacts/k2/Mayre.md")
        .with_body("# Mayre\n")
        .create();
    world
        .mimic()
        .args(["render", "markdown", "mayre.json", "--out", "-"])
        .assert()
        .success()
        .stdout("# Mayre\n")
        .stderr(predicate::str::contains("1 note(s)"))
        .stderr(predicate::str::contains(
            "Note: character-mayre: no portrait",
        ));
    assert!(!world.path("-").exists());
}

#[test]
fn render_out_dash_takes_one_file_and_no_json() {
    let mut world = World::new();
    world.json(
        "POST",
        "/api/renders",
        200,
        &markdown_result(&["Mayre.md", "Bear.md"]),
    );
    let downloaded = world
        .server
        .mock("GET", Matcher::Regex("^/api/artifacts/".into()))
        .expect(0)
        .create();
    world
        .mimic()
        .args(["render", "markdown", "mayre", "bear", "--out", "-"])
        .assert()
        .failure()
        .stdout("")
        .stderr(predicate::str::contains(
            "--out -: that made 2 files, and stdout takes one: give a folder, e.g. --out markdown/",
        ));
    downloaded.assert();
    let assert = world
        .mimic()
        .args(["render", "markdown", "mayre", "--out", "-", "--json"])
        .assert()
        .failure();
    assert!(stderr_of(&assert).contains("no room for --json"));
    assert_eq!(json_out(&assert)["ok"], false);
}

#[test]
fn render_options_are_typed_from_what_the_server_says() {
    let mut world = World::new();
    world.json("GET", "/api", 200, &fixture("meta"));
    let rendered = world
        .server
        .mock("POST", "/api/renders")
        .match_body(Matcher::PartialJson(
            json!({"output": "cards", "options": {"punch": true, "copies": {"george": 2}}}),
        ))
        .with_body(fixture("render-cards"))
        .create();
    world
        .server
        .mock("GET", ARTIFACT)
        .with_body("%PDF")
        .create();
    world
        .mimic()
        .args([
            "render",
            "cards",
            "george",
            "-o",
            "punch=true",
            "--option",
            "copies=george:2",
            "--out",
            "x.pdf",
        ])
        .assert()
        .success();
    rendered.assert();
    world
        .mimic()
        .args([
            "render",
            "cards",
            "george",
            "--option",
            "shiny=yes",
            "--out",
            "x.pdf",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "cards has no option called that (its options: copies, leave_out, punch)",
        ));
}

#[test]
fn render_problems_are_listed_whichever_shape_they_come_in() {
    let mut world = World::new();
    world.json("POST", "/api/renders", 422, &fixture("problems"));
    world
        .mimic()
        .args(["render", "cards", "lizzardfolk", "--out", "x.pdf"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Nothing made. Fix these first:\n  Notes/captain.json: attacks[0].damage",
        ))
        .stderr(predicate::str::contains(
            "  nothing called \"lizzardfolk\" in your library",
        ));

    let mut world = World::new();
    world.json(
        "POST",
        "/api/renders",
        422,
        r#"{"detail": [{"loc": ["body", "output"], "msg": "String should have at least 1 character", "type": "string_too_short"}]}"#,
    );
    world
        .mimic()
        .args(["render", " ", "george", "--out", "x.pdf"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "output: String should have at least 1 character",
        ));
}

#[test]
fn preview_opens_a_page_and_the_same_inputs_again_update_it() {
    let mut world = World::new();
    let preview_id = "q8Zr2mX4kT9vB1nC5pL7wA";
    let made = world
        .json("POST", "/api/previews", 201, &fixture("preview"))
        .expect(1);
    world
        .mimic()
        .args(["preview", "lizardfolk:7"])
        .assert()
        .success()
        .stdout(format!("https://mimic.example.com/s/{preview_id}/\n"));
    let kept = fs::read_to_string(world.mimic_home().join("previews.json")).unwrap();
    assert!(kept.contains(preview_id));

    let mut open = fixture_json("preview");
    open["open_pages"] = json!(1);
    let updated = world
        .server
        .mock("PUT", format!("/api/previews/{preview_id}").as_str())
        .match_body(Matcher::PartialJson(
            json!({"inputs": [{"ref": "lizardfolk", "count": 7}]}),
        ))
        .with_body(open.to_string())
        .create();
    world
        .mimic()
        .args(["preview", "lizardfolk:7"])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "It's open already: that page updates by itself.",
        ));
    updated.assert();
    made.assert();
}

#[test]
fn a_preview_that_ended_opens_a_new_one() {
    let mut world = World::new();
    world
        .json("POST", "/api/previews", 201, &fixture("preview"))
        .expect(2);
    world.mimic().args(["preview", "george"]).assert().success();
    world
        .server
        .mock("PUT", "/api/previews/q8Zr2mX4kT9vB1nC5pL7wA")
        .with_status(404)
        .create();
    world
        .mimic()
        .args(["preview", "george", "--json"])
        .assert()
        .success();
}

#[test]
fn preview_needs_its_files() {
    let world = World::new();
    world
        .mimic()
        .args(["preview", "Notes/nope.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "Can't preview:\n  Notes/nope.json: file not found",
        ));
}

// ---------------------------------------------------------------------------
// Wizards
// ---------------------------------------------------------------------------

#[test]
fn create_knows_the_servers_wizards() {
    let mut world = World::new();
    world.json("GET", "/api", 200, &fixture("meta"));
    world
        .mimic()
        .args(["create", "dragon"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
        "no wizard for \"dragon\" (there are: character, monster, spell, item, encounter, party)",
    ));
}

#[test]
fn a_wizard_without_a_terminal_says_how_to_step_through_it() {
    let mut world = World::new();
    world.json("GET", "/api", 200, &fixture("meta"));
    world
        .mimic()
        .args(["create", "Character"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "step through it with `mimic flow create-character`",
        ));
    world.library();
    // A monster's edit is its own flow.
    world
        .mimic()
        .args(["edit", "lizardfolk"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "`mimic flow edit-monster monster-lizardfolk`",
        ));
}

#[test]
fn level_up_works_on_the_library_not_a_path() {
    let world = World::new();
    world
        .mimic()
        .args(["level-up", "george.json"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "store it first (mimic store george.json)",
        ));
}

#[test]
fn flow_is_one_step_as_json() {
    let mut world = World::new();
    let started = world
        .server
        .mock("POST", "/api/flows/level-up")
        .match_body(Matcher::Json(json!({"input": {"ref": "george"}, "answers": [], "base_etag": null, "fingerprint": null})))
        .with_body(fixture("flow-step"))
        .create();
    let assert = world
        .mimic()
        .args(["flow", "level-up", "george"])
        .assert()
        .success();
    assert_eq!(json_out(&assert), fixture_json("flow-step"));
    started.assert();

    let answers = r#"[{"key": ["Level 3", "Pick a skill", 1], "value": "Intimidation"}]"#;
    world.file("answers.json", answers);
    let finished = world
        .server
        .mock("POST", "/api/flows/level-up")
        .match_body(Matcher::Json(json!({
            "input": {"ref": "george"},
            "answers": [{"key": ["Level 3", "Pick a skill", 1], "value": "Intimidation"}],
            "base_etag": "5d41402abc4b2a76b9719d911017c592",
            "fingerprint": "41ab09c2d4e5f6a7"
        })))
        .with_body(fixture("flow-done"))
        .create();
    let assert = world
        .mimic()
        .args(["flow", "level-up", "george", "--answers", "@answers.json"])
        .args([
            "--base-etag",
            "5d41402abc4b2a76b9719d911017c592",
            "--fingerprint",
            "41ab09c2d4e5f6a7",
        ])
        .assert()
        .success();
    assert_eq!(json_out(&assert)["saved"][0]["id"], "character-george");
    finished.assert();
}

#[test]
fn flow_prints_a_turned_down_answer_and_exits_1() {
    let mut world = World::new();
    world.json(
        "POST",
        "/api/flows/level-up",
        422,
        &fixture("flow-rejected"),
    );
    let assert = world
        .mimic()
        .args(["flow", "level-up", "george", "--answers", "-"])
        .write_stdin(
            r#"[{"key": ["HP gained (fixed value 7, or your d12 roll +2 CON)", 1], "value": "0"}]"#,
        )
        .assert()
        .code(1);
    assert_eq!(json_out(&assert)["step"]["index"], 0);
    assert!(stderr_of(&assert).contains("422: Works out to 0; must be at least 1."));
    world
        .mimic()
        .args(["flow", "level-up", "--answers", "{}"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--answers: give a JSON list"));
}

// ---------------------------------------------------------------------------
// The rest of the server
// ---------------------------------------------------------------------------

#[test]
fn info_lists_types_wizards_outputs_and_options() {
    let mut world = World::new();
    world.json("GET", "/api", 200, &fixture("meta"));
    let assert = world.mimic().arg("info").assert().success();
    let out = stdout_of(&assert);
    assert!(
        out.contains("character  create-character, level-up, edit"),
        "{out}"
    );
    assert!(
        out.contains("--option punch=<boolean> (default false)"),
        "{out}"
    );
    assert!(
        out.contains("--option style=<string> (default \"print\")"),
        "{out}"
    );
    let assert = world.mimic().args(["info", "--json"]).assert().success();
    assert_eq!(json_out(&assert)["fingerprint"], "41ab09c2d4e5f6a7");
}

#[test]
fn schema_comes_from_the_public_docs_without_the_key() {
    let mut world = World::new();
    world
        .server
        .mock("GET", "/docs/schema/monster.json")
        .match_header("authorization", Matcher::Missing)
        .with_body(r#"{"$schema": "https://json-schema.org/draft/2020-12/schema"}"#)
        .create();
    world
        .server
        .mock("GET", "/docs/examples/npc.json")
        .with_body(r#"{"type": "npc"}"#)
        .create();
    world
        .server
        .mock("GET", "/docs/schema/dragon.json")
        .with_status(404)
        .create();
    world
        .mimic()
        .args(["schema", "monster"])
        .assert()
        .success()
        .stdout(predicate::str::contains("2020-12"));
    world
        .mimic()
        .args(["schema", "npc", "--example"])
        .assert()
        .success()
        .stdout("{\"type\": \"npc\"}\n");
    world
        .mimic()
        .args(["schema", "dragon"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("no schema for \"dragon\""));
}

#[test]
fn api_sends_anything_and_prints_the_answer() {
    let mut world = World::new();
    world.json("GET", "/api/health", 200, &fixture("health"));
    let assert = world.mimic().args(["api", "api/health"]).assert().success();
    assert_eq!(json_out(&assert), fixture_json("health"));

    let ended = world
        .server
        .mock("DELETE", "/api/previews/abc")
        .match_header("authorization", format!("Bearer {KEY}").as_str())
        .with_status(204)
        .create();
    world
        .mimic()
        .args(["api", "-X", "delete", "/api/previews/abc"])
        .assert()
        .success();
    ended.assert();

    let checked = world
        .server
        .mock("POST", "/api/check")
        .match_header("if-match", "x")
        .match_body(Matcher::Json(json!({"inputs": [{"ref": "lizardfolk"}]})))
        .with_status(422)
        .with_header("content-type", "application/json")
        .with_body(fixture("problems"))
        .create();
    world
        .mimic()
        .args([
            "api",
            "/api/check",
            "-H",
            "If-Match: x",
            "--data",
            r#"{"inputs": [{"ref": "lizardfolk"}]}"#,
        ])
        .assert()
        .code(1)
        .stdout(predicate::str::contains("\"problems\""))
        .stderr(predicate::str::contains("HTTP 422"));
    checked.assert();
}

// ---------------------------------------------------------------------------
// guide: how to use the command, for agents
// ---------------------------------------------------------------------------

#[test]
fn guide_needs_no_key_and_links_to_the_server_in_use() {
    let world = World::new();
    let assert = world
        .mimic()
        .env_remove("MIMIC_API_KEY")
        .env("MIMIC_HOST", "http://localhost:8765")
        .arg("guide")
        .assert()
        .success();
    let text = stdout_of(&assert);
    assert!(text.starts_with("# Using mimic"));
    assert!(text.contains("http://localhost:8765/llms.txt"));
    assert!(!text.contains("https://mimic.unlaunched.dev"));
    assert_eq!(stderr_of(&assert), "");
}

#[test]
fn guide_skill_is_the_skill_file_as_written() {
    let world = World::new();
    world
        .mimic()
        .args(["guide", "--skill"])
        .assert()
        .success()
        .stdout(mimic::guide::SKILL);
}

#[test]
fn the_skill_says_who_it_is_as_the_skill_format_asks() {
    let front = mimic::guide::SKILL
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .expect("SKILL.md starts with --- front matter ---")
        .0;
    let field = |key: &str| {
        front
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}: ")))
            .unwrap_or_else(|| panic!("SKILL.md has no {key}"))
    };
    // The name is the folder's, lowercase letters, digits and hyphens.
    assert_eq!(field("name"), "mimic");
    let description = field("description");
    assert!(!description.is_empty() && description.len() <= 1024);
    assert!(mimic::guide::SKILL.contains("mimic guide"));
}

/// The `mimic ...` lines in a Markdown text's code blocks, as words (quotes as a shell takes them).
fn commands_in(markdown: &str) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let mut in_code = false;
    for line in markdown.lines() {
        let line = line.trim();
        if line.starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if !in_code {
            continue;
        }
        for part in line.split(['|', ';']).flat_map(|part| part.split("&&")) {
            let part = part.trim();
            if !part.starts_with("mimic ") {
                continue;
            }
            let (mut words, mut word, mut quote, mut started) =
                (Vec::new(), String::new(), None, false);
            for c in part.chars() {
                match (quote, c) {
                    (Some(q), c) if c == q => quote = None,
                    (Some(_), c) => word.push(c),
                    (None, '"' | '\'') => {
                        quote = Some(c);
                        started = true;
                    }
                    (None, c) if c.is_whitespace() => {
                        if started || !word.is_empty() {
                            words.push(std::mem::take(&mut word));
                        }
                        started = false;
                    }
                    (None, '>' | '#') => break,
                    (None, c) => word.push(c),
                }
            }
            if started || !word.is_empty() {
                words.push(word);
            }
            commands.push(words);
        }
    }
    commands
}

#[test]
fn every_command_the_guide_and_skill_show_is_one_this_mimic_takes() {
    use clap::Parser;
    for (file, text) in [
        ("src/guide.md", mimic::guide::GUIDE),
        ("skills/mimic/SKILL.md", mimic::guide::SKILL),
    ] {
        let commands = commands_in(text);
        assert!(!commands.is_empty(), "{file} shows no commands");
        for words in commands {
            if let Err(error) = mimic::cli::Cli::try_parse_from(&words) {
                panic!("{file}: `{}` doesn't parse:\n{error}", words.join(" "));
            }
        }
    }
}
