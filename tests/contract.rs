//! The contract: the mocks answer as the server does, and the command line asks as the server
//! expects. Both are checked against the server's own OpenAPI spec (tests/fixtures/openapi.json,
//! from https://mimic.unlaunched.dev/api/openapi.json). When the server changes, refresh the spec
//! (README, "Development") and these tests say what no longer fits.

mod common;

use serde_json::{json, Value};

use mimic::bundle::read_bundle;
use mimic::flow::{request_body, Tokens};

fn spec() -> Value {
    serde_json::from_str(&std::fs::read_to_string(common::fixtures().join("openapi.json")).unwrap())
        .unwrap()
}

/// Check `instance` against one of the spec's schemas, and list every way it doesn't fit.
fn assert_fits(schema: &str, instance: &Value) {
    let spec = spec();
    // The spec's schemas refer to each other as #/components/schemas/...: keep them where those point.
    let document =
        json!({"$ref": format!("#/components/schemas/{schema}"), "components": spec["components"]});
    let validator = jsonschema::validator_for(&document).expect("the spec's schemas compile");
    let errors: Vec<String> = validator
        .iter_errors(instance)
        .map(|error| format!("{} at {}", error, error.instance_path))
        .collect();
    assert!(
        errors.is_empty(),
        "doesn't fit {schema}:\n  {}\n{instance:#}",
        errors.join("\n  ")
    );
}

#[test]
fn every_route_the_command_line_uses_is_in_the_spec() {
    let spec = spec();
    for (method, path) in mimic::client::ROUTES {
        let route = &spec["paths"][path];
        assert!(route.is_object(), "{path} isn't in the spec");
        assert!(
            route[method.to_lowercase()].is_object(),
            "{method} {path} isn't in the spec"
        );
    }
}

#[test]
fn the_keys_go_as_the_spec_says() {
    let schemes = &spec()["components"]["securitySchemes"]["key"];
    assert_eq!(schemes["type"], "http");
    assert_eq!(schemes["scheme"], "bearer");
}

#[test]
fn the_mocks_answer_as_the_server_does() {
    for (fixture, schema) in [
        ("meta", "Meta"),
        ("health", "Health"),
        ("records", "RecordList"),
        ("record-saved", "RecordSaved"),
        ("temp-file", "TempFile"),
        ("check-problems", "CheckResult"),
        ("render-cards", "RenderResult"),
        ("preview", "Preview"),
        ("flow-step", "FlowStep"),
        ("flow-form", "FlowStep"),
        ("flow-done", "FlowDone"),
    ] {
        assert_fits(schema, &common::fixture_json(fixture));
    }
    // Problems have no schema of their own in the spec; each is a Problem.
    for name in ["problems", "flow-rejected"] {
        for problem in common::fixture_json(name)["problems"].as_array().unwrap() {
            assert_fits("Problem", problem);
        }
    }
    assert_fits("Step", &common::fixture_json("flow-rejected")["step"]);
}

#[test]
fn the_docs_examples_of_requests_fit_too() {
    let requests = common::fixtures().join("requests");
    let read = |name: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(requests.join(name)).unwrap()).unwrap()
    };
    assert_fits("Bundle", &read("bundle.json"));
    assert_fits("RenderRequest", &read("render.json"));
    assert_fits("FlowRequest", &read("flow.json"));
}

#[test]
fn the_bundles_the_command_line_sends_fit() {
    let world = common::World::new();
    world.file(
        "Notes/ambush.json",
        r#"{"type": "encounter", "name": "Ambush", "creatures": [{"creature": "captain.json"}]}"#,
    );
    world.file(
        "Notes/captain.json",
        r#"{"type": "monster", "name": "Red Sail Captain"}"#,
    );
    let cwd = world.work.path().canonicalize().unwrap();
    let texts: Vec<String> = [
        "lizardfolk:7",
        "Notes/ambush.json",
        "Notes/captain.json=Captain Ru'Kesh",
    ]
    .map(String::from)
    .to_vec();
    let (bundle, problems) = read_bundle(&texts, &cwd);
    assert!(problems.is_empty());
    assert_fits("Bundle", &bundle.to_value());

    let mut render = bundle.to_value();
    render["output"] = json!("cards");
    render["options"] = json!({"punch": true, "leave_out": ["a"], "copies": {"b": 2}});
    assert_fits("RenderRequest", &render);
}

#[test]
fn the_flow_steps_the_command_line_sends_fit() {
    let answers = vec![
        json!({"key": ["HP gained", 1], "value": "8"}),
        json!({"key": ["Feat", 1], "value": true}),
        json!({"key": ["Skills", 1], "value": ["Stealth", "Arcana"]}),
        json!({"key": ["attack 1", "Attack", 1], "value": {"name": "Bite", "to_hit": "+5", "damage": [{"dice": "1d8+3", "type": "piercing"}]}}),
    ];
    assert_fits("FlowRequest", &request_body(None, &[], &Tokens::default()));
    let tokens = Tokens {
        base_etag: Some("5d41".into()),
        fingerprint: Some("41ab".into()),
    };
    assert_fits(
        "FlowRequest",
        &request_body(Some("george"), &answers, &tokens),
    );
}

#[test]
fn the_check_itself_catches_what_doesnt_fit() {
    // A missing required field and an unknown one: if this passed, the checks above would prove nothing.
    let spec = spec();
    let document =
        json!({"$ref": "#/components/schemas/RecordSaved", "components": spec["components"]});
    let validator = jsonschema::validator_for(&document).unwrap();
    assert!(!validator.is_valid(&json!({"id": "monster-x"})));
    assert!(!validator.is_valid(&json!({"id": "monster-x", "etag": "e", "shiny": true})));
    assert!(validator.is_valid(&json!({"id": "monster-x", "etag": "e"})));
}
