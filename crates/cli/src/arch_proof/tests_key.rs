//! Reading a key and finding its places: every problem fails closed, naming the key or the case.

use std::path::Path;

use super::key::*;
use super::ProofError;

pub(super) const GOOD: &str = r#"
app = "acme-x"
twin = "acme-x-right"

[[rule]]
id = "ARCH-EXAMPLE-1"
story = 1664
severity = ["medium", "high"]

[[case]]
id = "saved-apart"
rule = "ARCH-EXAMPLE-1"
expect = "finding"
shape = "split over files"
note = "Two writes, no transaction."
places = [
  { file = "src/a.ts", marker = "await saveFirst(", span = 3 },
  { file = "src/b.ts", marker = "await saveSecond(" },
]
twin = [{ file = "src/a.ts", marker = "await saveBoth(" }]

[[case]]
id = "log-after-write"
rule = "ARCH-EXAMPLE-1"
expect = "no finding"
note = "The second write is only a log."
places = [{ file = "src/c.ts", marker = "await writeLog(" }]
"#;

/// Write `files` under `root/<app>/`.
pub(super) fn app(root: &Path, app: &str, files: &[(&str, &str)]) {
    for (rel, text) in files {
        let path = root.join(app).join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// The two apps `GOOD` describes.
pub(super) fn good_apps(root: &Path) {
    app(
        root,
        "acme-x",
        &[
            (
                "src/a.ts",
                "import x\n\nawait saveFirst(order)\nline4\nline5\nline6\n",
            ),
            ("src/b.ts", "one\nawait saveSecond(items)\n"),
            ("src/c.ts", "await save(a)\nawait writeLog(a)\n"),
        ],
    );
    app(
        root,
        "acme-x-right",
        &[("src/a.ts", "a\nb\nawait saveBoth(order, items)\n")],
    );
}

fn key_problem(text: &str) -> String {
    match parse_key(text, "k.toml") {
        Err(ProofError::Key { source, problem }) => {
            assert_eq!(source, "k.toml");
            problem
        }
        other => panic!("expected a key error, got {other:?}"),
    }
}

#[test]
fn a_good_key_reads_with_every_field() {
    let key = parse_key(GOOD, "k.toml").expect("reads");
    assert_eq!(key.app, "acme-x");
    assert_eq!(key.twin, "acme-x-right");
    assert_eq!(
        key.rules,
        vec![KeyRule {
            id: "ARCH-EXAMPLE-1".into(),
            story: 1664,
            severity: SeverityRange {
                min: Severity::Medium,
                max: Severity::High
            },
        }]
    );
    assert_eq!(key.cases.len(), 2);
    let planted = &key.cases[0];
    assert_eq!(planted.expect, Expect::Finding);
    assert_eq!(planted.places.len(), 2);
    assert_eq!(planted.places[0].span, 3);
    assert_eq!(planted.places[1].span, 1, "span defaults to one line");
    assert_eq!(planted.twin[0].marker, "await saveBoth(");
    assert_eq!(key.cases[1].expect, Expect::NoFinding);
    assert!(key.cases[1].twin.is_empty());
}

#[test]
fn a_key_that_is_not_toml_fails() {
    assert!(!key_problem("app = ").is_empty());
}

#[test]
fn an_unknown_field_fails_naming_it() {
    let text = GOOD.replace("note = \"Two writes", "notes = \"x\"\nnote = \"Two writes");
    assert!(
        key_problem(&text).contains("notes"),
        "{}",
        key_problem(&text)
    );
}

#[test]
fn a_case_naming_a_rule_the_key_does_not_list_fails() {
    let text = GOOD.replace(
        "rule = \"ARCH-EXAMPLE-1\"\nexpect = \"no finding\"",
        "rule = \"ARCH-OTHER-1\"\nexpect = \"no finding\"",
    );
    let problem = key_problem(&text);
    assert!(
        problem.contains("log-after-write") && problem.contains("ARCH-OTHER-1"),
        "{problem}"
    );
}

#[test]
fn two_cases_with_one_id_fail() {
    let text = GOOD.replace("id = \"log-after-write\"", "id = \"saved-apart\"");
    assert!(key_problem(&text).contains("saved-apart"));
}

#[test]
fn a_rule_listed_twice_fails() {
    let text = format!(
        "{GOOD}\n[[rule]]\nid = \"ARCH-EXAMPLE-1\"\nstory = 1\nseverity = [\"low\", \"low\"]\n"
    );
    assert!(key_problem(&text).contains("ARCH-EXAMPLE-1"));
}

#[test]
fn a_planted_case_with_no_twin_place_fails() {
    let text = GOOD.replace(
        "twin = [{ file = \"src/a.ts\", marker = \"await saveBoth(\" }]\n",
        "",
    );
    assert!(key_problem(&text).contains("saved-apart"));
}

#[test]
fn a_case_with_no_place_fails() {
    let text = GOOD.replace(
        "places = [{ file = \"src/c.ts\", marker = \"await writeLog(\" }]",
        "places = []",
    );
    assert!(key_problem(&text).contains("log-after-write"));
}

#[test]
fn an_unknown_expect_fails() {
    let text = GOOD.replace("expect = \"no finding\"", "expect = \"maybe\"");
    assert!(key_problem(&text).contains("maybe"));
}

#[test]
fn an_empty_marker_or_a_zero_span_fails() {
    let text = GOOD.replace("marker = \"await writeLog(\"", "marker = \"  \"");
    assert!(key_problem(&text).contains("log-after-write"));
    let text = GOOD.replace("span = 3", "span = 0");
    assert!(key_problem(&text).contains("saved-apart"));
}

#[test]
fn a_range_with_swapped_ends_or_an_unknown_word_fails() {
    let text = GOOD.replace("[\"medium\", \"high\"]", "[\"high\", \"medium\"]");
    assert!(key_problem(&text).contains("ARCH-EXAMPLE-1"));
    let text = GOOD.replace("[\"medium\", \"high\"]", "[\"medium\", \"severe\"]");
    assert!(key_problem(&text).contains("severe"));
    let text = GOOD.replace("[\"medium\", \"high\"]", "[\"medium\"]");
    assert!(key_problem(&text).contains("ARCH-EXAMPLE-1"));
}

#[test]
fn a_key_whose_twin_is_its_app_fails() {
    let text = GOOD.replace("twin = \"acme-x-right\"", "twin = \"acme-x\"");
    assert!(key_problem(&text).contains("acme-x"));
}

#[test]
fn severities_read_in_order_and_ranges_hold_their_ends() {
    assert_eq!(Severity::parse("HIGH"), Some(Severity::High));
    assert_eq!(Severity::parse(" low "), Some(Severity::Low));
    assert_eq!(Severity::parse("info"), None);
    assert!(Severity::Low < Severity::Medium && Severity::High < Severity::Critical);
    let range = SeverityRange {
        min: Severity::Medium,
        max: Severity::High,
    };
    assert!(range.holds("medium") && range.holds("High"));
    assert!(!range.holds("low") && !range.holds("critical") && !range.holds("info"));
    assert!(!range.holds(""));
}

#[test]
fn every_place_resolves_to_its_lines_in_the_app_and_the_twin() {
    let dir = tempfile::tempdir().unwrap();
    good_apps(dir.path());
    let key = parse_key(GOOD, "k.toml").unwrap();
    let resolved = resolve(&key, dir.path()).expect("resolves");
    let planted = &resolved.cases[0];
    assert_eq!(
        planted.places,
        vec![
            Lines {
                app: "acme-x".into(),
                file: "src/a.ts".into(),
                first: 3,
                last: 5
            },
            Lines {
                app: "acme-x".into(),
                file: "src/b.ts".into(),
                first: 2,
                last: 2
            },
        ]
    );
    assert_eq!(
        planted.twin,
        vec![Lines {
            app: "acme-x-right".into(),
            file: "src/a.ts".into(),
            first: 3,
            last: 3
        }]
    );
    assert_eq!(resolved.cases[1].places[0].first, 2);
}

fn place_problem(apps: impl Fn(&Path)) -> String {
    let dir = tempfile::tempdir().unwrap();
    apps(dir.path());
    let key = parse_key(GOOD, "k.toml").unwrap();
    match resolve(&key, dir.path()) {
        Err(ProofError::Place { case, problem }) => format!("{case}: {problem}"),
        other => panic!("expected a place error, got {other:?}"),
    }
}

#[test]
fn a_marker_that_is_not_in_its_file_fails_naming_the_case() {
    let problem = place_problem(|root| {
        good_apps(root);
        app(root, "acme-x", &[("src/b.ts", "one\ntwo\n")]);
    });
    assert!(problem.starts_with("saved-apart: "), "{problem}");
    assert!(problem.contains("src/b.ts"), "{problem}");
}

#[test]
fn a_marker_on_two_lines_fails_naming_the_case() {
    let problem = place_problem(|root| {
        good_apps(root);
        app(
            root,
            "acme-x",
            &[("src/c.ts", "await writeLog(a)\nawait writeLog(b)\n")],
        );
    });
    assert!(problem.starts_with("log-after-write: "), "{problem}");
}

#[test]
fn a_missing_file_or_app_fails_naming_the_case() {
    let problem = place_problem(|root| {
        good_apps(root);
        std::fs::remove_file(root.join("acme-x/src/c.ts")).unwrap();
    });
    assert!(problem.starts_with("log-after-write: "), "{problem}");
    let problem = place_problem(|root| {
        good_apps(root);
        std::fs::remove_dir_all(root.join("acme-x-right")).unwrap();
    });
    assert!(problem.starts_with("saved-apart: "), "{problem}");
}

#[test]
fn a_span_past_the_end_of_its_file_fails() {
    let problem = place_problem(|root| {
        good_apps(root);
        app(
            root,
            "acme-x",
            &[("src/a.ts", "x\ny\nawait saveFirst(order)\n")],
        );
    });
    assert!(problem.starts_with("saved-apart: "), "{problem}");
}

#[test]
fn a_place_outside_the_app_folder_fails() {
    let dir = tempfile::tempdir().unwrap();
    good_apps(dir.path());
    let text = GOOD.replace("file = \"src/c.ts\"", "file = \"../acme-x-right/src/a.ts\"");
    let key = parse_key(&text, "k.toml").unwrap();
    let err = resolve(&key, dir.path()).unwrap_err();
    assert!(err.to_string().contains("log-after-write"), "{err}");
}

#[test]
fn every_key_of_a_folder_loads_in_name_order() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join("apps");
    good_apps(&apps);
    app(&apps, "acme-y", &[("m.py", "await saveFirst(order)\n")]);
    app(
        &apps,
        "acme-y-right",
        &[("m.py", "await saveBoth(order)\n")],
    );
    let keys = dir.path().join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("b.toml"), GOOD).unwrap();
    let second = r#"
app = "acme-y"
twin = "acme-y-right"
[[rule]]
id = "ARCH-EXAMPLE-2"
story = 1667
severity = ["low", "medium"]
[[case]]
id = "y-case"
rule = "ARCH-EXAMPLE-2"
expect = "finding"
shape = "plain"
note = "n"
places = [{ file = "m.py", marker = "saveFirst" }]
twin = [{ file = "m.py", marker = "saveBoth" }]
"#;
    std::fs::write(keys.join("a.toml"), second).unwrap();
    std::fs::write(keys.join("notes.md"), "not a key").unwrap();
    let loaded = load_keys(&keys, &apps).expect("loads");
    let apps_loaded: Vec<_> = loaded.iter().map(|k| k.app.as_str()).collect();
    assert_eq!(apps_loaded, ["acme-y", "acme-x"]);
    let rules = rules_of(&loaded);
    assert_eq!(
        rules.keys().map(String::as_str).collect::<Vec<_>>(),
        ["ARCH-EXAMPLE-1", "ARCH-EXAMPLE-2"]
    );
    assert!(clashes(&loaded).is_empty());
}

