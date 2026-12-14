//! Where `--out` says to save what the server made: a file, or a folder for several. `render`
//! writes nothing until every file is in hand and `--out` fits them.

use std::path::Path;

/// `--out` names a folder: it ends in `/`, is a folder already, or has no file ending.
pub fn is_folder(out: &str) -> bool {
    out.ends_with('/')
        || out.ends_with(std::path::MAIN_SEPARATOR)
        || Path::new(out).is_dir()
        || Path::new(out).extension().is_none()
}

fn suffix(name: &str) -> String {
    Path::new(name)
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

/// A problem with `--out` for files with these names (made by `output`), or `None`.
pub fn out_problem(out: &str, names: &[String], output: &str) -> Option<String> {
    if is_folder(out) || names.is_empty() {
        return None;
    }
    let made = suffix(&names[0]);
    if suffix(out) != made {
        return Some(format!(
            "--out: {output} makes {made} files: give a path ending in {made}, or a folder (ending in /)"
        ));
    }
    if names.len() > 1 {
        let stem = Path::new(out).with_extension("");
        return Some(format!(
            "--out {out}: that's one file, and there are {} files: give a folder, e.g. --out {}/",
            names.len(),
            stem.display()
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn out_must_fit_what_was_made() {
        assert_eq!(
            out_problem("session.pdf", &names(&["a.pdf"]), "cards"),
            None
        );
        assert_eq!(
            out_problem("Stats/", &names(&["a.png", "b.png"]), "image"),
            None
        );
        assert_eq!(
            out_problem("Stats", &names(&["a.png", "b.png"]), "image"),
            None
        );
        assert!(out_problem("x.png", &names(&["a.pdf"]), "cards")
            .unwrap()
            .contains("makes .pdf files"));
        assert!(out_problem("x.png", &names(&["a.png", "b.png"]), "image")
            .unwrap()
            .contains("there are 2 files: give a folder, e.g. --out x/"));
    }
}
