//! A flow's questions at the terminal, with inquire. Esc goes back a question (inside a form, back
//! a field); Ctrl-C cancels. What can be checked here (a number's range, how many to tick) is
//! checked as you type; the rest (formulas, slugs, ...) by the server after Enter, and then the
//! question is asked again with what you typed and why it didn't do.

use std::fmt;

use inquire::validator::Validation;
use inquire::{Confirm, Editor, InquireError, MultiSelect, Select, Text};
use serde_json::{json, Map, Value};

use crate::error::{Error, Result};
use crate::flow::{checkbox_problem, integer_problem, Asked, Asker, Choice, Field, Said, Step};
use crate::style;

pub struct Terminal;

/// An option as a list shows it: its label, and its hint, if it has one.
#[derive(Clone)]
struct Shown {
    label: String,
    hint: Option<String>,
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.hint {
            Some(hint) => write!(f, "{}  {}", self.label, style::dim(&format!("({hint})"))),
            None => write!(f, "{}", self.label),
        }
    }
}

fn shown(choices: &[Choice]) -> Vec<Shown> {
    choices
        .iter()
        .map(|choice| Shown {
            label: choice.label(),
            hint: choice.hint.clone(),
        })
        .collect()
}

fn as_text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn position(choices: &[Choice], wanted: Option<&Value>) -> Option<usize> {
    let wanted = wanted?;
    choices.iter().position(|choice| &choice.value == wanted)
}

impl Asker for Terminal {
    fn said(&mut self, said: &[Said]) {
        for line in said {
            if line.kind == "section" {
                println!("\n{}", style::bold(&format!("-- {} --", line.text)));
            } else {
                println!("{}", line.text);
            }
        }
    }

    fn rejected(&mut self, why: &str) {
        println!("  {}", style::red(why));
    }

    fn ask(&mut self, step: &Step, prefill: Option<&Value>, can_go_back: bool) -> Result<Asked> {
        let help = if can_go_back {
            Some("Esc goes back a question")
        } else {
            None
        };
        let asked = match step.kind.as_str() {
            "text" | "formula" | "integer" => {
                let initial = as_text(prefill).or_else(|| as_text(step.default.as_ref())).unwrap_or_default();
                let mut prompt = Text::new(&step.message).with_initial_value(&initial);
                if let Some(help) = help {
                    prompt = prompt.with_help_message(help);
                }
                if step.kind == "integer" {
                    let (min, max) = (step.min, step.max);
                    prompt = prompt.with_validator(move |raw: &str| {
                        Ok(match integer_problem(raw, min, max, true) {
                            Some(problem) => Validation::Invalid(problem.into()),
                            None => Validation::Valid,
                        })
                    });
                }
                prompt.prompt().map(|text| Some(Value::String(text)))
            }
            "confirm" => {
                let default = prefill
                    .and_then(Value::as_bool)
                    .or_else(|| step.default.as_ref().and_then(Value::as_bool))
                    .unwrap_or(true);
                let mut prompt = Confirm::new(&step.message).with_default(default);
                if let Some(help) = help {
                    prompt = prompt.with_help_message(help);
                }
                prompt.prompt().map(|yes| Some(Value::Bool(yes)))
            }
            "select" => {
                let choices = step.options.clone().unwrap_or_default();
                select(&step.message, &choices, prefill.or(step.default.as_ref()))
                    .map(|index| Some(choices[index].value.clone()))
            }
            "checkbox" => {
                let choices = step.options.clone().unwrap_or_default();
                let ticked: Vec<Value> = match prefill {
                    Some(Value::Array(values)) => values.clone(),
                    _ => step.ticked.clone().unwrap_or_default(),
                };
                let defaults: Vec<usize> =
                    choices.iter().enumerate().filter(|(_, choice)| ticked.contains(&choice.value)).map(|(i, _)| i).collect();
                let (exactly, at_most) = (step.exactly, step.at_most);
                MultiSelect::new(&step.message, shown(&choices))
                    .with_default(&defaults)
                    .with_page_size(15)
                    .with_validator(move |picked: &[inquire::list_option::ListOption<&Shown>]| {
                        Ok(match checkbox_problem(picked.len(), exactly, at_most) {
                            Some(problem) => Validation::Invalid(problem.into()),
                            None => Validation::Valid,
                        })
                    })
                    .raw_prompt()
                    .map(|picked| Some(Value::Array(picked.iter().map(|option| choices[option.index].value.clone()).collect())))
            }
            "form" => form(step, prefill),
            other => {
                return Err(Error::msg(format!(
                    "the server asked a question of a kind this mimic doesn't know ({other}): update mimic"
                )))
            }
        };
        match asked {
            Ok(Some(value)) => Ok(Asked::Value(value)),
            Ok(None) | Err(InquireError::OperationCanceled) => Ok(Asked::Back),
            Err(InquireError::OperationInterrupted) => Err(Error::Cancelled),
            Err(InquireError::NotTTY) => Err(Error::msg(
                "this asks questions at a terminal, and there isn't one",
            )),
            Err(error) => Err(Error::msg(format!("can't ask that here: {error}"))),
        }
    }
}

