//! The wizards, a step at a time (https://mimic.unlaunched.dev/docs/api, "Flows"). The server
//! keeps nothing between steps: each request sends every answer so far, and it replays them and
//! asks the next question.
//!
//! [`run`] is the loop; an [`Asker`] asks each question. The terminal's is in `ask.rs`; tests use a
//! scripted one. Going back is dropping the last answer and sending the rest. An answer given
//! before fills its question in when it comes round again (by its key), and those answers are kept
//! in `~/.config/mimic/flows/` until the flow ends, so a Ctrl-C or a restart loses nothing.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::client::{first_problem, parse, problems_of, segment, Client};
use crate::error::{Error, Result};
use crate::home;

#[derive(Debug, Clone, Deserialize)]
pub struct Said {
    pub kind: String,
    pub text: String,
}

impl Said {
    pub fn say(text: impl Into<String>) -> Self {
        Said {
            kind: "say".into(),
            text: text.into(),
        }
    }
}

/// One of a select's or a checkbox's options.
#[derive(Debug, Clone, Deserialize)]
pub struct Choice {
    pub value: Value,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
}

impl Choice {
    pub fn label(&self) -> String {
        match (&self.label, &self.value) {
            (Some(label), _) => label.clone(),
            (None, Value::String(value)) => value.clone(),
            (None, value) => value.to_string(),
        }
    }
}

/// A question.
#[derive(Debug, Clone, Deserialize)]
pub struct Step {
    pub index: usize,
    pub key: Vec<Value>,
    pub kind: String,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub options: Option<Vec<Choice>>,
    #[serde(default)]
    pub ticked: Option<Vec<Value>>,
    #[serde(default)]
    pub exactly: Option<usize>,
    #[serde(default)]
    pub at_most: Option<usize>,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub fields: Option<Vec<Field>>,
}

impl Step {
    pub fn memory_key(&self) -> String {
        serde_json::to_string(&self.key).expect("a key is JSON")
    }
}

/// One of a form's questions.
#[derive(Debug, Clone, Deserialize)]
pub struct Field {
    pub name: String,
    #[serde(default)]
    pub label: String,
    pub kind: String,
    #[serde(default)]
    pub default: Option<Value>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub min: Option<i64>,
    #[serde(default)]
    pub max: Option<i64>,
    #[serde(default)]
    pub options: Option<Vec<Choice>>,
    #[serde(default)]
    pub placeholder: String,
    #[serde(default)]
    pub when: Option<When>,
    #[serde(default)]
    pub long: bool,
    #[serde(default)]
    pub paragraphs: Option<bool>,
}

/// A field that's shown only while another field's value is one of `values`.
#[derive(Debug, Clone, Deserialize)]
pub struct When {
    pub field: String,
    pub values: Vec<Value>,
}

