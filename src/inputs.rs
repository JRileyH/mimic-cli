//! Inputs as typed, slugs, and paths as messages show them. The server keeps the same rules for
//! refs (https://mimic.unlaunched.dev/docs/api, "How a ref is found"): keep the two in step.
//!
//! An input is `<ref>[:count][=name]`. It's split once on the first `=`: everything after it is
//! the name (it can hold `:` and `=`). Then a trailing `:<count>` comes off what's left. A `:` can't
//! be in a slug, so a `:` followed by anything without a `/` is a count, and a count that isn't a
//! whole number above 0 is a problem.

use std::path::{Component, Path, PathBuf};

use unicode_normalization::UnicodeNormalization;

use crate::home::user_home;

/// One input as typed: `lizardfolk.json:5=Scout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSpec {
    pub reference: String,
    pub count: u32,
    /// The name it goes by: a monster under a name is an NPC.
    pub name: String,
}

pub fn parse_input(text: &str) -> Result<InputSpec, String> {
    let (reference, equals, name) = match text.split_once('=') {
        Some((reference, name)) => (reference, true, name.trim()),
        None => (text, false, ""),
    };
    if equals && name.is_empty() {
        return Err(format!(
            "\"{text}\": nothing after \"=\": give the name it goes by, or leave the \"=\" off"
        ));
    }
    let mut reference = reference;
    let mut count = 1;
    if let Some((head, tail)) = reference.rsplit_once(':') {
        // "C:\Notes\x.json" and "./a:b/c.json" are paths, not counts.
        if !tail.contains('/') && !tail.contains('\\') {
            let tail = tail.trim();
            match tail.parse::<u32>() {
                Ok(number) if number >= 1 && tail.chars().all(|c| c.is_ascii_digit()) => {
                    reference = head;
                    count = number;
                }
                _ => {
                    return Err(format!(
                        "\"{text}\": the count after \":\" should be a whole number above 0, not \"{tail}\""
                    ))
                }
            }
        }
    }
    let reference = reference.trim();
    if reference.is_empty() {
        let what = if equals {
            "whose stat block the name goes on"
        } else {
            "which file"
        };
        return Err(format!(
            "\"{text}\": no file: say {what}, e.g. \"captain.json=Captain Ru'Kesh\""
        ));
    }
    Ok(InputSpec {
        reference: reference.to_string(),
        count,
        name: name.to_string(),
    })
}

/// A path ends in `.json`, or starts with `/`, `./`, `../` or `~/`. A `/` alone doesn't make one:
/// "Enlarge/Reduce" is a spell's name.
pub fn looks_like_path(reference: &str) -> bool {
    let reference = reference.trim();
    reference.to_lowercase().ends_with(".json")
        || ["/", "./", "../", "~/", ".\\", "..\\", "~\\"]
            .iter()
            .any(|start| reference.starts_with(start))
}

/// "monster", "lizardfolk" -> "monster-lizardfolk": a record's id in the library.
pub fn library_id(type_name: &str, slug: &str) -> String {
    format!("{type_name}-{slug}")
}

/// "Éowyn the Bold" -> "eowyn-the-bold".
pub fn slugify(name: &str) -> String {
    // Split accented letters into letter + accent, then drop anything non-ASCII.
    let ascii: String = name
        .nfkd()
        .filter(char::is_ascii)
        .collect::<String>()
        .to_lowercase();
    let mut slug = String::new();
    let mut gap = false;
    for c in ascii.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !slug.is_empty() {
                slug.push('-');
            }
            gap = false;
            slug.push(c);
        } else {
            gap = true;
        }
    }
    slug
}

/// A message if the slug can't be used in the library, else `None`.
pub fn slug_problem(slug: &str) -> Option<&'static str> {
    let mut chars = slug.chars();
    match chars.next() {
        None => Some("the slug can't be empty"),
        Some(first) if !(first.is_ascii_lowercase() || first.is_ascii_digit()) => {
            Some("use lowercase letters, digits, '-' or '_' (starting with a letter or digit)")
        }
        _ if !chars
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') =>
        {
            Some("use lowercase letters, digits, '-' or '_' (starting with a letter or digit)")
        }
        _ => None,
    }
}

/// `~/x` -> your home folder's `x`.
pub fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        return user_home();
    }
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => user_home().join(rest),
        None => PathBuf::from(path),
    }
}

/// `path` from `base` if it's relative, with symlinks and `..` worked out.
pub fn absolute(path: &Path, base: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    if let Ok(real) = joined.canonicalize() {
        return real;
    }
    // It isn't there, so canonicalize the deepest folder that is and put the rest back on: a
    // missing file then resolves the same way as the folder it would be in (through symlinks,
    // and on Windows to `\\?\` and long names, not `RUNNER~1`).
    let normal = normalize(&joined);
    let mut missing = Vec::new();
    let mut existing = normal.as_path();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return missing
                .iter()
                .rev()
                .fold(real, |path, part| path.join(part));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                missing.push(name);
                existing = parent;
            }
            _ => return normal,
        }
    }
}

/// `..` and `.` worked out without asking the disk (for a path that doesn't exist).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// A path as messages show it: from the current folder when it's inside it, else from your home
/// folder (`~/...`), else in full. Always with `/` between folders.
pub fn display_path(path: &Path) -> String {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    display_path_from(path, &cwd)
}

