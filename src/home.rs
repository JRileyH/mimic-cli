//! `~/.config/mimic`: everything the command line keeps, and nothing else of yours.
//!
//! ```text
//! ~/.config/mimic/.env             MIMIC_HOST and MIMIC_API_KEY (readable only by you)
//! ~/.config/mimic/previews.json    which preview each set of inputs opened, so the same inputs update it
//! ~/.config/mimic/flows/*.json     a wizard's answers so far, so Ctrl-C and a new run pick up where you were
//! ```
//!
//! `$XDG_CONFIG_HOME/mimic` when that is set; `MIMIC_HOME` moves the whole folder anywhere. `MIMIC_HOST` and `MIMIC_API_KEY` in the environment win
//! over the file. With no host set anywhere, requests go to https://mimic.unlaunched.dev.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::inputs::expand_tilde;

pub const DEFAULT_HOST: &str = "https://mimic.unlaunched.dev";
pub const HOME_ENV: &str = "MIMIC_HOME";
pub const HOST: &str = "MIMIC_HOST";
pub const API_KEY: &str = "MIMIC_API_KEY";

/// Your home folder.
pub fn user_home() -> PathBuf {
    std::env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// `$MIMIC_HOME`, else `$XDG_CONFIG_HOME/mimic`, else `~/.config/mimic`.
pub fn dir() -> PathBuf {
    let set = |name| {
        std::env::var(name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    if let Some(value) = set(HOME_ENV) {
        return expand_tilde(&value);
    }
    match set("XDG_CONFIG_HOME") {
        Some(config) => expand_tilde(&config).join("mimic"),
        None => user_home().join(".config").join("mimic"),
    }
}

pub fn env_path() -> PathBuf {
    dir().join(".env")
}

/// The `.env` file's settings, in order. A missing file is no settings.
pub fn read_env() -> Vec<(String, String)> {
    let Ok(text) = fs::read_to_string(env_path()) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            if line.starts_with('#') {
                return None;
            }
            let (name, value) = line.split_once('=')?;
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            Some((name.to_string(), unquote(value.trim()).to_string()))
        })
        .collect()
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if value.len() >= 2 && value.starts_with(quote) && value.ends_with(quote) {
            return &value[1..value.len() - 1];
        }
    }
    value
}

/// Where a setting's value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Environment,
    File,
    Default,
}

/// A setting: the environment first, then the file.
pub fn setting(name: &str) -> Option<(String, Source)> {
    if let Ok(value) = std::env::var(name) {
        if !value.trim().is_empty() {
            return Some((value.trim().to_string(), Source::Environment));
        }
    }
    read_env()
        .into_iter()
        .rev()
        .find(|(key, value)| key == name && !value.is_empty())
        .map(|(_, value)| (value, Source::File))
}

/// The server's URL, with no trailing slash, and where it came from.
pub fn host_and_source() -> (String, Source) {
    match setting(HOST) {
        Some((host, source)) => (host.trim_end_matches('/').to_string(), source),
        None => (DEFAULT_HOST.to_string(), Source::Default),
    }
}

pub fn host() -> String {
    host_and_source().0
}

pub fn api_key() -> Option<String> {
    setting(API_KEY).map(|(key, _)| key)
}

/// Set one value in the `.env` file (or remove it, with `None`), keeping the rest.
pub fn save(name: &str, value: Option<&str>) -> io::Result<PathBuf> {
    let mut values = read_env();
    values.retain(|(key, _)| key != name);
    if let Some(value) = value {
        values.push((name.to_string(), value.to_string()));
    }
    let text: String = values
        .iter()
        .map(|(key, value)| format!("{key}={value}\n"))
        .collect();
    let path = env_path();
    write_private(&path, text.as_bytes())?;
    Ok(path)
}

/// Make `~/.config/mimic` (only you can open it) and anything under it. The folders above it,
/// like `~/.config`, get the usual permissions if they need making: they aren't only ours.
pub fn make_dir(path: &Path) -> io::Result<()> {
    if let Some(above) = dir().parent() {
        if path.starts_with(dir()) {
            fs::create_dir_all(above)?;
        }
    }
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Write a file only you can read, all at once: a half-written file is never left behind.
pub fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        make_dir(parent)?;
    }
    let temporary = path.with_extension("tmp");
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temporary)?;
        file.write_all(data)?;
        file.sync_all()?;
    }
    fs::rename(&temporary, path)
}

/// A JSON file the command line keeps, or `null` if there isn't one (or it can't be read).
pub fn read_json(name: &str) -> serde_json::Value {
    fs::read_to_string(dir().join(name))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(serde_json::Value::Null)
}

pub fn write_json(name: &str, value: &serde_json::Value) -> io::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    write_private(&dir().join(name), text.as_bytes())
}

/// The key as `config` shows it: enough to tell keys apart, never the whole of it.
pub fn masked(key: &str) -> String {
    let chars: Vec<char> = key.chars().collect();
    if chars.len() > 12 {
        let head: String = chars[..6].iter().collect();
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("{head}…{tail}")
    } else {
        "(set)".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masked_shows_only_the_ends() {
        assert_eq!(masked("mimic_abcdefghijklmnop"), "mimic_…mnop");
        assert_eq!(masked("short"), "(set)");
    }

    #[test]
    fn unquote_takes_off_matching_quotes() {
        assert_eq!(unquote("\"https://x\""), "https://x");
        assert_eq!(unquote("'k'"), "k");
        assert_eq!(unquote("\"k"), "\"k");
    }
}