/// What was saved once a flow is done.
#[derive(Debug, Clone, Deserialize)]
pub struct Done {
    #[serde(default)]
    pub said: Vec<Said>,
    #[serde(default)]
    pub saved: Vec<Saved>,
    #[serde(default)]
    pub changes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Saved {
    pub id: String,
    #[serde(default)]
    pub etag: String,
}

/// An answer to a question, or Esc.
#[derive(Debug, Clone, PartialEq)]
pub enum Asked {
    Value(Value),
    Back,
}

/// Whatever asks the questions.
pub trait Asker {
    /// What the wizard showed since the last answer.
    fn said(&mut self, said: &[Said]);
    /// Why the last answer didn't do: shown just before its question is asked again.
    fn rejected(&mut self, why: &str);
    /// Ask one question. `prefill` is what was answered before; Ctrl-C is `Error::Cancelled`.
    fn ask(&mut self, step: &Step, prefill: Option<&Value>, can_go_back: bool) -> Result<Asked>;
}

/// The answers given so far, by question key, kept in a file until the flow ends.
#[derive(Debug, Default)]
pub struct Memory {
    path: Option<PathBuf>,
    answers: Map<String, Value>,
}

impl Memory {
    /// Answers kept from a run of this flow on this record that didn't finish.
    pub fn for_flow(flow: &str, reference: Option<&str>) -> Self {
        let mut name = flow.to_string();
        if let Some(reference) = reference {
            name.push_str("--");
            name.push_str(&crate::inputs::slugify(reference));
        }
        let relative = format!("flows/{name}.json");
        let answers = match home::read_json(&relative) {
            Value::Object(map) => map,
            _ => Map::new(),
        };
        Memory {
            path: Some(home::dir().join(relative)),
            answers,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.answers.is_empty()
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.answers.get(key)
    }

    fn put(&mut self, key: String, value: Value) {
        self.answers.insert(key, value);
        if let Some(path) = &self.path {
            let text = serde_json::to_vec_pretty(&self.answers).expect("JSON");
            let _ = home::write_private(path, &text); // losing these loses nothing that matters
        }
    }

    /// The flow ended: nothing to pick up again.
    pub fn forget(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// `base_etag` and `fingerprint`: sent back with each step, so the server can tell if the record or
/// its own code changed since the flow started.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tokens {
    pub base_etag: Option<String>,
    pub fingerprint: Option<String>,
}

/// The body of `POST /api/flows/{flow}`.
pub fn request_body(reference: Option<&str>, answers: &[Value], tokens: &Tokens) -> Value {
    json!({
        "input": reference.map(|reference| json!({"ref": reference})),
        "answers": answers,
        "base_etag": tokens.base_etag,
        "fingerprint": tokens.fingerprint,
    })
}

fn step_in(body: &Value) -> Result<Option<Step>> {
    match body.get("step") {
        None | Some(Value::Null) => Ok(None),
        Some(step) => parse(step.clone()).map(Some),
    }
}

fn said_in(body: &Value) -> Vec<Said> {
    body.get("said")
        .cloned()
        .and_then(|said| serde_json::from_value(said).ok())
        .unwrap_or_default()
}

/// Ask every step of a flow; what the server said once it was done. A problem before the first
/// question is an `Error::Api`; Ctrl-C is `Error::Cancelled`.
pub fn run(
    client: &Client,
    flow: &str,
    reference: Option<&str>,
    asker: &mut dyn Asker,
    memory: &mut Memory,
) -> Result<Done> {
    let path = format!("/api/flows/{}", segment(flow));
    let mut answers: Vec<Value> = Vec::new();
    let mut tokens = Tokens::default();
    let mut rejected: Option<(String, Option<Value>)> = None;
    let mut restarts = 0;
    loop {
        let body = request_body(reference, &answers, &tokens);
        let reply = client.call("POST", &path, Some(&body), &[], &[409, 412, 422])?;
        let got = reply.json()?;
        match reply.status {
            412 => {
                // The record, or the server's code, changed since the flow started.
                restarts += 1;
                if restarts > 2 {
                    return Err(Error::msg(first_problem(&got)));
                }
                asker.said(&[Said::say(format!(
                    "{} Starting again; Enter keeps the answers you gave.",
                    first_problem(&got)
                ))]);
                answers.clear();
                tokens = Tokens::default();
                continue;
            }
            409 => {
                // An earlier answer changed what comes next: carry on from where the replay got to.
                let step = step_in(&got)?.ok_or_else(|| Error::msg(first_problem(&got)))?;
                if step.index >= answers.len() {
                    return Err(Error::msg(
                        "the server and this mimic disagree about the questions: update mimic",
                    ));
                }
                answers.truncate(step.index);
                continue;
            }
            422 => {
                let Some(step) = step_in(&got)? else {
                    return Err(Error::Api {
                        status: 422,
                        message: first_problem(&got),
                        problems: problems_of(&got),
                    });
                };
                if step.index >= answers.len() {
                    return Err(Error::msg(first_problem(&got)));
                }
                answers.truncate(step.index);
                let typed = memory.get(&step.memory_key()).cloned();
                rejected = Some((first_problem(&got), typed));
                continue;
            }
            _ => {}
        }
        if got.get("done") == Some(&Value::Bool(true)) {
            let done: Done = parse(got)?;
            asker.said(&done.said);
            return Ok(done);
        }
        let step = step_in(&got)?.ok_or_else(|| {
            Error::msg("the server sent neither a question nor the end of the flow: update mimic")
        })?;
        restarts = 0;
        asker.said(&said_in(&got));
        tokens = Tokens {
            base_etag: got
                .get("base_etag")
                .and_then(Value::as_str)
                .map(str::to_string),
            fingerprint: got
                .get("fingerprint")
                .and_then(Value::as_str)
                .map(str::to_string),
        };
        let key = step.memory_key();
        let prefill = match rejected.take() {
            Some((why, typed)) => {
                asker.rejected(&why);
                typed
            }
            None => memory.get(&key).cloned(),
        };
        match asker.ask(&step, prefill.as_ref(), !answers.is_empty())? {
            Asked::Back => {
                answers.pop();
            }
            Asked::Value(value) => {
                memory.put(key, value.clone());
                answers.push(json!({"key": step.key, "value": value}));
            }
        }
    }
}

/// A whole number as typed (`3`, `+2`, `-1`, `−1`), or why it won't do. Blank is fine when
/// `blank_ok`: the server says if one is needed.
pub fn integer_problem(
    raw: &str,
    min: Option<i64>,
    max: Option<i64>,
    blank_ok: bool,
) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return if blank_ok {
            None
        } else {
            Some("This one's needed.".into())
        };
    }
    let cleaned = raw.replace('−', "-");
    let cleaned = cleaned.strip_prefix('+').unwrap_or(&cleaned);
    let Ok(value) = cleaned.parse::<i64>() else {
        return Some("Please enter a whole number, like 3, +2 or -1.".into());
    };
    if let Some(min) = min.filter(|min| value < *min) {
        return Some(format!("Must be at least {min}."));
    }
    if let Some(max) = max.filter(|max| value > *max) {
        return Some(format!("Must be at most {max}."));
    }
    None
}

/// How many may be ticked, or why not.
pub fn checkbox_problem(
    picked: usize,
    exactly: Option<usize>,
    at_most: Option<usize>,
) -> Option<String> {
    if let Some(exactly) = exactly.filter(|exactly| picked != *exactly) {
        return Some(format!("Pick {exactly} (space to tick, enter when done)."));
    }
    if let Some(at_most) = at_most.filter(|at_most| picked > *at_most) {
        return Some(format!("Pick at most {at_most} (space to untick)."));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::time::Duration;

    use mockito::Matcher;

    /// Answers each question from a script, and notes what it was asked.
    struct Script {
        answers: VecDeque<Asked>,
        asked: Vec<(String, Option<Value>, bool)>,
        rejected: Vec<String>,
        said: Vec<String>,
    }

    impl Script {
        fn new(answers: Vec<Asked>) -> Self {
            Script {
                answers: answers.into(),
                asked: vec![],
                rejected: vec![],
                said: vec![],
            }
        }
    }

    impl Asker for Script {
        fn said(&mut self, said: &[Said]) {
            self.said.extend(said.iter().map(|line| line.text.clone()));
        }
        fn rejected(&mut self, why: &str) {
            self.rejected.push(why.to_string());
        }
        fn ask(
            &mut self,
            step: &Step,
            prefill: Option<&Value>,
            can_go_back: bool,
        ) -> Result<Asked> {
            self.asked
                .push((step.message.clone(), prefill.cloned(), can_go_back));
            self.answers.pop_front().ok_or(Error::Cancelled)
        }
    }

    fn step(index: usize, message: &str) -> Value {
        json!({"index": index, "key": [message, 1], "kind": "text", "message": message, "default": null})
    }

    fn asking(index: usize, message: &str) -> String {
        json!({"said": [{"kind": "say", "text": format!("about {message}")}], "step": step(index, message),
               "base_etag": "e1", "fingerprint": "f1"})
        .to_string()
    }

    fn answer(message: &str, value: &str) -> Value {
        json!({"key": [message, 1], "value": value})
    }

    fn sent(answers: Vec<Value>, first: bool) -> Matcher {
        let tokens = if first {
            Tokens::default()
        } else {
            Tokens {
                base_etag: Some("e1".into()),
                fingerprint: Some("f1".into()),
            }
        };
        Matcher::Json(request_body(Some("george"), &answers, &tokens))
    }

    fn client(server: &mockito::Server) -> Client {
        Client::new(&server.url(), Some("k".into()), Duration::from_secs(5))
    }

    #[test]
    fn asks_each_step_then_says_what_was_saved() {
        let mut server = mockito::Server::new();
        let first = server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], true))
            .with_body(asking(0, "HP"))
            .create();
        let second = server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("HP", "8")], false))
            .with_body(json!({"done": true, "said": [{"kind": "say", "text": "Saved."}], "saved": [{"id": "character-george", "etag": "x"}], "changes": ["Level: 2 -> 3"]}).to_string())
            .create();
        let mut script = Script::new(vec![Asked::Value(json!("8"))]);
        let done = run(
            &client(&server),
            "level-up",
            Some("george"),
            &mut script,
            &mut Memory::default(),
        )
        .unwrap();
        first.assert();
        second.assert();
        assert_eq!(done.saved[0].id, "character-george");
        assert_eq!(done.changes, ["Level: 2 -> 3"]);
        assert_eq!(script.said, ["about HP", "Saved."]);
        assert_eq!(script.asked, [("HP".to_string(), None, false)]);
    }

    #[test]
    fn esc_goes_back_and_the_old_answer_fills_the_question_in() {
        let mut server = mockito::Server::new();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], true))
            .with_body(asking(0, "HP"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], false))
            .with_body(asking(0, "HP"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("HP", "8")], false))
            .with_body(asking(1, "Skill"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("HP", "9")], false))
            .with_body(asking(1, "Skill"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(
                vec![answer("HP", "9"), answer("Skill", "Stealth")],
                false,
            ))
            .with_body(r#"{"done": true, "saved": []}"#)
            .create();
        let mut script = Script::new(vec![
            Asked::Value(json!("8")),
            Asked::Back,
            Asked::Value(json!("9")),
            Asked::Value(json!("Stealth")),
        ]);
        let done = run(
            &client(&server),
            "level-up",
            Some("george"),
            &mut script,
            &mut Memory::default(),
        )
        .unwrap();
        assert!(done.saved.is_empty());
        let asked: Vec<_> = script
            .asked
            .iter()
            .map(|(message, prefill, back)| (message.as_str(), prefill.clone(), *back))
            .collect();
        assert_eq!(
            asked,
            [
                ("HP", None, false),
                ("Skill", None, true),
                ("HP", Some(json!("8")), false),
                ("Skill", None, true)
            ]
        );
    }

    #[test]
    fn an_answer_that_wont_do_is_asked_again_with_why_and_what_was_typed() {
        let mut server = mockito::Server::new();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], true))
            .with_body(asking(0, "HP"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("HP", "0")], false))
            .with_status(422)
            .with_body(json!({"problems": [{"text": "Works out to 0; must be at least 1.", "label": null, "field": "answers[0]"}], "step": step(0, "HP")}).to_string())
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], false))
            .with_body(asking(0, "HP"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("HP", "7")], false))
            .with_body(r#"{"done": true, "saved": [{"id": "character-george", "etag": "y"}]}"#)
            .create();
        let mut script = Script::new(vec![Asked::Value(json!("0")), Asked::Value(json!("7"))]);
        run(
            &client(&server),
            "level-up",
            Some("george"),
            &mut script,
            &mut Memory::default(),
        )
        .unwrap();
        assert_eq!(script.rejected, ["Works out to 0; must be at least 1."]);
        assert_eq!(script.asked[1].1, Some(json!("0")));
    }

    #[test]
    fn answers_that_no_longer_fit_are_dropped_from_where_the_replay_got_to() {
        let mut server = mockito::Server::new();
        // Step B comes with fingerprint "f2", so the request after the 409 differs from the one before B.
        let after_b = |answers: Vec<Value>| {
            Matcher::Json(request_body(
                Some("george"),
                &answers,
                &Tokens {
                    base_etag: Some("e1".into()),
                    fingerprint: Some("f2".into()),
                },
            ))
        };
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], true))
            .with_body(asking(0, "A"))
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("A", "1")], false))
            .with_body(
                json!({"said": [], "step": step(1, "B"), "base_etag": "e1", "fingerprint": "f2"})
                    .to_string(),
            )
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(after_b(vec![answer("A", "1"), answer("B", "2")]))
            .with_status(409)
            .with_body(json!({"problems": [{"text": "changed"}], "step": step(1, "C")}).to_string())
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(after_b(vec![answer("A", "1")]))
            .with_body(asking(1, "C"))
            .create();
        let mut script = Script::new(vec![Asked::Value(json!("1")), Asked::Value(json!("2"))]);
        let error = run(
            &client(&server),
            "level-up",
            Some("george"),
            &mut script,
            &mut Memory::default(),
        )
        .unwrap_err();
        assert!(matches!(error, Error::Cancelled)); // the script ran out at "C"
        assert_eq!(script.asked.last().unwrap().0, "C");
    }

    #[test]
    fn a_problem_before_the_first_question_is_an_error() {
        let mut server = mockito::Server::new();
        server
            .mock("POST", "/api/flows/level-up")
            .with_status(422)
            .with_body(r#"{"problems": [{"text": "george is level 20 already", "label": null, "field": null}]}"#)
            .create();
        let error = run(
            &client(&server),
            "level-up",
            Some("george"),
            &mut Script::new(vec![]),
            &mut Memory::default(),
        )
        .unwrap_err();
        assert!(
            matches!(&error, Error::Api { status: 422, message, .. } if message == "george is level 20 already")
        );
    }

    #[test]
    fn a_change_underneath_starts_again_with_the_answers_kept() {
        let mut server = mockito::Server::new();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![], true))
            .with_body(asking(0, "HP"))
            .expect(2)
            .create();
        server
            .mock("POST", "/api/flows/level-up")
            .match_body(sent(vec![answer("HP", "8")], false))
            .with_status(412)
            .with_body(r#"{"problems": [{"text": "george changed since you started."}]}"#)
            .create();
        let mut script = Script::new(vec![Asked::Value(json!("8"))]);
        let _ = run(
            &client(&server),
            "level-up",
            Some("george"),
            &mut script,
            &mut Memory::default(),
        );
        assert!(script
            .said
            .iter()
            .any(|line| line.starts_with("george changed since you started. Starting again")));
        assert_eq!(
            script.asked[1].1,
            Some(json!("8")),
            "the answer given before fills it in"
        );
    }

    #[test]
    fn numbers_and_ticks() {
        assert_eq!(integer_problem("+2", Some(0), Some(5), true), None);
        assert_eq!(integer_problem("−1", None, None, true), None);
        assert_eq!(integer_problem("", Some(1), None, true), None);
        assert!(integer_problem("", None, None, false).is_some());
        assert_eq!(
            integer_problem("0", Some(1), None, true).unwrap(),
            "Must be at least 1."
        );
        assert_eq!(
            integer_problem("31", None, Some(30), true).unwrap(),
            "Must be at most 30."
        );
        assert!(integer_problem("two", None, None, true)
            .unwrap()
            .contains("whole number"));
        assert_eq!(checkbox_problem(2, Some(2), None), None);
        assert!(checkbox_problem(1, Some(2), None)
            .unwrap()
            .starts_with("Pick 2"));
        assert!(checkbox_problem(3, None, Some(2))
            .unwrap()
            .starts_with("Pick at most 2"));
    }
}