#[test]
fn a_bad_key_in_a_folder_fails_the_load_naming_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let apps = dir.path().join("apps");
    good_apps(&apps);
    let keys = dir.path().join("keys");
    std::fs::create_dir_all(&keys).unwrap();
    std::fs::write(keys.join("broken.toml"), "app = 3").unwrap();
    let err = load_keys(&keys, &apps).unwrap_err();
    assert!(err.to_string().contains("broken.toml"), "{err}");
}

#[test]
fn a_case_id_or_a_rule_reused_across_keys_is_a_clash() {
    let dir = tempfile::tempdir().unwrap();
    good_apps(dir.path());
    let key = resolve(&parse_key(GOOD, "k.toml").unwrap(), dir.path()).unwrap();
    let mut other = key.clone();
    other.app = "acme-z".into();
    other.twin = "acme-z-right".into();
    other.rules[0].story = 9;
    let found = clashes(&[key, other]);
    assert!(found.contains("saved-apart"), "{found:?}");
    assert!(found.contains("ARCH-EXAMPLE-1"), "{found:?}");
}

#[test]
fn the_same_rule_in_two_keys_with_one_story_and_range_is_no_clash() {
    let dir = tempfile::tempdir().unwrap();
    good_apps(dir.path());
    let key = resolve(&parse_key(GOOD, "k.toml").unwrap(), dir.path()).unwrap();
    let mut other = key.clone();
    other.app = "acme-z".into();
    // Its own twin: two keys naming one repository clash, which is not what this test is about.
    other.twin = "acme-z-right".into();
    for case in &mut other.cases {
        case.id = format!("z-{}", case.id);
    }
    assert!(clashes(&[key, other]).is_empty());
}

