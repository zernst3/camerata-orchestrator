use super::{owned, view};
use crate::setting_ends::form::Ends;
use crate::setting_ends::form::Kind;
use crate::setting_ends::read;

fn ends(path: &str, text: &str) -> Ends {
    let files = owned(&[(path, text)]);
    read(&view(&files))
}

fn names(text: &str) -> Vec<String> {
    let found = ends(".env.example", text);
    let line = |s: &crate::setting_ends::form::Set| format!("{}:{}", s.name.as_str(), s.place.line);
    found.sets.iter().map(line).collect()
}

#[test]
fn an_example_file_is_known_by_its_name() {
    for path in [
        ".env.example",
        ".env.sample",
        ".env.template",
        ".env.dist",
        ".env.local.example",
        ".env.example.local",
        "apps/web/.env-example",
        "example.env",
        "env.example",
    ] {
        assert_eq!(ends(path, "A_KEY=\n").sets.len(), 1, "{path}");
    }
    // With values it counts only where no example stands.
    for path in [".env", ".env.production", "docker-compose.env"] {
        let kinds: Vec<Kind> = ends(path, "A_KEY=\n").sets.iter().map(|s| s.kind).collect();
        assert_eq!(kinds, [Kind::EnvFile], "{path}");
    }
    for path in ["example.ts", "src/environment.example.ts"] {
        assert_eq!(ends(path, "A_KEY=\n").sets.len(), 0, "{path}");
    }
}

#[test]
fn the_names_of_every_form_are_read() {
    let text = "# A comment\nA_KEY=\nexport B_KEY=x\n  C_KEY = 'y' # why\n\nD_KEY=\"z\"\r\nE_KEY\n# F_KEY=\nlower=x\n";
    assert_eq!(
        names(text),
        ["A_KEY:2", "B_KEY:3", "C_KEY:4", "D_KEY:6", "F_KEY:8", "LOWER:9"]
    );
}

#[test]
fn a_value_over_several_lines_gives_no_names() {
    let quoted = "A_KEY=\"first\nNOT_A_NAME=x\nlast\"\nB_KEY=\n";
    assert_eq!(names(quoted), ["A_KEY:1", "B_KEY:4"]);
    let block = "A_KEY=-----BEGIN KEY-----\nABCDEF==\nGHIJ=\n-----END KEY-----\nB_KEY=\n";
    assert_eq!(names(block), ["A_KEY:1", "B_KEY:5"]);
    // The end of a coded text looks like a name with an empty value.
    assert_eq!(names("A_KEY=abc\nABC123==\n"), ["A_KEY:1"]);
    // Without an end the rest of the file is not guessed at.
    let open = ends(".env.example", "A_KEY=\"first\nB_KEY=\n");
    assert_eq!((open.sets.len(), open.not_read.len()), (1, 1));
}
