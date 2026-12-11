//! #1063: a look-alike letter in a qualifier or environment word beside a key, token or secret
//! word, with a separator look-alike right beside the letter. The two unreadable characters sit
//! side by side, so they are one run of placeholders, and no role of a whole run reads them as a
//! separator and a letter: `key∙Ꮒrod.js` reads `key-prod.js`, and `my∙Ꮒpikey.py` reads
//! `my-apikey.py`. A completed word now has the placeholders left beside it in its run read as
//! a separator too. Each case has a copied twin: a qualifier or environment word alone (`api`)
//! never leaves a file out. The names below are made up.

use super::super::record::ContainerRunRecord;
use super::*;
use std::fs;

// U+2219 (`∙`) is a separator look-alike the fold cannot read; U+13C2 (Cherokee `Ꮒ`) is a letter
// it cannot read; U+0483 is a combining Cyrillic titlo, which the fold cannot read either.

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn assert_rule(names: &[&str], rule: ExclusionRule) {
    for name in names {
        assert_eq!(exclusion_rule(name), Some(rule), "{name:?}");
    }
}

fn assert_copied(names: &[&str]) {
    for name in names {
        assert_eq!(exclusion_rule(name), None, "{name:?} should be copied");
    }
}

#[test]
fn a_separator_look_alike_before_a_swapped_letter_of_an_environment_word_leaves_the_name_out() {
    assert_rule(
        &[
            "key\u{2219}\u{13C2}rod.js",
            "key\u{2219}\u{13C2}ev.rb",
            "key\u{2219}\u{13C2}taging.js",
            "key\u{2219}\u{13C2}evelopment.rb",
            "apikey\u{2219}\u{13C2}reprod.js",
            // A letter of a script with no Latin look-alikes in the same place.
            "key\u{2219}\u{53E3}ocal.js",
        ],
        ExclusionRule::UnsureLookAlike,
    );
}

#[test]
fn a_separator_look_alike_before_a_swapped_letter_of_a_qualifier_leaves_the_name_out() {
    assert_rule(
        &[
            "my\u{2219}\u{13C2}pikey.py",
            "my\u{2219}\u{13C2}uthtoken.ts",
            "app\u{2219}\u{13C2}rivatekey.py",
            "my\u{2219}\u{13C2}eploytoken.ts",
            "my\u{2219}\u{53E3}ccesskey.py",
        ],
        ExclusionRule::UnsureLookAlike,
    );
}

#[test]
fn a_folder_with_a_separator_look_alike_before_a_swapped_environment_letter_is_left_out() {
    for name in [
        "secrets\u{2219}\u{13C2}rod",
        "secrets\u{2219}\u{13C2}\u{0483}taging",
        "credentials\u{2219}\u{13C2}ev",
    ] {
        assert_eq!(
            folder_rule(name),
            Some(ExclusionRule::UnsureLookAlike),
            "{name:?}"
        );
    }
}

#[test]
fn a_qualifier_or_environment_word_alone_is_still_copied() {
    assert_copied(&[
        // `api` alone, a swapped letter in it, with and without a separator look-alike.
        "api.py",
        "\u{13C2}pi.py",
        "my\u{2219}\u{13C2}pi.py",
        "my\u{2219}\u{13C2}pi_client.ts",
        // An environment word with no secret, key or token word beside it.
        "report\u{2219}\u{13C2}rod.js",
        "\u{13C2}rod.js",
        "draft\u{2219}\u{13C2}ev.md",
        // A qualifier after the key word is not one.
        "key\u{2219}\u{13C2}ession.py",
        // `?a` could spell `qa`, but no secret word is beside it.
        "draft\u{2219}\u{13C2}a.md",
    ]);
}