#[test]
fn a_planted_case_says_its_shape_and_may_give_its_severity_and_area() {
    let key = parse_key(GOOD, "k.toml").unwrap();
    assert!(!key.sealed, "a key is open unless it says sealed");
    let planted = &key.cases[0];
    assert_eq!(planted.shape, Some(Shape::SplitOverFiles));
    assert_eq!((planted.severity, planted.area), (None, None));
    let text = GOOD.replace(
        "shape = \"split over files\"",
        "shape = \"behind a helper\"\nseverity = \"medium\"\narea = \"payments\"",
    );
    let planted = parse_key(&text, "k.toml").unwrap().cases.remove(0);
    assert_eq!(planted.shape, Some(Shape::BehindAHelper));
    assert_eq!(planted.severity, Some(Severity::Medium));
    assert_eq!(planted.area, Some(Area::Payments));
    let sealed = parse_key(&format!("set = \"sealed\"\n{GOOD}"), "k.toml").unwrap();
    assert!(sealed.sealed);
}

#[test]
fn every_shape_and_area_has_its_word() {
    for shape in Shape::ALL {
        assert_eq!(Shape::parse(shape.word()), Some(shape));
    }
    assert_eq!(Shape::ALL.len(), 6);
    for area in Area::ALL {
        assert_eq!(Area::parse(area.word()), Some(area));
    }
    assert_eq!(Area::ALL.len(), 3);
}

