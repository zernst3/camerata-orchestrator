//! `docs/THIRD_PARTY_NOTICES.md` names every program and package Camerata downloads, at the
//! version it downloads, with its license and where it comes from (#587). Held to the pins, the
//! embedded eslint lockfile and the embedded semgrep requirements, so a bump that forgets the
//! notices fails here.

use super::pins::{self, ALL_ARTIFACTS};

fn notices() -> String {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/THIRD_PARTY_NOTICES.md");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{} must exist: {e}", path.display()))
}

/// The table row that names `name` at `version`, when there is one.
fn row<'a>(text: &'a str, name: &str, version: &str) -> Option<&'a str> {
    text.lines()
        .find(|l| l.starts_with(&format!("| {name} | {version} |")))
}

#[test]
fn every_pinned_tool_and_runtime_is_in_the_notices_with_its_license_and_source() {
    let text = notices();
    for artifact in ALL_ARTIFACTS {
        let p = pins::pins(artifact);
        let line = row(&text, p.name, p.version)
            .unwrap_or_else(|| panic!("no notices row for {} {}", p.name, p.version));
        assert!(line.contains(p.official_source), "{line}");
        assert_eq!(
            line.matches('|').count(),
            5,
            "name, version, license, source: {line}"
        );
    }
    let semgrep = row(&text, "semgrep", pins::SEMGREP_VERSION).expect("semgrep's row");
    assert!(semgrep.contains("LGPL-2.1"), "{semgrep}");
    let lzma = row(&text, "lzma-rs", "0.3.0").expect("lzma-rs, compiled into Camerata");
    assert!(lzma.contains("MIT"), "{lzma}");
}

#[test]
fn every_eslint_package_in_the_lockfile_is_in_the_notices() {
    let text = notices();
    let lock: serde_json::Value =
        serde_json::from_str(crate::tool_provisioning::ESLINT_LOCK).expect("the lockfile");
    let packages = lock["packages"].as_object().expect("lockfile v3 packages");
    let mut seen = 0;
    for (path, entry) in packages {
        let Some(name) = path
            .rsplit("node_modules/")
            .next()
            .filter(|_| !path.is_empty())
        else {
            continue;
        };
        let version = entry["version"].as_str().expect("a version");
        let license = entry["license"].as_str().expect("a license");
        let line = row(&text, name, version)
            .unwrap_or_else(|| panic!("no notices row for {name} {version}"));
        assert!(line.contains(license), "{line}");
        seen += 1;
    }
    assert!(
        seen > 100,
        "the whole tree is listed, not only the direct packages: {seen}"
    );
}

#[test]
fn every_semgrep_requirement_is_in_the_notices() {
    let text = notices();
    let mut seen = 0;
    for line in super::SEMGREP_REQUIREMENTS.lines() {
        let Some((name, rest)) = line.split_once("==") else {
            continue;
        };
        if name.starts_with([' ', '#']) {
            continue;
        }
        let version = rest.split([' ', '\\', ';']).next().unwrap_or(rest).trim();
        assert!(
            row(&text, name, version).is_some(),
            "no notices row for {name} {version}"
        );
        seen += 1;
    }
    assert_eq!(seen, 68, "every hash-locked requirement");
}

/// The notices and the README's note on them are operator-facing, so they spell it the American
/// way ("license"). A package's own metadata may still say otherwise inside its quoted license
/// name; none does today.
#[test]
fn the_notices_and_the_readme_note_spell_license_the_american_way() {
    let readme_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    let readme = std::fs::read_to_string(&readme_path).expect("the README");
    let note = readme
        .lines()
        .find(|l| l.starts_with("**Tools Camerata downloads.**"))
        .expect("the README's note on the downloaded tools");
    // Spelled in two halves so a find-and-replace of the word cannot rewrite this needle.
    let british_spelling = ["lic", "ence"].concat();
    for (name, text) in [
        ("docs/THIRD_PARTY_NOTICES.md", notices()),
        ("README.md", note.to_string()),
    ] {
        let british: Vec<&str> = text
            .lines()
            .filter(|l| l.to_lowercase().contains(&british_spelling))
            .collect();
        assert!(
            british.is_empty(),
            "{name} spells it \"{british_spelling}\"; use \"license\": {british:?}"
        );
    }
}

/// The two fonts the app and the report bundle are listed with their license (#1105, story 1b), and
/// the license files that travel with them are the OFL.
#[test]
fn the_bundled_fonts_are_in_the_notices_with_their_license() {
    let text = notices();
    for (name, license_file) in [
        (
            "Inter (Regular, Italic, SemiBold, SemiBold Italic)",
            "Inter-OFL.txt",
        ),
        ("JetBrains Mono (Regular)", "JetBrainsMono-OFL.txt"),
    ] {
        let line = text
            .lines()
            .find(|l| l.starts_with(&format!("| {name} |")))
            .unwrap_or_else(|| panic!("no notices row for {name}"));
        assert!(line.contains("SIL OFL 1.1"), "{line}");
        let license = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("templates/fonts")
                .join(license_file),
        )
        .unwrap_or_else(|e| panic!("{license_file} must ship with the font: {e}"));
        assert!(
            license.contains("SIL Open Font License, Version 1.1"),
            "{license_file}"
        );
    }
}