fn select(
    message: &str,
    choices: &[Choice],
    start: Option<&Value>,
) -> std::result::Result<usize, InquireError> {
    if choices.is_empty() {
        return Err(InquireError::InvalidConfiguration(
            "a question with nothing to choose from".into(),
        ));
    }
    Select::new(message, shown(choices))
        .with_starting_cursor(position(choices, start).unwrap_or(0))
        .with_page_size(15)
        .raw_prompt()
        .map(|picked| picked.index)
}

/// Whether a form's field is shown, given what's been filled in so far.
fn visible(field: &Field, answered: &Map<String, Value>, fields: &[Field]) -> bool {
    let Some(when) = &field.when else {
        return true;
    };
    let current = answered.get(&when.field).or_else(|| {
        fields
            .iter()
            .find(|other| other.name == when.field)
            .and_then(|other| other.default.as_ref())
    });
    current.is_some_and(|value| when.values.contains(value))
}

/// A form, a field at a time; the object at the end. `None`: Esc on its first field.
fn form(step: &Step, prefill: Option<&Value>) -> std::result::Result<Option<Value>, InquireError> {
    let fields = step.fields.clone().unwrap_or_default();
    let before = prefill
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if !step.message.is_empty() {
        println!("{}", style::bold(&step.message));
    }
    let mut answered: Map<String, Value> = Map::new();
    let mut history: Vec<usize> = Vec::new();
    let mut index = 0;
    while index < fields.len() {
        let field = &fields[index];
        if !visible(field, &answered, &fields) {
            index += 1;
            continue;
        }
        let start = answered
            .get(&field.name)
            .or_else(|| before.get(&field.name))
            .or(field.default.as_ref())
            .cloned();
        match ask_field(field, start.as_ref()) {
            Ok(value) => {
                answered.insert(field.name.clone(), value);
                history.push(index);
                index += 1;
            }
            Err(InquireError::OperationCanceled) => match history.pop() {
                Some(previous) => index = previous,
                None => return Ok(None),
            },
            Err(error) => return Err(error),
        }
    }
    // Fields hidden by the final answers aren't sent.
    let snapshot = answered.clone();
    answered.retain(|name, _| {
        fields
            .iter()
            .any(|field| &field.name == name && visible(field, &snapshot, &fields))
    });
    Ok(Some(Value::Object(answered)))
}

fn ask_field(field: &Field, start: Option<&Value>) -> std::result::Result<Value, InquireError> {
    let label = if field.label.is_empty() {
        field.name.as_str()
    } else {
        field.label.as_str()
    };
    match field.kind.as_str() {
        "text" if field.paragraphs == Some(true) => {
            let initial = as_text(start).unwrap_or_default();
            let text = Editor::new(label)
                .with_predefined_text(&initial)
                .with_help_message("a paragraph a line")
                .prompt()?;
            Ok(Value::String(text.trim_end().to_string()))
        }
        "text" => {
            let initial = as_text(start).unwrap_or_default();
            let mut prompt = Text::new(label)
                .with_initial_value(&initial)
                .with_placeholder(&field.placeholder);
            if field.required {
                prompt = prompt.with_validator(|raw: &str| {
                    Ok(if raw.trim().is_empty() {
                        Validation::Invalid("This one's needed.".into())
                    } else {
                        Validation::Valid
                    })
                });
            }
            prompt.prompt().map(Value::String)
        }
        "integer" => {
            let initial = as_text(start).unwrap_or_default();
            let (min, max, required) = (field.min, field.max, field.required);
            Text::new(label)
                .with_initial_value(&initial)
                .with_placeholder(&field.placeholder)
                .with_validator(move |raw: &str| {
                    Ok(match integer_problem(raw, min, max, !required) {
                        Some(problem) => Validation::Invalid(problem.into()),
                        None => Validation::Valid,
                    })
                })
                .prompt()
                .map(|text| Value::String(text.trim().to_string()))
        }
        "select" => {
            let choices = field.options.clone().unwrap_or_default();
            select(label, &choices, start).map(|index| choices[index].value.clone())
        }
        "damage" => {
            let choices = field.options.clone().unwrap_or_default();
            let rows: Vec<Value> = start.and_then(Value::as_array).cloned().unwrap_or_default();
            let mut made = Vec::new();
            for row in 0.. {
                let before = rows.get(row);
                let dice = as_text(before.and_then(|row| row.get("dice"))).unwrap_or_default();
                let placeholder = if field.placeholder.is_empty() {
                    "1d8+3".to_string()
                } else {
                    field.placeholder.clone()
                };
                let dice = Text::new(&format!("{label} {}: dice", row + 1))
                    .with_initial_value(&dice)
                    .with_placeholder(&placeholder)
                    .with_help_message("blank when that's all the damage")
                    .prompt()?;
                if dice.trim().is_empty() {
                    break;
                }
                let kind = if choices.is_empty() {
                    Value::String(Text::new(&format!("{label} {}: type", row + 1)).prompt()?)
                } else {
                    let index = select(
                        &format!("{label} {}: type", row + 1),
                        &choices,
                        before.and_then(|row| row.get("type")),
                    )?;
                    choices[index].value.clone()
                };
                made.push(json!({"dice": dice.trim(), "type": kind}));
            }
            Ok(Value::Array(made))
        }
        other => Err(InquireError::InvalidConfiguration(format!(
            "the server asked for a field of a kind this mimic doesn't know ({other}): update mimic"
        ))),
    }
}