#[test]
fn a_planted_case_without_a_shape_or_with_an_unknown_one_fails() {
    let none = GOOD.replace("shape = \"split over files\"\n", "");
    let problem = key_problem(&none);
    assert!(
        problem.contains("saved-apart") && problem.contains("shape"),
        "{problem}"
    );
    let unknown = GOOD.replace("split over files", "sideways");
    let problem = key_problem(&unknown);
    assert!(problem.contains("sideways"), "{problem}");
}

#[test]
fn a_case_severity_outside_its_rule_or_an_unknown_area_or_set_fails() {
    let low = GOOD.replace(
        "shape = \"split over files\"",
        "shape = \"plain\"\nseverity = \"low\"",
    );
    let problem = key_problem(&low);
    assert!(
        problem.contains("saved-apart") && problem.contains("low"),
        "{problem}"
    );
    let area = GOOD.replace(
        "shape = \"split over files\"",
        "shape = \"plain\"\narea = \"billing\"",
    );
    assert!(key_problem(&area).contains("billing"));
    let set = format!("set = \"secret\"\n{GOOD}");
    assert!(key_problem(&set).contains("secret"));
}

#[test]
fn a_trap_has_no_shape_severity_or_area() {
    let text = GOOD.replace(
        "expect = \"no finding\"",
        "expect = \"no finding\"\nshape = \"plain\"",
    );
    let problem = key_problem(&text);
    assert!(problem.contains("log-after-write"), "{problem}");
}