pub fn display_path_from(path: &Path, cwd: &Path) -> String {
    let resolved = absolute(path, cwd);
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let shown = if let Ok(inside) = resolved.strip_prefix(&cwd) {
        if inside.as_os_str().is_empty() {
            ".".to_string()
        } else {
            inside.to_string_lossy().into_owned()
        }
    } else {
        let home = user_home();
        let home = home.canonicalize().unwrap_or(home);
        match resolved.strip_prefix(&home) {
            Ok(inside) => Path::new("~").join(inside).to_string_lossy().into_owned(),
            Err(_) => without_verbatim(&resolved.to_string_lossy()),
        }
    };
    shown.replace('\\', "/")
}

/// Windows' canonical paths start `\\?\`; people write them without it.
fn without_verbatim(path: &str) -> String {
    match path.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => rest.to_string(),
        },
        None => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(reference: &str, count: u32, name: &str) -> InputSpec {
        InputSpec {
            reference: reference.into(),
            count,
            name: name.into(),
        }
    }

    #[test]
    fn inputs_as_typed() {
        assert_eq!(
            parse_input("lizardfolk").unwrap(),
            spec("lizardfolk", 1, "")
        );
        assert_eq!(
            parse_input("lizardfolk.json:5").unwrap(),
            spec("lizardfolk.json", 5, "")
        );
        assert_eq!(
            parse_input("captain.json=Captain Ru'Kesh").unwrap(),
            spec("captain.json", 1, "Captain Ru'Kesh")
        );
        assert_eq!(
            parse_input("red-sail-captain:2=Gorrath").unwrap(),
            spec("red-sail-captain", 2, "Gorrath")
        );
        // Everything after the first "=" is the name, ":" and "=" too.
        assert_eq!(
            parse_input("x.json=A: the = B:3").unwrap(),
            spec("x.json", 1, "A: the = B:3")
        );
        assert_eq!(parse_input("\"Potion of Healing\":2").unwrap().count, 2);
        // A ":" before a "/" is part of a path.
        assert_eq!(
            parse_input("./odd:dir/x.json").unwrap(),
            spec("./odd:dir/x.json", 1, "")
        );
        assert_eq!(
            parse_input("C:\\Notes\\x.json").unwrap().reference,
            "C:\\Notes\\x.json"
        );
    }

    #[test]
    fn inputs_that_wont_do() {
        assert!(parse_input("x.json=")
            .unwrap_err()
            .contains("nothing after \"=\""));
        assert!(parse_input("x.json:0")
            .unwrap_err()
            .contains("whole number above 0, not \"0\""));
        assert!(parse_input("x.json:two")
            .unwrap_err()
            .contains("not \"two\""));
        assert!(parse_input("x.json:-1").unwrap_err().contains("not \"-1\""));
        assert!(parse_input(":3").unwrap_err().contains("which file"));
        assert!(parse_input("=Bob")
            .unwrap_err()
            .contains("whose stat block"));
    }

    #[test]
    fn paths_and_names() {
        for path in ["x.json", "Notes/X.JSON", "/abs/x", "./x", "../x", "~/x"] {
            assert!(looks_like_path(path), "{path}");
        }
        for name in [
            "lizardfolk",
            "Enlarge/Reduce",
            "monster-tiger",
            "Potion of Healing",
        ] {
            assert!(!looks_like_path(name), "{name}");
        }
    }

    #[test]
    fn slugs() {
        assert_eq!(slugify("Éowyn the Bold"), "eowyn-the-bold");
        assert_eq!(slugify("Captain Ru'Kesh"), "captain-ru-kesh");
        assert_eq!(slugify("  --Enlarge/Reduce--  "), "enlarge-reduce");
        assert_eq!(slugify("!!!"), "");
        assert_eq!(slug_problem(""), Some("the slug can't be empty"));
        assert!(slug_problem("Bad").is_some());
        assert!(slug_problem("-x").is_some());
        assert!(slug_problem("ok_slug-2").is_none());
        assert_eq!(library_id("monster", "tiger"), "monster-tiger");
    }

    #[test]
    fn paths_as_shown() {
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let inside = dir.join("a/b.json");
        assert_eq!(display_path_from(&inside, &dir), "a/b.json");
        assert_eq!(display_path_from(Path::new("a/../c.json"), &dir), "c.json");
        assert_eq!(display_path_from(&dir, &dir), ".");
    }

    #[test]
    fn a_missing_file_shows_from_the_folder_its_in() {
        // The folder as given, not canonical: a symlink on macOS (/var -> /private/var) and short
        // names on Windows (RUNNER~1). A file that isn't there must still show from it.
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path();
        assert_eq!(
            display_path_from(Path::new("missing.json"), cwd),
            "missing.json"
        );
        assert_eq!(
            display_path_from(Path::new("Notes/nope.json"), cwd),
            "Notes/nope.json"
        );
        assert_eq!(
            absolute(Path::new("Notes/nope.json"), cwd),
            cwd.canonicalize().unwrap().join("Notes").join("nope.json")
        );
    }
}
