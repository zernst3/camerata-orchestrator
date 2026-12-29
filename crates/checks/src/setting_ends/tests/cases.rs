//! Many ways to write a setting and small apps, in the text files of `cases`, each with all that is
//! read or said. The results were judged one by one; they are no copy of what the code happened to
//! say. What is known to be wrong stands under "Wrong today", with what is true.

use super::{compared, lines, owned, view};
use crate::ends_shared::{assert_apps, assert_rows, spot};
use crate::setting_ends::example_file::is_example;
use crate::setting_ends::form::{Ends, Kind, Near, Need};
use crate::setting_ends::names::near;
use crate::setting_ends::read;

fn ends(files: &[(&str, &str)]) -> Ends {
    let files = owned(files);
    read(&view(&files))
}

/// `-` for nothing.
fn listed(all: Vec<String>) -> String {
    match all.is_empty() {
        true => "-".to_string(),
        false => all.join(" "),
    }
}

/// What the code at `code` reads, sets and hides: `A A? =A ~all settings are handed on`.
fn in_code(code: &str) -> String {
    let ends = ends(&[("src/a.ts", code)]);
    let reads = ends.reads.iter().map(|read| {
        let sign = match read.need {
            Need::Needed => "",
            Need::CanDoWithout => "?",
            Need::Given => "!",
        };
        format!("{}{sign}", read.name.as_str())
    });
    let sets = ends
        .sets
        .iter()
        .map(|set| format!("={}", set.name.as_str()));
    let hidden = ends.not_read.iter().map(|n| format!("~{:?}", n.why));
    listed(reads.chain(sets).chain(hidden).collect())
}

#[test]
fn ways_to_read_a_setting() {
    assert_rows(include_str!("cases/code.txt"), in_code);
}

#[test]
fn code_that_can_do_without_a_setting() {
    assert_rows(include_str!("cases/without.txt"), in_code);
}

#[test]
fn ways_to_set_a_setting() {
    assert_rows(include_str!("cases/written.txt"), in_code);
}

#[test]
fn schemas_of_the_settings() {
    assert_rows(include_str!("cases/schemas.txt"), |code| {
        in_code(&format!("import {{ z }} from \"zod\";\n{code}"))
    });
}

#[test]
fn names_that_are_nearly_one() {
    assert_rows(include_str!("cases/names.txt"), |names| {
        let (a, b) = names.split_once(' ').expect("two names");
        assert_eq!(near(a, b), near(b, a), "{names}");
        let near = match near(a, b) {
            Some(Near::Spelling) => "spelling",
            Some(Near::Similar) => "similar",
            None => "-",
        };
        near.to_string()
    });
}

/// `text` with its signs for the ends of lines and the mark at the start.
fn written(text: &str) -> String {
    let text = text.replace("<NL>", "\n").replace("<CR>", "\r\n");
    text.replace("<BOM>", "\u{feff}")
}

#[test]
fn lines_of_an_example() {
    assert_rows(include_str!("cases/examples.txt"), |text| {
        let ends = ends(&[(".env.example", &written(text))]);
        let names = ends.sets.iter().map(|set| {
            let sign = if set.kind == Kind::Example { "" } else { "#" };
            format!("{sign}{}:{}", set.name.as_str(), set.place.line)
        });
        let hidden = ends.not_read.iter().map(|n| format!("~:{}", n.place.line));
        listed(names.chain(hidden).collect())
    });
}

#[test]
fn files_that_are_examples() {
    assert_rows(include_str!("cases/example_files.txt"), |path| {
        let is_one = is_example(path);
        let is_read = !ends(&[(path, "A=")]).sets.is_empty();
        match (is_one, is_read) {
            (true, true) => "yes",
            (false, false) => "no",
            _ => "yes, but not of the app",
        }
        .to_string()
    });
}

/// The names that a program gets from the files, each with its line.
fn given(files: &[(&str, &str)]) -> String {
    let ends = ends(files);
    let sets = ends.sets.iter().filter(|s| s.kind == Kind::Deployment);
    let name = |s: &crate::setting_ends::form::Set| format!("{}:{}", s.name.as_str(), s.place.line);
    listed(sets.map(name).collect())
}

