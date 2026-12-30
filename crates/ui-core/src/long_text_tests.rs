use super::*;

/// Every text of the rule library a screen shows: (rule id, field, text).
fn library() -> Vec<(String, &'static str, String)> {
    let mut out = Vec::new();
    let mut open = vec![std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../rules/principles"
    ))];
    while let Some(dir) = open.pop() {
        for entry in std::fs::read_dir(&dir).expect("the rule library") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                open.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "toml") {
                continue;
            }
            let rule: toml::Table = std::fs::read_to_string(&path)
                .expect("a rule file")
                .parse()
                .expect("a rule");
            let id = rule
                .get("id")
                .and_then(toml::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let mut add = |field, value: Option<&toml::Value>| {
                if let Some(text) = value.and_then(toml::Value::as_str) {
                    out.push((id.clone(), field, text.to_string()));
                }
            };
            add("qualifies", rule.get("qualifies"));
            add("why", rule.get("decision").and_then(|d| d.get("why")));
            for option in rule
                .get("option")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten()
            {
                for field in ["directive", "remediation", "why"] {
                    add(field, option.get(field));
                }
            }
        }
    }
    assert!(out.len() > 2000, "{} texts read", out.len());
    out
}

fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn joined(paragraphs: &[Paragraph]) -> String {
    paragraphs
        .iter()
        .flat_map(|p| std::iter::once(&p.text).chain(&p.items))
        .cloned()
        .collect::<Vec<_>>()
        .join(" ")
}

fn whole(folded: &Folded) -> String {
    let glue = match folded.joint {
        Joint::Nothing => "",
        Joint::Sentence | Joint::Line | Joint::Space => " ",
    };
    format!("{}{glue}{}", folded.lead, joined(&folded.rest))
}

fn longest(field: &str) -> String {
    library()
        .into_iter()
        .filter(|(_, f, _)| *f == field)
        .map(|(_, _, text)| text)
        .max_by_key(|text| words_in(text))
        .expect("a text")
}

#[test]
fn no_word_of_any_rule_text_is_lost_changed_or_moved() {
    for (id, field, text) in library() {
        assert_eq!(
            squeezed(&joined(&paragraphs(&text))),
            squeezed(&text),
            "{id} {field}"
        );
        if let Some(folded) = folded(&text) {
            assert_eq!(squeezed(&whole(&folded)), squeezed(&text), "{id} {field}");
        }
    }
}

#[test]
fn no_rule_text_is_a_wall_open_or_closed() {
    for (id, field, text) in library() {
        match folded(&text) {
            None => assert!(
                words_in(&text) <= SHORT_WORDS + REST_WORDS
                    || words_in(&text) <= LEAD_WORDS + REST_WORDS,
                "{id} {field}: {} words shown whole",
                words_in(&text)
            ),
            Some(folded) => {
                assert!(
                    words_in(&folded.lead) <= LEAD_WORDS,
                    "{id} {field}: the lead has {} words",
                    words_in(&folded.lead)
                );
                assert_eq!(folded.words, Some(words_in(&text)), "{id} {field}");
            }
        }
    }
    // The text of the picture that asked for this: more than a thousand words in one paragraph.
    let text = longest("directive");
    let parts = paragraphs(&text);
    assert!(words_in(&text) > 1000);
    assert!(parts.len() >= 10, "{} paragraphs", parts.len());
    let most = parts
        .iter()
        .flat_map(|p| std::iter::once(&p.text).chain(&p.items))
        .max_by_key(|part| words_in(part))
        .expect("a part");
    assert!(words_in(most) <= 200, "{} words: {most}", words_in(most));
}

#[test]
fn a_rule_text_is_taken_apart_at_its_own_markers() {
    let text = "Card details go to the provider and the server gets a token. The fault is a card \
        number that the server stores. It is the same fault in a log. Storing it is worse. It is \
        critical when it is stored. It is high when it is passed on. These are correct and not a \
        fault: the hosted fields of the provider (Elements; Drop-in); a form in the browser that \
        hands the card to the script of the provider and never to the server of the app; the last \
        four digits; `a; b` in a test; numbers that the provider publishes for tests, in seeds and \
        in documentation. A missing signature belongs to ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1. \
        When the code doesn't settle that, the answer is \"not determined\".";
    let folded = folded(text).expect("long");
    assert_eq!(
        folded.lead,
        "Card details go to the provider and the server gets a token."
    );
    assert_eq!(folded.joint, Joint::Sentence);
    let heads: Vec<&str> = folded.rest.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(
        heads,
        [
            "The fault is a card number that the server stores. It is the same fault in a log. \
             Storing it is worse.",
            "It is critical when it is stored. It is high when it is passed on.",
            "These are correct and not a fault:",
            "A missing signature belongs to ARCH-WEBHOOK-SIGNATURE-VERIFICATION-1.",
            "When the code doesn't settle that, the answer is \"not determined\".",
        ]
    );
    let items = &folded.rest[2].items;
    assert_eq!(items.len(), 5, "{items:?}");
    assert_eq!(
        items[0],
        "the hosted fields of the provider (Elements; Drop-in);"
    );
    assert_eq!(items[3], "`a; b` in a test;");
}

