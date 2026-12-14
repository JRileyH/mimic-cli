//! A bundle from files on this machine (https://mimic.unlaunched.dev/docs/api, "Bundles"): the
//! inputs as typed, each file of your own as raw text under the key you'd type it by, and what each
//! path inside one means.
//!
//! The server never reads a path: this side does. Each file's JSON is walked for strings that look
//! like a path (`inputs::looks_like_path`); each is looked for from that file's folder, and a file
//! found there goes in the bundle too, with an entry in `refs`. Only files ending in `.json` are
//! followed, so a note that happens to look like a path ("/etc/hosts") never sends that file. A
//! path that finds nothing gets no entry: the server says it's not found, where it's written.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::inputs::{absolute, display_path_from, expand_tilde, looks_like_path, parse_input};

/// What to show: a ref (a bundle file's key, or an id, slug or name), how many, and the name a
/// creature goes by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    #[serde(rename = "ref")]
    pub reference: String,
    pub count: u32,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Bundle {
    pub inputs: Vec<Input>,
    pub files: BTreeMap<String, String>,
    pub refs: BTreeMap<String, BTreeMap<String, String>>,
}

impl Bundle {
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("a bundle is always JSON")
    }
}

/// Every input as typed, the files of your own they are or name, and every problem with the
/// inputs or finding their files. Paths are from `cwd`.
pub fn read_bundle(texts: &[String], cwd: &Path) -> (Bundle, Vec<String>) {
    let mut bundle = Bundle::default();
    let mut problems = Vec::new();
    for text in texts {
        let spec = match parse_input(text) {
            Ok(spec) => spec,
            Err(problem) => {
                problems.push(problem);
                continue;
            }
        };
        let mut reference = spec.reference;
        if looks_like_path(&reference) {
            let path = absolute(&expand_tilde(&reference), cwd);
            let shown = display_path_from(&path, cwd);
            if !path.is_file() {
                problems.push(format!("{shown}: file not found"));
                continue;
            }
            if !is_json(&path) {
                problems.push(format!("{shown}: a file of your own ends in .json"));
                continue;
            }
            reference = add(&path, cwd, &mut bundle, &mut problems);
        }
        bundle.inputs.push(Input {
            reference,
            count: spec.count,
            name: spec.name,
        });
    }
    (bundle, problems)
}

fn is_json(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
}

/// Add a file and every file it names by path (each once); its key.
fn add(path: &Path, cwd: &Path, bundle: &mut Bundle, problems: &mut Vec<String>) -> String {
    let key = display_path_from(path, cwd);
    if bundle.files.contains_key(&key) {
        return key;
    }
    let text = match fs::read(path)
        .map_err(|error| error.to_string())
        .and_then(|bytes| String::from_utf8(bytes).map_err(|_| "it isn't UTF-8 text".to_string()))
    {
        Ok(text) => text,
        Err(error) => {
            problems.push(format!("{key}: can't be read: {error}"));
            bundle.files.insert(key.clone(), String::new());
            return key;
        }
    };
    bundle.files.insert(key.clone(), text.clone());
    let Ok(data) = serde_json::from_str::<Value>(&text) else {
        return key; // the server says where it's broken
    };
    let folder = path.parent().unwrap_or(cwd);
    let mut found = BTreeMap::new();
    for written in strings(&data) {
        let written = written.trim();
        if !looks_like_path(written) || found.contains_key(written) {
            continue;
        }
        let target = absolute(&expand_tilde(written), folder);
        if is_json(&target) && target.is_file() {
            let target_key = add(&target, cwd, bundle, problems);
            found.insert(written.to_string(), target_key);
        }
    }
    if !found.is_empty() {
        bundle.refs.insert(key.clone(), found);
    }
    key
}

/// Every string value in a JSON document, in order.
fn strings(data: &Value) -> Vec<&str> {
    match data {
        Value::String(text) => vec![text.as_str()],
        Value::Array(items) => items.iter().flat_map(strings).collect(),
        Value::Object(map) => map.values().flat_map(strings).collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn a_file_brings_the_files_it_names_by_path() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        fs::create_dir_all(cwd.join("Notes")).unwrap();
        fs::write(
            cwd.join("Notes/ambush.json"),
            r#"{"type": "encounter", "name": "Ambush", "creatures": [{"creature": "captain.json", "name": "Captain"}], "note": "/etc/hosts"}"#,
        )
        .unwrap();
        fs::write(
            cwd.join("Notes/captain.json"),
            r#"{"type": "monster", "name": "Red Sail Captain"}"#,
        )
        .unwrap();

        let (bundle, problems) = read_bundle(
            &texts(&["lizardfolk:7", "Notes/ambush.json", "Notes/captain.json=Ru"]),
            &cwd,
        );
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(
            bundle.inputs,
            vec![
                Input {
                    reference: "lizardfolk".into(),
                    count: 7,
                    name: "".into()
                },
                Input {
                    reference: "Notes/ambush.json".into(),
                    count: 1,
                    name: "".into()
                },
                Input {
                    reference: "Notes/captain.json".into(),
                    count: 1,
                    name: "Ru".into()
                },
            ]
        );
        assert_eq!(
            bundle.files.keys().collect::<Vec<_>>(),
            ["Notes/ambush.json", "Notes/captain.json"]
        );
        assert_eq!(
            bundle.refs["Notes/ambush.json"]["captain.json"],
            "Notes/captain.json"
        );
        assert_eq!(
            bundle.refs.len(),
            1,
            "a note that looks like a path isn't followed"
        );
    }

    #[test]
    fn missing_and_wrong_files_are_problems() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        fs::write(cwd.join("notes.txt"), "hi").unwrap();
        let (bundle, problems) =
            read_bundle(&texts(&["missing.json", "./notes.txt", "x.json:0"]), &cwd);
        assert!(bundle.inputs.is_empty());
        assert_eq!(problems[0], "missing.json: file not found");
        assert_eq!(problems[1], "notes.txt: a file of your own ends in .json");
        assert!(problems[2].contains("whole number above 0"));
    }

    #[test]
    fn a_broken_file_is_still_sent_for_the_server_to_explain() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        fs::write(cwd.join("broken.json"), "{\"type\": ").unwrap();
        let (bundle, problems) = read_bundle(&texts(&["broken.json"]), &cwd);
        assert!(problems.is_empty());
        assert_eq!(bundle.files["broken.json"], "{\"type\": ");
    }

    #[test]
    fn files_that_name_each_other_are_sent_once() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().canonicalize().unwrap();
        fs::write(cwd.join("a.json"), r#"{"next": "b.json"}"#).unwrap();
        fs::write(cwd.join("b.json"), r#"{"next": "./a.json"}"#).unwrap();
        let (bundle, _) = read_bundle(&texts(&["a.json"]), &cwd);
        assert_eq!(bundle.files.len(), 2);
        assert_eq!(bundle.refs["b.json"]["./a.json"], "a.json");
    }
}
