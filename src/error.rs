//! What goes wrong, and how it's told: on stderr for a person, and with `--json` also as JSON on
//! stdout, so a script or an agent gets the same problems in a form it can read.

use std::fmt;

use serde_json::json;

use crate::style;

#[derive(Debug)]
pub enum Error {
    /// One line: `Error: ...`.
    Msg(String),
    /// A heading and every problem under it.
    List { heading: String, items: Vec<String> },
    /// The server said no: its status, and the problems it sent.
    Api {
        status: u16,
        message: String,
        problems: Vec<String>,
    },
    /// Ctrl-C at a question.
    Cancelled,
    /// Already told (e.g. `check --json` printed its problems): exit 1 and say nothing more.
    Reported,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn msg(message: impl Into<String>) -> Self {
        Error::Msg(message.into())
    }

    pub fn list(heading: impl Into<String>, items: Vec<String>) -> Self {
        Error::List {
            heading: heading.into(),
            items,
        }
    }

    /// Every problem, one line each.
    pub fn lines(&self) -> Vec<String> {
        match self {
            Error::Msg(message) => vec![message.clone()],
            Error::List { items, .. } => items.clone(),
            Error::Api {
                message, problems, ..
            } => {
                if problems.is_empty() {
                    vec![message.clone()]
                } else {
                    problems.clone()
                }
            }
            Error::Cancelled => vec!["cancelled".into()],
            Error::Reported => vec![],
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::List { heading, items } => write!(f, "{heading} {}", items.join("; ")),
            other => write!(f, "{}", other.lines().join("; ")),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Msg(error.to_string())
    }
}

/// Tell the person (stderr) and, with `--json`, the program reading stdout.
pub fn report(error: &Error, json: bool) {
    match error {
        Error::Reported => return,
        Error::Cancelled => eprintln!("Cancelled."),
        Error::Msg(message) => eprintln!("{}", style::red_err(&format!("Error: {message}"))),
        Error::List { heading, items } => {
            eprintln!("{}", style::red_err(heading));
            for item in items {
                eprintln!("  {item}");
            }
        }
        Error::Api {
            message, problems, ..
        } => {
            if problems.len() > 1 {
                eprintln!("{}", style::red_err("The server said:"));
                for problem in problems {
                    eprintln!("  {problem}");
                }
            } else {
                eprintln!("{}", style::red_err(&format!("Error: {message}")));
            }
        }
    }
    if json {
        let status = match error {
            Error::Api { status, .. } => json!(status),
            _ => json!(null),
        };
        let heading = match error {
            Error::List { heading, .. } => heading.trim_end_matches(':').to_string(),
            other => other.lines().first().cloned().unwrap_or_default(),
        };
        let problems: Vec<_> = error
            .lines()
            .into_iter()
            .map(|text| json!({"text": text}))
            .collect();
        let body = json!({"ok": false, "error": heading, "status": status, "problems": problems});
        println!(
            "{}",
            serde_json::to_string_pretty(&body).unwrap_or_default()
        );
    }
}
