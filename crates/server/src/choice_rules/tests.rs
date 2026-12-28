//! #1706: the text of a choice rule in front of a model, for each kind of rule and each path, and
//! the gate over the whole rule library.

use super::*;
use camerata_rules::{RuleOption, RuleSet};

fn option(id: &str, directive: &str, violates: bool) -> RuleOption {
    RuleOption {
        id: id.into(),
        label: format!("label of {id}"),
        directive: directive.into(),
        why: "w".into(),
        remediation: None,
        finding_headline: None,
        finding_detail: None,
        escalation: None,
        effort: None,
        violates,
    }
}

fn rule(kind: Option<RuleKind>, last_is_fault: bool) -> Rule {
    let mut r = camerata_rules::bare_rule("ACME-IMAGES-1", "ui");
    r.options = vec![
        option("one-component", "Raw images are forbidden.", false),
        option("primitive", "Use the framework's image.", false),
        option("hotlink", "Hotlink the image.", last_is_fault),
    ];
    r.title = "Images render through one component".into();
    r.default_option = Some("one-component".into());
    r.kind = kind;
    r
}

const DEFAULT: &str = "Raw images are forbidden.";

async fn library() -> RuleSet {
    let (set, errs) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errs.is_empty(), "{errs:?}");
    assert!(set.iter().count() > 400, "the whole library is walked");
    set
}

fn library_pairs(set: &RuleSet) -> Vec<(String, String)> {
    set.iter()
        .map(|r| {
            (
                r.id_str().to_string(),
                crate::onboard::selection::library_default_directive(r),
            )
        })
        .collect()
}