#[test]
fn values_of_a_service() {
    assert_rows(include_str!("cases/values_given.txt"), |row| {
        let row = row.replace("<NL>", "\n      ");
        let text = format!(
            "services:\n  shop:\n    build: .\n    environment:\n      {row}\n    init: true\n"
        );
        given(&[("package.json", "{}"), ("compose.yml", &text)])
    });
}

#[test]
fn values_of_an_image() {
    assert_rows(include_str!("cases/dockerfiles.txt"), |text| {
        given(&[("package.json", "{}"), ("Dockerfile", &written(text))])
    });
}

#[test]
fn values_of_fly() {
    assert_rows(include_str!("cases/fly_files.txt"), |text| {
        let docker = ("Dockerfile", "FROM node\nENV D=1");
        given(&[("package.json", "{}"), docker, ("fly.toml", &written(text))])
    });
}

/// The files of `row`, `path: text`, behind `files`.
fn beside<T>(files: &[(&str, &str)], row: &str, say: impl Fn(&[(&str, &str)]) -> T) -> T {
    let (path, text) = row.split_once(": ").expect("`path: text`");
    let text = written(text);
    say(&[files, &[(path, text.as_str())]].concat())
}

#[test]
fn programs_that_may_run_the_app() {
    let app = [
        ("package.json", "{}"),
        ("src/a.ts", "send(process.env.A);"),
        (
            "app/compose.yml",
            "services:\n  main:\n    build:\n      context: ..\n    environment:\n      A: 1\n",
        ),
    ];
    assert_rows(include_str!("cases/programs.txt"), |row| {
        beside(&app, row, |files| {
            match compared(files).agree {
                1 => "given",
                _ => "open",
            }
            .to_string()
        })
    });
}

#[test]
fn names_in_other_files() {
    assert_rows(include_str!("cases/other_files.txt"), |row| {
        let app = [("src/a.ts", "send(process.env.REDIS_URI);")];
        let words = beside(&app, row, |files| {
            let ends = ends(files);
            let is_in = |names: &std::collections::BTreeSet<_>| !names.is_empty();
            (is_in(&ends.elsewhere), is_in(&ends.used))
        });
        match words {
            (true, true) => "may set, used",
            (true, false) => "may set",
            (false, true) => "used",
            (false, false) => "-",
        }
        .to_string()
    });
}

#[test]
fn forms_that_are_not_read() {
    assert_rows(include_str!("cases/unread_forms.txt"), |row| {
        let hidden = beside(&[], row, |files| ends(files).not_read.len());
        ["-", "~"][hidden.min(1)].to_string()
    });
}

/// How many names end in which way, and what is said of single ones.
fn all_said(files: &[(&str, &str)]) -> String {
    let found = compared(files);
    let counts = [
        (found.agree, "agree"),
        (found.given, "given"),
        (found.not_needed, "not needed"),
        (found.not_stated, "not stated"),
        (found.other_names.len(), "other name"),
        (found.not_compared.len(), "open"),
    ];
    let counts = counts.iter().filter(|(count, _)| *count > 0);
    let counts: Vec<String> = counts.map(|(n, what)| format!("{n} {what}")).collect();
    let mut all = vec![counts.join(", ")];
    all.extend(lines(&found));
    let near = found.not_compared.iter().filter_map(|n| n.similar.as_ref());
    all.extend(near.map(|s| format!("similar: {} @ {}", s.name.as_str(), spot(&s.place))));
    let unused = found.set_and_not_used.iter();
    all.extend(unused.map(|s| format!("not used: {} @ {}", s.name.as_str(), spot(&s.place))));
    let hidden = found.not_read.iter();
    all.extend(hidden.map(|n| format!("not read: {}: {}", spot(&n.place), n.why.words())));
    all.join("\n")
}

#[test]
fn small_apps() {
    let text = include_str!("cases/comparison.txt");
    let text = text.replace("<CR>\n", "\r\n").replace("<BOM>", "\u{feff}");
    assert_apps(&text.replace("<LONG>", &"x".repeat(30_000)), all_said);
}

#[test]
fn names_that_a_tool_sets() {
    assert_apps(include_str!("cases/who_sets_it.txt"), all_said);
}
