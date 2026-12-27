//! No value of a setting gets into the form, a message or the result.

use super::{owned, view};
use crate::setting_ends::form::SettingName;
use crate::setting_ends::{compare, read};

const MARKER: &str = "PLANTED_MARKER_7731";

#[test]
fn a_planted_value_is_nowhere_in_the_result() {
    let low = MARKER.to_lowercase();
    let files = [
        ("package.json", "{}".to_string()),
        (".env.example", format!("A_KEY={MARKER}\nB_KEY=\"{MARKER}\n{MARKER}=\nx\"\n")),
        ("web/.env.example", format!("C_KEY='{low}\n")),
        (
            "keys/.env.example",
            format!("D_KEY=-----BEGIN X-----\n{MARKER}=\n-----END X-----\nE_KEY={low}\n{low}==\n"),
        ),
        (".env", format!("A_KEY={MARKER}\n")),
        ("docker-compose.yml", format!("services:\n  a:\n    build: .\n    environment:\n      G_KEY: {MARKER}\n")),
        ("README.md", format!("A_KEY={MARKER}")),
        ("c/package.json", "{}".to_string()),
        (
            "c/compose.yml",
            format!("services:\n  a:\n    build: .\n    environment:\n      G_KEY: {MARKER}\n      - H_KEY={low}\n"),
        ),
        ("a/package.json", "{}".to_string()),
        ("a/fly.toml", format!("[env]\nI_KEY = '{MARKER}'\n")),
        ("b/package.json", "{}".to_string()),
        ("b/Dockerfile", format!("FROM x\nENV J_KEY={MARKER} K_KEY={low}\nENV L_KEY {low}\n")),
        (
            "src/app.ts",
            format!("send(process.env.A_KEY ?? '{MARKER}'); send(process.env.Z_KEY || `{low}`);"),
        ),
        ("src/broken.ts", format!("const x = {{ '{MARKER}': process.env.Q_KEY! ")),
        (
            "src/env.ts",
            format!("import {{ z }} from 'zod'; z.object({{ Y_KEY: z.string().default('{MARKER}') }}).parse(process.env);"),
        ),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(p, c)| (*p, c.as_str())).collect();
    let files = owned(&files);
    let ends = read(&view(&files));
    assert!(ends.sets.len() >= 9 && ends.reads.len() >= 3, "{ends:#?}");
    let all = format!("{ends:?} {:?}", compare::compare(&ends, true));
    assert!(!all.contains(MARKER) && !all.contains(&low), "{all}");
}

#[test]
fn a_name_has_to_look_like_one_and_not_like_a_key() {
    for name in ["A_KEY", "_A", "S3_BUCKET", "NEXT_PUBLIC_URL"] {
        assert!(SettingName::read(name).is_some(), "{name}");
    }
    // Put together here, so that no text of this repository looks like a key.
    let key = format!("AKIA{}", "IOSFODNN7ABCDEFG");
    let long = "A".repeat(81);
    for text in [
        "",
        "a_key",
        "A-KEY",
        "7A",
        "___",
        "A KEY",
        key.as_str(),
        long.as_str(),
    ] {
        assert!(SettingName::read(text).is_none(), "{text}");
    }
}
