//! `mimic guide`: how to use the command, for agents, built into the binary so it always matches
//! the version installed. `--skill` prints the agent skill that points to it
//! (`skills/mimic/SKILL.md`), to install in an agent's skills folder.

/// The guide, as written. Its links name the hosted server.
pub const GUIDE: &str = include_str!("guide.md");

/// The agent skill, in the open `SKILL.md` format: YAML front matter, then Markdown.
pub const SKILL: &str = include_str!("../skills/mimic/SKILL.md");

const HOSTED: &str = "https://mimic.unlaunched.dev";

/// The guide, with its links pointing at `host` (every server has the same docs).
pub fn text(host: &str) -> String {
    let host = host.trim_end_matches('/');
    if host == HOSTED {
        GUIDE.to_string()
    } else {
        GUIDE.replace(HOSTED, host)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_follow_the_server() {
        assert_eq!(text(HOSTED), GUIDE);
        let local = text("http://localhost:8765/");
        assert!(local.contains("http://localhost:8765/llms.txt"));
        assert!(!local.contains(HOSTED));
    }
}
