//! Colour, only when it's a terminal that wants it (no NO_COLOR).

use std::io::IsTerminal;

fn wanted(terminal: bool) -> bool {
    terminal && std::env::var_os("NO_COLOR").is_none_or(|value| value.is_empty())
}

fn paint(text: &str, code: &str, terminal: bool) -> String {
    if wanted(terminal) {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

/// Red, for stderr.
pub fn red_err(text: &str) -> String {
    paint(text, "31", std::io::stderr().is_terminal())
}

/// Red, for stdout.
pub fn red(text: &str) -> String {
    paint(text, "31", std::io::stdout().is_terminal())
}

/// Bold, for stdout.
pub fn bold(text: &str) -> String {
    paint(text, "1", std::io::stdout().is_terminal())
}

/// Dim, for stdout.
pub fn dim(text: &str) -> String {
    paint(text, "2", std::io::stdout().is_terminal())
}
