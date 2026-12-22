//! What a `.env` file may set.
//!
//! Every binary loads a `.env` from the folder it is started in, or from a parent of it. That
//! folder can be a client's repository, whose `.env` is the client's file and not the operator's.
//! So the file may set the names `.env.example` documents and no other: not a variable that
//! names a program to run, a library to load, a proxy, a data folder or an address to listen on.
//! Those come from the operator's own environment alone.

/// The template of the file, which doubles as the list of the names it may set.
const TEMPLATE: &str = include_str!("../../../.env.example");

/// The names [`TEMPLATE`] documents: its `NAME=` lines, the commented out ones included.
fn documented() -> impl Iterator<Item = &'static str> {
    TEMPLATE
        .lines()
        .filter_map(|line| line.trim_start_matches("# ").split_once('='))
        .map(|(name, _)| name)
        .filter(|name| name.bytes().all(|b| b.is_ascii_uppercase() || b == b'_'))
}

/// The part of a `.env` file, given as its `(name, value)` pairs, that a binary may load: `.env`
/// text with the names [`TEMPLATE`] documents and their values, for `dotenvy::from_read`. Also how
/// many names were left out, for [`left_out_message`].
pub fn documented_part(pairs: impl IntoIterator<Item = (String, String)>) -> (String, usize) {
    let mut text = String::new();
    let mut left_out = 0;
    for (name, value) in pairs {
        if documented().any(|d| d == name) {
            text.push_str(&format!("{name}={}\n", quoted(&value)));
        } else {
            left_out += 1;
        }
    }
    (text, left_out)
}

/// `value` as a `.env` file spells it so that it is read back unchanged.
fn quoted(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\\' | '"' | '$' => out.extend(['\\', c]),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The line for stderr when [`documented_part`] left names out. It counts them and names none: the file may
/// be a client's.
pub fn left_out_message(left_out: usize) -> Option<String> {
    (left_out > 0).then(|| {
        format!(
            "[camerata] {left_out} name(s) in the .env file were not loaded: a .env file sets only \
             the names .env.example lists. Set anything else in the environment itself."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(name: &str) -> (String, String) {
        (name.to_string(), "made-up".to_string())
    }

    #[test]
    fn a_dot_env_sets_documented_names_and_no_other() {
        let refused = [
            "CAMERATA_CLAUDE_PROGRAM",
            "CAMERATA_GATEWAY_BIN",
            "CAMERATA_SERVER_ADDR",
            "CAMERATA_BFF_URL",
            "CAMERATA_DATA_DIR",
            "NODE_OPTIONS",
            "RUSTC_WRAPPER",
            "GIT_SSH_COMMAND",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "HTTPS_PROXY",
            "ANTHROPIC_BASE_URL",
        ];
        let names = refused.iter().chain(&["CAMERATA_GITHUB_REPO"]);
        let (text, left_out) = documented_part(names.map(|n| pair(n)));
        assert_eq!(text, "CAMERATA_GITHUB_REPO=\"made-up\"\n");
        assert_eq!(left_out, refused.len());
    }

    /// A value cannot end its line and start another name.
    #[test]
    fn every_value_stays_on_its_own_line() {
        let value = "a\"\nLD_PRELOAD=x\\ $HOME ${HOME} '#";
        let (text, _) = documented_part([("CAMERATA_GITHUB_REPO".to_string(), value.to_string())]);
        assert_eq!(text.lines().count(), 1, "{text}");
        assert_eq!(
            text,
            "CAMERATA_GITHUB_REPO=\"a\\\"\\nLD_PRELOAD=x\\\\ \\$HOME \\${HOME} '#\"\n"
        );
    }

    /// The template decides what a file from a client's folder may set, so a name joins this list
    /// only when a value a stranger chose is harmless: never a program, a path or an address.
    #[test]
    fn the_names_a_file_may_set_are_these() {
        let names: std::collections::BTreeSet<_> = documented().collect();
        let expected = [
            "ANTHROPIC_API_KEY",
            "CAMERATA_GITHUB_PROJECT_KIND",
            "CAMERATA_GITHUB_PROJECT_NUMBER",
            "CAMERATA_GITHUB_PROJECT_OWNER",
            "CAMERATA_GITHUB_REPO",
            "CAMERATA_GITHUB_TOKEN",
            "CAMERATA_LIVE_BUILD",
            "CAMERATA_LLM_VENDOR",
            "CAMERATA_POLL_DEPLOY_SECS",
            "CAMERATA_POLL_TRACKER_SECS",
            "CAMERATA_UI_NOTIFY_SECS",
            "OPENROUTER_API_KEY",
        ];
        assert_eq!(names, expected.into_iter().collect());
    }

    #[test]
    fn the_message_counts_the_names_and_is_silent_without_any() {
        assert_eq!(left_out_message(0), None);
        assert!(left_out_message(3).unwrap().contains("3 name(s)"));
    }
}