#[test]
fn a_place_in_another_script_resolves_to_its_lines() {
    let dir = tempfile::tempdir().unwrap();
    let file = "src/zahlung/übersicht.ts";
    app(
        dir.path(),
        "acme-x",
        &[(file, "const a = 1\nawait prüfeKarte(注文)\n")],
    );
    app(
        dir.path(),
        "acme-x-right",
        &[(file, "await prüfeKarteEinmal(注文)\n")],
    );
    let text = format!(
        r#"
app = "acme-x"
twin = "acme-x-right"
[[rule]]
id = "ARCH-EXAMPLE-1"
story = 1664
severity = ["medium", "high"]
[[case]]
id = "geprüft"
rule = "ARCH-EXAMPLE-1"
expect = "finding"
shape = "plain"
note = "n"
places = [{{ file = "{file}", marker = "await prüfeKarte(注文)" }}]
twin = [{{ file = "{file}", marker = "prüfeKarteEinmal" }}]
"#
    );
    let key = resolve(&parse_key(&text, "k.toml").unwrap(), dir.path()).expect("resolves");
    assert_eq!(key.cases[0].places[0].file, file);
    assert_eq!(
        (key.cases[0].places[0].first, key.cases[0].places[0].last),
        (2, 2)
    );
}

#[test]
fn a_very_long_line_and_a_very_long_marker_resolve() {
    let dir = tempfile::tempdir().unwrap();
    let marker = format!("await save({})", "x".repeat(20_000));
    let line = format!("{marker}{}", "y".repeat(80_000));
    app(
        dir.path(),
        "acme-x",
        &[("src/a.ts", &format!("one\n{line}\n"))],
    );
    app(
        dir.path(),
        "acme-x-right",
        &[("src/a.ts", "await saveBoth()\n")],
    );
    let text = GOOD
        .replace("await saveFirst(", &marker)
        .replace(
            "  { file = \"src/b.ts\", marker = \"await saveSecond(\" },\n",
            "",
        )
        .replace(", span = 3", "");
    let mut key = parse_key(&text, "k.toml").unwrap();
    key.cases.truncate(1);
    let key = resolve(&key, dir.path()).expect("resolves");
    assert_eq!(key.cases[0].places[0].first, 2);
}

#[test]
fn a_damaged_app_file_fails_naming_the_case() {
    let dir = tempfile::tempdir().unwrap();
    good_apps(dir.path());
    // Bytes that are not text where a place is read.
    std::fs::write(dir.path().join("acme-x/src/a.ts"), [0xff, 0xfe, 0x00, 0xc3]).unwrap();
    let err = resolve(&parse_key(GOOD, "k.toml").unwrap(), dir.path()).unwrap_err();
    assert!(err.to_string().contains("saved-apart"), "{err}");
}