#[test]
fn a_text_without_markers_gets_plain_paragraphs() {
    let text = "One sentence with ten words is written here for you. ".repeat(40);
    let parts = paragraphs(&text);
    assert!(parts.len() >= 4, "{}", parts.len());
    assert!(parts
        .iter()
        .all(|p| p.items.is_empty() && words_in(&p.text) <= 90));
}

#[test]
fn a_short_text_and_one_with_little_left_are_shown_whole() {
    assert_eq!(folded(""), None);
    assert_eq!(folded("  \n "), None);
    assert_eq!(folded("Sixty words or fewer. They show whole."), None);
    // 61 words, of which only the last few would be under the fold.
    let one = format!("{} end. Four words are left.", "word ".repeat(49).trim());
    assert_eq!(folded(&format!("{one} And four more here.")), None);
}

#[test]
fn one_endless_sentence_or_word_is_cut_and_goes_on_in_the_same_line() {
    let sentence = "word ".repeat(400);
    let cut = folded(&sentence).expect("long");
    assert_eq!(cut.joint, Joint::Space);
    assert_eq!(words_in(&cut.lead), LEAD_WORDS);
    assert_eq!(whole(&cut), sentence.trim());

    let word = "\u{fc}".repeat(5000);
    let cut = folded(&word).expect("long");
    assert_eq!(cut.joint, Joint::Nothing);
    assert_eq!(cut.lead.chars().count(), LEAD_CHARS);
    assert_eq!(whole(&cut), word);
}

#[test]
fn lines_the_writer_broke_stay() {
    let log = "error: it did not build\n  --> src/main.rs:1\n   |\n\n1 | fn main( {\n".repeat(20);
    let folded = folded(&log).expect("long");
    assert_eq!(folded.lead, "error: it did not build");
    assert!(folded.rest[0].text.contains("src/main.rs:1\n   |"));
    assert!(paragraphs(&log)
        .iter()
        .any(|p| p.text.starts_with("1 | fn main( {\nerror:")));
}

#[test]
fn prose_wrapped_by_hand_is_one_paragraph_and_a_list_is_not() {
    let fix = longest("remediation");
    assert!(fix.trim().contains('\n'), "{fix}");
    let folded = folded(&fix).expect("long");
    assert!(
        folded.lead.ends_with('.'),
        "a whole sentence: {}",
        folded.lead
    );
    let wrapped = "First find out in which time zone the values of the column were written, and\n\
        take a backup. Then change the type.";
    assert_eq!(
        paragraphs(wrapped)[0].text,
        "First find out in which time zone the values of the column were written, and take a \
         backup. Then change the type."
    );
    for kept in [
        "- one thing that is long enough to be a whole line of wrapped prose, or nearly so\n- two",
        "short\nlines\nof a tool",
        "    let a = one_line_of_code_that_is_as_long_as_a_line_of_prose_would_be(and, more);\n}",
    ] {
        assert_eq!(paragraphs(kept)[0].text, kept.trim_end(), "{kept}");
    }
}

#[test]
fn a_full_stop_in_code_or_a_name_ends_no_sentence() {
    assert_eq!(
        sentences("Read `a. B` in Next.js or v1.2 first. Then `x` runs. \u{dc}ber alles."),
        [
            "Read `a. B` in Next.js or v1.2 first.",
            "Then `x` runs.",
            "\u{dc}ber alles."
        ]
    );
}

#[test]
fn ids_of_rules_are_found_and_nothing_else() {
    let rule = |id: &str| Piece::Rule(id.to_string());
    let words = |t: &str| Piece::Text(t.to_string());
    assert_eq!(
        pieces("See ARCH-NO-PAN-STORAGE-1, (SEC-A-2)."),
        [
            words("See "),
            rule("ARCH-NO-PAN-STORAGE-1"),
            words(", ("),
            rule("SEC-A-2"),
            words(").")
        ]
    );
    for none in [
        "SHA-256 and UTF-8",
        "JSON-RPC-",
        "YOUR-DATABASE-PASSWORD",
        "x-cron-secret-1",
        "a--1",
        "2026-12-29",
        "AB_ARCH-NO-1",
        "\u{2014}\u{fc}",
    ] {
        assert_eq!(pieces(none), [words(none)], "{none}");
    }
    assert!(pieces("").is_empty());
}

#[test]
fn the_buttons_say_how_much_there_is() {
    assert_eq!(show_all_label(Some(1604)), "Show all 1,604 words");
    assert_eq!(show_all_label(None), "Show all");
    assert_eq!(show_all_items_label(57), "Show all 57");
    assert_eq!(show_all_items_label(1_234_567), "Show all 1,234,567");
    assert_eq!(shown_while_closed(7), 7);
    assert_eq!(shown_while_closed(8), 5);
}