#[test]
fn a_decision_rule_is_sent_with_every_accepted_way() {
    let text = text_for_model(Some(&rule(Some(RuleKind::Decision), false)), DEFAULT);
    assert!(text.starts_with(CHOICE_SENTENCE), "{text}");
    for line in [
        "* `one-component` (accepted): Raw images are forbidden.",
        "* `primitive` (accepted): Use the framework's image.",
        "* `hotlink` (accepted): Hotlink the image.",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(!text.contains("ALWAYS WRONG"), "{text}");
}

#[test]
fn a_decision_with_floor_rule_names_the_way_that_is_always_wrong() {
    let r = rule(Some(RuleKind::DecisionWithFloor), true);
    let text = text_for_model(Some(&r), "ACME images");
    assert!(
        text.contains("* `hotlink` (ALWAYS WRONG): Hotlink the image."),
        "{text}"
    );
    assert!(text.contains("* `primitive` (accepted)"), "{text}");
    assert!(
        text.contains("and every use of a way marked ALWAYS WRONG."),
        "{text}"
    );
}

#[test]
fn the_other_kinds_and_an_unknown_rule_keep_their_directive_as_it_is() {
    for kind in [
        None,
        Some(RuleKind::Defect),
        Some(RuleKind::DefaultWithExceptions),
    ] {
        assert_eq!(text_for_model(Some(&rule(kind, true)), DEFAULT), DEFAULT);
    }
    assert_eq!(text_for_model(None, DEFAULT), DEFAULT);
    let mut single = rule(Some(RuleKind::Decision), false);
    single.options.truncate(1);
    assert_eq!(text_for_model(Some(&single), DEFAULT), DEFAULT);
}

#[test]
fn the_projects_own_way_wins_and_a_fault_or_the_default_is_never_its_way() {
    let r = rule(Some(RuleKind::DecisionWithFloor), true);
    let text = text_for_model(Some(&r), "Use the framework's image.");
    assert!(
        text.contains("this project uses the way `primitive`"),
        "{text}"
    );
    assert!(
        text.contains("* `primitive` (this project's way)"),
        "{text}"
    );
    assert!(!text.contains(CHOICE_SENTENCE), "{text}");
    assert!(text.contains(HARM_SENTENCE), "{text}");
    assert!(
        text.contains("needs one of the ways and uses none"),
        "{text}"
    );
    let c = Choice::of(&r).unwrap();
    for directive in [DEFAULT, "Hotlink the image.", "", "Another text"] {
        assert_eq!(c.picked(directive), None, "{directive}");
    }
}

/// A rule that only notes asks for no report on any path, also when the project picked a way.
#[test]
fn a_note_only_rule_asks_for_no_report() {
    let mut r = rule(Some(RuleKind::Decision), false);
    r.note_only = true;
    for directive in [DEFAULT, "Use the framework's image."] {
        let text = text_for_model(Some(&r), directive);
        assert!(text.contains(NOTE_ONLY_SENTENCE), "{text}");
        assert!(text.contains(HARM_SENTENCE), "{text}");
        assert!(!text.contains(REPORT_SENTENCE), "{text}");
        assert!(!text.contains("Report code that departs"), "{text}");
        assert!(text.contains("* `primitive` ("), "{text}");
    }
    let short = Choice::of(&r).unwrap().short_text("How images are drawn.");
    assert!(
        short.contains("nothing is a fault under this rule"),
        "{short}"
    );
    assert!(!short.contains("using none is not"), "{short}");
    let chat = crate::chat_finding::rule_section(r.id_str(), Some(&r));
    assert!(chat.contains("The rule reports nothing"), "{chat}");
}

/// The text that was sent before the fix, against the real rule: the default way alone, with no
/// word on the other ways.
#[tokio::test]
async fn ui_image_component_is_sent_with_all_its_ways_on_every_path() {
    let set = library().await;
    let r = set.get_by_id("UI-IMAGE-COMPONENT-1").unwrap();
    let directive = crate::onboard::selection::library_default_directive(r);
    assert!(directive.contains("through one component"), "{directive}");
    assert!(r.options.len() > 2);
    for other in &r.options[1..] {
        assert!(!directive.contains(other.directive.trim()), "{}", other.id);
    }
    let pairs = vec![(r.id_str().to_string(), directive)];
    let rules = crate::scan_routing::audit_rules(&pairs, Some(&set));
    let files = vec![("src/a.tsx".to_string(), "<img />\n".to_string())];
    let list = crate::ai_audit::agent_finder::checklist::build(&rules, &set, &files, false);
    let index = list.clone().with_rule_index(true).rule_files();
    let paths = [
        ("the agent finder's checklist", list.render()),
        ("the rule index's file", index[0].1.clone()),
        (
            "the rule by rule finder, the detail step and the second reader",
            crate::scan_routing::rule_pairs(&rules)[0].1.clone(),
        ),
        (
            "the group review",
            texts_for_model([(pairs[0].0.as_str(), pairs[0].1.as_str())], Some(&set))[0]
                .1
                .clone(),
        ),
    ];
    for (path, text) in paths {
        assert!(text.contains(CHOICE_SENTENCE), "{path}: {text}");
        for o in &r.options {
            assert!(text.contains(o.directive.trim()), "{path}, {}", o.id);
        }
    }
}

/// The gate: no choice rule of the library reaches a model without every way it accepts, on any
/// path, and none is left out of the step that checks the answers.
#[tokio::test]
async fn every_choice_rule_of_the_library_is_sent_with_all_its_ways() {
    let set = library().await;
    let pairs = library_pairs(&set);
    let rules = crate::scan_routing::audit_rules(&pairs, Some(&set));
    // Every language, so that no rule is left out for want of a file.
    let files: Vec<(String, String)> = [
        "a.rs",
        "a.ts",
        "a.tsx",
        "a.js",
        "a.py",
        "a.go",
        "A.java",
        "A.cs",
        "a.rb",
        "a.sql",
        "a.yml",
        "a.vue",
        "firestore.rules",
        "a.dart",
        "a.toml",
    ]
    .iter()
    .map(|p| ((*p).to_string(), "x\n".to_string()))
    .collect();
    let list = crate::ai_audit::agent_finder::checklist::build(&rules, &set, &files, false);
    let chunk: std::collections::HashMap<String, String> = crate::scan_routing::rule_pairs(&rules)
        .into_iter()
        .collect();
    let group: std::collections::HashMap<String, String> = texts_for_model(
        pairs.iter().map(|(i, d)| (i.as_str(), d.as_str())),
        Some(&set),
    )
    .into_iter()
    .collect();
    let checked: std::collections::HashSet<String> = crate::onboard::build_rule_alternatives(
        &set,
        pairs.iter().map(|(i, _)| i.as_str()),
        &std::collections::HashMap::new(),
    )
    .into_iter()
    .map(|a| a.rule_id)
    .collect();
    let mut walked = 0usize;
    let mut bad: Vec<String> = Vec::new();
    for r in set.iter().filter(|r| is_choice_kind(r.kind())) {
        walked += 1;
        let id = r.id_str();
        if r.options.len() < 2 {
            bad.push(format!("{id}: a choice with fewer than two ways"));
        }
        let mut texts = vec![("rule by rule", &chunk[id]), ("group review", &group[id])];
        match list.rules.iter().find(|l| l.id == id) {
            Some(l) => texts.push(("checklist", &l.directive)),
            None => bad.push(format!("{id}: not on the checklist of any file")),
        }
        for (path, text) in texts {
            // The harm stays reportable in every text, and the place that uses no way does unless
            // the rule only notes.
            let (asked, not_asked) = if r.note_only {
                (NOTE_ONLY_SENTENCE, REPORT_SENTENCE)
            } else {
                (REPORT_SENTENCE, NOTE_ONLY_SENTENCE)
            };
            for sentence in [CHOICE_SENTENCE, HARM_SENTENCE, asked] {
                if !text.contains(sentence) {
                    bad.push(format!("{id}, {path}: a sentence is missing: {sentence}"));
                }
            }
            if text.contains(not_asked) {
                bad.push(format!("{id}, {path}: it must not say: {not_asked}"));
            }
            for o in &r.options {
                let mark = mark_of(id, &o.id, o.violates);
                if !text.contains(&format!("* `{}` ({mark}): ", o.id)) {
                    bad.push(format!("{id}, {path}: the way {} is missing", o.id));
                }
            }
        }
        // A rule with a gate of its own is answered by that gate. It may stay out of the check of
        // the answers only while all its other ways are faults, so that no accepted way of it can
        // be called wrong.
        let accepted = Choice::of(r).map_or(0, |c| c.ways.iter().filter(|w| !w.fault).count());
        if !checked.contains(id) && accepted > 1 {
            bad.push(format!("{id}: an answer on it is not checked"));
        }
    }
    assert!(walked > 100, "the library holds {walked} choice rules");
    assert!(bad.is_empty(), "{} gaps:\n{}", bad.len(), bad.join("\n"));
}

/// Told that every way is right, a reviewer would pass over a committed secret. Each entry goes
/// once the library corrects the rule.
#[tokio::test]
async fn each_unmarked_unsafe_option_is_still_needed_and_sent_as_always_wrong() {
    let set = library().await;
    for (id, option) in UNMARKED_UNSAFE {
        let r = set
            .get_by_id(id)
            .unwrap_or_else(|| panic!("{id} left the library: remove its entry"));
        assert!(is_choice(r), "{id} is no choice any more: remove its entry");
        let o = r
            .options
            .iter()
            .find(|o| o.id == *option)
            .unwrap_or_else(|| panic!("{id} has no option {option}: remove the entry"));
        assert!(!o.violates, "{id} {option} is marked: remove the entry");
        let text = text_for_model(
            Some(r),
            &crate::onboard::selection::library_default_directive(r),
        );
        assert!(
            text.contains(&format!("* `{option}` (ALWAYS WRONG): ")),
            "{text}"
        );
    }
}

/// The ways with a limit are never called right, on any path, and never always wrong either.
#[tokio::test]
async fn a_way_with_a_limit_is_sent_with_its_limit_and_never_as_accepted() {
    let set = library().await;
    for (id, option, limit) in NEVER_CALLED_RIGHT {
        let r = set
            .get_by_id(id)
            .unwrap_or_else(|| panic!("{id} left the library: remove its entry"));
        assert!(is_choice(r), "{id} is no choice any more: remove its entry");
        let o = r
            .options
            .iter()
            .find(|o| o.id == *option)
            .unwrap_or_else(|| panic!("{id} has no option {option}: remove the entry"));
        assert!(!o.violates, "{id} {option} is marked: remove the entry");
        assert!(!is_accepted(id, option, false) && !is_fault(id, option, false));
        let line = format!("* `{option}` ({limit}): ");
        for directive in [
            crate::onboard::selection::library_default_directive(r),
            "another".to_string(),
        ] {
            let text = text_for_model(Some(r), &directive);
            assert!(text.contains(&line), "{text}");
        }
        let own = text_for_model(Some(r), &o.directive);
        assert!(
            own.contains(&format!("(this project's way; {limit})")),
            "{own}"
        );
        let chat = crate::chat_finding::rule_section(id, Some(r));
        assert!(chat.contains(&format!("({limit})")), "{chat}");
    }
    assert!(set.get_by_id("SQL-TIMESTAMPTZ-1").is_some());
}

/// How much longer a choice rule's text got, for the price estimate: under 320 tokens for each of
/// the rules that are on by default (four characters counted as one token).
#[tokio::test]
async fn the_longer_text_of_a_choice_rule_stays_within_its_measure() {
    let set = library().await;
    let (mut rules, mut more) = (0usize, 0usize);
    for r in set
        .iter()
        .filter(|r| is_choice(r) && !r.opt_in_only && r.is_inspectable())
    {
        let directive = crate::onboard::selection::library_default_directive(r);
        rules += 1;
        more += text_for_model(Some(r), &directive).chars().count() - directive.chars().count();
    }
    let each = more / 4 / rules;
    println!("{rules} choice rules, {each} more tokens for each");
    assert!(rules > 50 && each < 320, "{rules} rules, {each} tokens");
}

/// A way picked for this inspection reaches the server only as the rule's directive.
#[test]
fn a_way_picked_for_this_inspection_is_read_back_from_the_directive() {
    let mut set = RuleSet::default();
    set.push(rule(Some(RuleKind::Decision), false));
    let id = "ACME-IMAGES-1";
    let read = |saved: Option<&str>, directive: &str| {
        let saved = saved
            .map(|s| (id.to_string(), s.to_string()))
            .into_iter()
            .collect();
        chosen_with_picks(&saved, [(id, directive)], &set)
            .get(id)
            .cloned()
    };
    let pick = "Use the framework's image.";
    assert_eq!(read(None, pick).as_deref(), Some("primitive"));
    assert_eq!(read(Some("hotlink"), pick).as_deref(), Some("primitive"));
    // The rule ran with its default, whatever was saved: a saved way sends its own text.
    assert_eq!(read(Some("hotlink"), DEFAULT), None);
    assert_eq!(read(Some("primitive"), DEFAULT), None);
    // Text of no option says nothing about the choice.
    let own = "Our own wording.";
    assert_eq!(read(Some("primitive"), own).as_deref(), Some("primitive"));
    assert_eq!(read(None, DEFAULT), None);
}

#[test]
fn the_short_text_keeps_its_meaning_when_a_list_cuts_it() {
    let c = Choice::of(&rule(Some(RuleKind::DecisionWithFloor), true)).unwrap();
    // The judge's list cuts each rule at 240 characters.
    let text = c.short_text(&"How images are drawn. ".repeat(40));
    let first: String = text.chars().take(240).collect();
    assert!(first.starts_with("How images are drawn."), "{first}");
    assert!(
        first.contains("each accepted way is right, using none is not"),
        "{first}"
    );
    assert!(first.contains("Always wrong: label of hotlink."), "{first}");
    assert!(c.short_text("").starts_with("A choice: "));
    assert!(text.ends_with("Ways: label of one-component; label of primitive"));
}

#[test]
fn the_chat_is_told_that_the_rule_is_a_choice_and_which_way_is_wrong() {
    let text = crate::chat_finding::rule_section(
        "ACME-IMAGES-1",
        Some(&rule(Some(RuleKind::DecisionWithFloor), true)),
    );
    assert!(text.contains(CHOICE_SENTENCE), "{text}");
    assert!(text.contains(HARM_SENTENCE), "{text}");
    assert!(text.contains("label of primitive (accepted): "), "{text}");
    assert!(text.contains("label of hotlink (always wrong): "), "{text}");
    let other = crate::chat_finding::rule_section(
        "ACME-IMAGES-1",
        Some(&rule(Some(RuleKind::DefaultWithExceptions), false)),
    );
    assert!(!other.contains(CHOICE_SENTENCE), "{other}");
    assert!(!other.contains("(accepted)"), "{other}");
}

#[test]
fn the_judge_that_fits_invented_findings_is_told_that_the_rule_is_a_choice() {
    let mut set = RuleSet::default();
    set.push(rule(Some(RuleKind::Decision), false));
    let mut row = crate::onboard::Finding {
        repo: "acme/app".into(),
        path: "src/a.tsx".into(),
        line: 3,
        rule_id: "AI-RAW-IMAGES-USED".into(),
        severity: "low".into(),
        detail: "Images are drawn with the framework's image.".into(),
        ..crate::onboard::Finding::default()
    };
    row.snippet = "<Image />".into();
    let mut block = crate::rule_fit::RuleFitBlock::default();
    let items = crate::rule_fit::settle_by_engine(&[row], &mut block, Some(&set), &[], None);
    assert_eq!(items.len(), 1, "{block:?}");
    assert!(
        items[0].rules[0]
            .summary
            .contains("A choice: each accepted way is right"),
        "{items:?}"
    );
    // The check of a proposed rule reads every way, in full.
    assert!(
        items[0].rules[0].text.starts_with(CHOICE_SENTENCE),
        "{items:?}"
    );
}

/// Whether a rule's text names a fault beside its accepted ways is read from the text alone.
#[test]
fn a_text_that_names_a_fault_is_told_from_one_that_only_says_what_is_right() {
    let with = |directive: &str| {
        let mut r = rule(Some(RuleKind::Decision), false);
        r.options[1].directive = directive.into();
        r
    };
    for names in [
        "Worth a low or medium note is only a large page that is bundled.",
        "At most a remark is due where a hint plainly contradicts the\ncode.",
        "The fault is a query that is written twice. It is low.",
        "One thing is a fault in every style: a call inside a template.",
        "Report a failed load that looks like an empty list. Both are low.",
        "Which of these ways it takes is a choice. Report a mix as low, once for the API.",
        "The pull requests aren't checked. The gap is low. These are correct: a nightly run.",
    ] {
        assert!(names_a_fault(&with(names)), "{names}");
    }
    for right in [
        "These are correct and not a fault: a single request.",
        "This is a habit, and code in the other style isn't a fault.",
        "Components make their own requests. This is no fault.",
        "When the code doesn't show it, the answer is \"not determined\" and no fault is asserted.",
        "The cost and the risk of both are lower with one request.",
        "Keep the number of requests in a mix as low as you can.",
        "The gap is lower than it was, and the gap is low-lying ground.",
    ] {
        assert!(!names_a_fault(&with(right)), "{right}");
    }
    // A way that is always wrong is a fault as a whole, and other kinds describe no choice.
    let mut floor = rule(Some(RuleKind::DecisionWithFloor), true);
    floor.options[2].directive = "The fault is a hotlink.".into();
    assert!(!names_a_fault(&floor));
    let mut defect = with("The fault is a query that is written twice.");
    defect.kind = Some(RuleKind::Defect);
    assert!(!names_a_fault(&defect));
}

/// The library's own texts: three rules whose faults were seen without their rule, and one that
/// names none since it only notes the app's way.
#[tokio::test]
async fn the_library_texts_that_name_a_fault_are_recognized() {
    let set = library().await;
    let names = |id: &str| names_a_fault(set.get_by_id(id).unwrap_or_else(|| panic!("{id}")));
    for id in [
        "JAVASCRIPT-ANGULAR-LAZY-LOADING-ROUTES-1",
        "JAVASCRIPT-ANGULAR-TYPED-HTTPCLIENT-1",
        "PYTHON-TYPE-HINTS-1",
    ] {
        assert!(names(id), "{id}");
    }
    // Each of these wordings stands in the text of one rule, and there it rates that rule's fault.
    for (words, id) in [
        ("both are low.", "UI-QUERY-LIBRARY-1"),
        ("report a mix as low", "ARCH-API-VERSIONING-1"),
        ("the gap is low.", "CICD-SEMGREP-SECURITY-SCAN-1"),
    ] {
        let holds = |r: &&Rule| {
            is_choice(r)
                && r.options.iter().any(|o| {
                    let text: Vec<&str> = o.directive.split_whitespace().collect();
                    text.join(" ").to_lowercase().contains(words)
                })
        };
        let found: Vec<&str> = set.iter().filter(holds).map(|r| r.id_str()).collect();
        assert_eq!(found, [id], "{words}");
        assert!(names(id), "{id}");
    }
    assert!(!names("ARCH-MONOLITH-FIRST-1"));
    let choices = set.iter().filter(|r| is_choice(r)).count();
    let naming = set.iter().filter(|r| names_a_fault(r)).count();
    assert!(naming > 0 && naming < choices, "{naming} of {choices}");
}