#[test]
fn such_a_file_is_left_out_of_a_real_copy_named_with_the_opt_in_and_can_be_opted_in() {
    let src = tempfile::tempdir().unwrap();
    write(
        src.path(),
        "config/key\u{2219}\u{13C2}rod.js",
        "module.exports = \"made-up\";",
    );
    write(
        src.path(),
        "src/my\u{2219}\u{13C2}pikey.py",
        "KEY = \"made-up\"",
    );
    write(
        src.path(),
        "src/my\u{2219}\u{13C2}pi.py",
        "def call(): pass",
    );
    let copy = copy_worktree(src.path()).unwrap();
    let mut named: Vec<(String, ExclusionRule)> = copy
        .left_out()
        .iter()
        .map(|f| (f.path.clone(), f.rule))
        .collect();
    named.sort();
    assert_eq!(
        named,
        vec![
            (
                "config/key\u{2219}\u{13C2}rod.js".to_string(),
                ExclusionRule::UnsureLookAlike
            ),
            (
                "src/my\u{2219}\u{13C2}pikey.py".to_string(),
                ExclusionRule::UnsureLookAlike
            ),
        ]
    );
    assert!(copy.path().join("src/my\u{2219}\u{13C2}pi.py").is_file());
    // The record names the file and says a job can opt it in, as for every unsure name.
    let record = ContainerRunRecord {
        left_out: copy.left_out().to_vec(),
        ..ContainerRunRecord::default()
    };
    let lines = record.left_out_lines().join("\n");
    assert!(
        lines.contains("config/key\u{2219}\u{13C2}rod.js"),
        "{lines}"
    );
    assert!(lines.contains("a job can opt it in"), "{lines}");

    // The opt-in twin: the job names it, the copy holds it and the record lists it.
    let options = CopyOptions {
        opt_in: vec!["config/key\u{2219}\u{13C2}rod.js".to_string()],
    };
    let opted = copy_worktree_with(src.path(), options).unwrap();
    assert!(opted
        .path()
        .join("config/key\u{2219}\u{13C2}rod.js")
        .is_file());
    assert_eq!(
        opted
            .opted_in()
            .iter()
            .map(|f| (f.path.as_str(), f.rule))
            .collect::<Vec<_>>(),
        vec![(
            "config/key\u{2219}\u{13C2}rod.js",
            ExclusionRule::UnsureLookAlike
        )]
    );
}

/// Every qualifier and environment word with one letter swapped (alone, carrying a mark, or with
/// a separator look-alike on either side of it), beside a key, token or secret word, is left out
/// whenever the plain name is. A sweep, so a shape the named cases above miss is caught.
#[test]
fn every_swapped_letter_of_a_qualifier_or_environment_word_beside_a_rule_word_is_left_out() {
    const SWAPS: &[&str] = &[
        "\u{13C2}",
        "\u{13C2}\u{0483}",
        "\u{2219}\u{13C2}",
        "\u{13C2}\u{2219}",
    ];
    fn swapped(word: &str) -> Vec<String> {
        let chars: Vec<char> = word.chars().collect();
        let mut out = Vec::new();
        for i in 0..chars.len() {
            for swap in SWAPS {
                let mut name: String = chars[..i].iter().collect();
                name.push_str(swap);
                name.extend(&chars[i + 1..]);
                out.push(name);
            }
        }
        out
    }
    let mut pairs: Vec<(String, String)> = Vec::new();
    for qualifier in KEY_QUALIFIERS {
        for word in ["key", "token"] {
            for (before, between) in [("", "_"), ("my\u{2219}", ""), ("my-", "")] {
                let plain = format!("{before}{qualifier}{between}{word}.py");
                for q in swapped(qualifier) {
                    pairs.push((plain.clone(), format!("{before}{q}{between}{word}.py")));
                }
            }
        }
    }
    for env in ENVIRONMENT_WORDS {
        for word in ["key", "token", "secrets"] {
            for between in ["-", "\u{2219}"] {
                let plain = format!("{word}{between}{env}.js");
                for e in swapped(env) {
                    pairs.push((plain.clone(), format!("{word}{between}{e}.js")));
                    pairs.push((
                        format!("{env}{between}{word}.js"),
                        format!("{e}{between}{word}.js"),
                    ));
                }
            }
        }
    }
    let mut checked = 0;
    let mut copied = Vec::new();
    for (plain, name) in &pairs {
        if exclusion_rule(plain).is_none() {
            continue;
        }
        checked += 1;
        if exclusion_rule(name).is_none() {
            copied.push(name.clone());
        }
    }
    assert!(checked > 1_000, "the sweep checked only {checked} names");
    assert!(copied.is_empty(), "copied: {copied:?}");
}