/// `text` with enough behind it to be folded.
fn lead(text: &str) -> (String, Joint) {
    let long = format!("{text} {}", "And here it goes on for a while. ".repeat(30));
    let folded = folded(&long).expect("long");
    assert_eq!(squeezed(&whole(&folded)), squeezed(&long));
    (folded.lead, folded.joint)
}

/// Review 1 of the walls of text: these read as complete sentences and were none.
#[test]
fn a_first_sentence_ends_at_its_own_end() {
    for sentence in [
        "1. Move the call to the server.",
        "It breaks where the caller sends a list, e.g. Safari on a phone.",
        "This is about speed vs. Size of the answer.",
        "The U.S. Tax number is stored as text.",
        "See [the guide. Part two](https://example.com/a) for how to do it.",
        "Use Next.js 15. It has this.",
        "Prof. Doe wrote it for St. Example and for nobody else.",
        "It is written in Sec. Two of the standard, see No. Seven.",
    ] {
        assert_eq!(
            lead(sentence),
            (sentence.to_string(), Joint::Sentence),
            "{sentence}"
        );
    }
}

#[test]
fn a_first_sentence_that_says_nothing_alone_takes_the_next_one_along() {
    for both in [
        "Note. The table is public.",
        "This is safe for everyone here. Unless the table is public.",
        "It is safe to ignore this one. Only if the table is public can others read it.",
    ] {
        assert_eq!(lead(both), (both.to_string(), Joint::Sentence), "{both}");
    }
    // "Butter" is no "But".
    assert_eq!(
        lead("This is the first one. Butter is the second.").0,
        "This is the first one."
    );
    // A bracket that never closes, and numbers in a line, swallow nothing.
    assert_eq!(
        lead("An array[ is opened here. Then it goes on.").0,
        "An array[ is opened here."
    );
    assert_eq!(
        sentences("First this is done. 2. Then that. It took 20. Not more."),
        [
            "First this is done.",
            "2. Then that.",
            "It took 20.",
            "Not more."
        ]
    );
}

#[test]
fn a_block_of_code_at_the_beginning_shows_as_one() {
    let code = "```ts\nconst key = read();\n  send(key);\n```";
    let text = format!("{code}\nThis sends it. {}", "It goes on. ".repeat(60));
    let folded = folded(&text).expect("long");
    assert_eq!(folded.lead, code);
    assert_eq!(folded.joint, Joint::Line, "more comes");
}

/// Every bracket looked through the rest of its line: 200,000 of them took most of a minute.
#[test]
fn a_line_full_of_brackets_is_read_in_no_time() {
    let start = std::time::Instant::now();
    assert!(folded(&"[".repeat(200_000)).is_some());
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}

/// The line ends, the sentence does not.
#[test]
fn a_first_line_that_ends_inside_a_sentence_says_that_it_goes_on() {
    let text = format!(
        "The signature is checked before\nthe body is read. {}",
        "It goes on.\n".repeat(60)
    );
    let cut = folded(&text).expect("long");
    assert_eq!(cut.lead, "The signature is checked before");
    assert_eq!(cut.joint, Joint::Line);
    assert!(cut.rest[0].text.starts_with("the body is read."));
}

#[test]
fn code_that_is_indented_keeps_the_indent_of_its_first_line() {
    let code = "    let first = 1 + 2 + 3;\n        let second = 2;\n".repeat(30);
    let cut = folded(&code).expect("long");
    assert_eq!(cut.lead, "    let first = 1 + 2 + 3;");
    assert!(
        cut.rest[0].text.starts_with("        let second"),
        "{:?}",
        cut.rest[0].text
    );
}

/// "Show all 1 words" stood under a Japanese text.
#[test]
fn a_text_without_blanks_counts_no_words() {
    let text = "\u{8a2d}\u{5b9a}\u{3092}\u{78ba}\u{8a8d}\u{3059}\u{308b}\u{3002}".repeat(100);
    let cut = folded(&text).expect("long");
    assert_eq!(cut.words, None);
    assert_eq!(whole(&cut), text);
}

/// What stands closed in the rule library never looks finished when it is not.
#[test]
fn no_rule_text_looks_finished_before_its_sentence_is() {
    for (id, field, text) in library() {
        let Some(cut) = folded(&text) else { continue };
        let lead = &cut.lead;
        assert!(words_in(lead) >= LEAD_AT_LEAST, "{id} {field}: {lead}");
        if cut.joint == Joint::Sentence {
            assert!(is_ended(lead), "{id} {field}: {lead}");
            assert!(
                !lead.ends_with("e.g.") && !lead.ends_with("i.e.") && !lead.ends_with("vs."),
                "{id} {field}: {lead}"
            );
        }
    }
}