#[test]
fn a_case_key_may_leave_out_story_and_severity_and_an_app_key_may_not() {
    let short = GOOD.replace("story = 1664\nseverity = [\"medium\", \"high\"]\n", "");
    assert_ne!(short, GOOD);
    let key = parse_case_key(&short, "a case").expect("it reads");
    assert_eq!(key.rules.len(), 1);
    assert_eq!(key.cases.len(), 2);
    assert!(parse_key(&short, "an app").is_err());
    // What is given is checked as before.
    assert!(parse_case_key(&short.replace("\"src/a.ts\"", "\"\""), "a case").is_err());
}

#[test]
fn a_planted_case_of_one_rule_may_say_why_its_sides_differ_so_much() {
    let line = "changed_on_purpose = \"the whole form is written anew\"";
    let planted = GOOD.replacen("shape = \"", &format!("{line}\nshape = \""), 1);
    let key = parse_case_key(&planted, "a case").expect("it reads");
    let whys: Vec<_> = key.cases.iter().map(|c| &c.changed_on_purpose).collect();
    assert!(whys.contains(&&Some("the whole form is written anew".to_string())));
    assert!(whys.contains(&&None), "the look-alike says nothing");
    // Not in the key of an app, not without a reason, and not on a look-alike.
    assert!(parse_key(&planted, "an app").is_err());
    let empty = planted.replace("the whole form is written anew", " ");
    assert!(parse_case_key(&empty, "a case").is_err());
    let trap = GOOD.replace(
        "expect = \"no finding\"",
        &format!("expect = \"no finding\"\n{line}"),
    );
    assert!(parse_case_key(&trap, "a case").is_err());
}

#[test]
fn a_planted_case_of_one_rule_may_say_which_severity_is_right() {
    let with = |lines: &str| GOOD.replacen("shape = \"", &format!("{lines}\nshape = \""), 1);
    let read = |lines: &str| parse_case_key(&with(lines), "a case");
    let accepted = |lines: &str| {
        let key = read(lines).expect("it reads");
        let of = key.cases.iter().find(|c| c.expect == Expect::Finding);
        of.expect("a planted case").accepted
    };
    assert!(!accepted("").is_stated(), "both may be left out");
    let low = accepted("lowest_severity = \"high\"");
    assert_eq!((low.lowest, low.highest), (Some(Severity::High), None));
    assert_eq!(low.words(), "at least high");
    let high = accepted("highest_severity = \"medium\"");
    assert_eq!((high.lowest, high.highest), (None, Some(Severity::Medium)));
    assert_eq!(high.words(), "at most medium");
    let one = accepted("lowest_severity = \"high\"\nhighest_severity = \"high\"");
    assert_eq!(one.words(), "high");
    let two = accepted("lowest_severity = \"medium\"\nhighest_severity = \"high\"");
    assert_eq!(two.words(), "medium to high");

    let refused = |lines: &str| read(lines).expect_err("refused").to_string();
    let said = refused("lowest_severity = \"high\"\nhighest_severity = \"low\"");
    assert!(
        said.contains("lowest severity is above its highest"),
        "{said}"
    );
    let said = refused("lowest_severity = \"info\"");
    assert!(said.contains("info is not a severity"), "{said}");
    // The key of an app has its rule's range and does not take these.
    let said = parse_key(&with("lowest_severity = \"high\""), "an app").expect_err("refused");
    assert!(
        said.to_string().contains("only in the case of one rule"),
        "{said}"
    );
    // A correct look-alike is not rated.
    let trap = GOOD.replace(
        "expect = \"no finding\"",
        "expect = \"no finding\"\nlowest_severity = \"high\"",
    );
    assert_ne!(trap, GOOD);
    assert!(parse_case_key(&trap, "a case").is_err());
}
