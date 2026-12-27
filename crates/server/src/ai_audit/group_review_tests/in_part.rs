//! A malformed reply of the group reviewer: what the retry says, the last try in a fresh
//! conversation, and a reply that is read item by item. One malformed reply about a few rows must
//! not leave a whole inspection incomplete.

use super::*;

/// A reply about sites 0 to 4 whose first sub-group has no `members`: the second one names sites 3
/// and 4, and the rest of the reply is whole.
fn without_members() -> String {
    let mut v: serde_json::Value = serde_json::from_str(&reply(
        "Raw SQL.",
        &[
            ("Lost", "a cause", vec![0, 1, 2]),
            ("Read", "another cause", vec![3, 4]),
        ],
        &[(1, "could_be_intentional", "a fixture")],
        &[(0, "needs_more_code", 1, "look here")],
        &[],
    ))
    .unwrap();
    v["subgroups"][0].as_object_mut().unwrap().remove("members");
    v.to_string()
}

fn notes_in_part(report: &ScanReport) -> Vec<String> {
    report
        .ledger
        .runner_notes()
        .iter()
        .filter(|n| n.contains("read only in part"))
        .cloned()
        .collect()
}

#[tokio::test]
async fn a_sub_group_without_members_twice_leaves_its_sites_where_they_were_and_the_run_whole() {
    // Where the grouping put the sites: a reviewer that never answers changes nothing.
    let mut untouched = report_of(&[(SQL, 5)]);
    run(&mut untouched, &Reviewer::new(|_| Ok("no".to_string()))).await;

    let mut report = report_of(&[(SQL, 5)]);
    let llm = Reviewer::new(|_| Ok(without_members()));
    let outcome = run(&mut report, &llm).await;
    assert_eq!(llm.calls().len(), 2, "asked again for a whole reply, once");
    assert_eq!((outcome.rules_reviewed, outcome.rules_failed), (1, 0));
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    assert!(report.incomplete_reasons().is_empty());
    assert_every_row_in_one_subgroup(&report);

    let rows = sites_of(&report, SQL);
    for (row, before) in rows.iter().zip(sites_of(&untouched, SQL)).take(3) {
        assert_eq!(row.group_path, before.group_path);
        assert_eq!(row.review.subgroup_label, before.review.subgroup_label);
        assert_ne!(
            row.review.subgroup_label, UNPLACED_LABEL,
            "the reviewer named them; the reply lost them"
        );
    }
    for row in &rows[3..] {
        assert_eq!(row.review.subgroup_label, "Read");
    }

    // The other parts of the reply count, for the sites that stayed too.
    let rule = node(&report, &rule_node(&report, SQL));
    assert_eq!(rule.summary.as_deref(), Some("Raw SQL."));
    assert_eq!(rule.escalations.len(), 1);
    assert_eq!(rule.escalations[0].key, rows[0].site_key);
    assert_eq!(
        rows[1].review.outlier_reason,
        Some(OutlierReason::CouldBeIntentional)
    );
    let home = node(&report, &rows[1].group_path[2]);
    assert!(home
        .outliers
        .iter()
        .any(|o| o.by == OutlierBy::Model && o.key == rows[1].site_key));

    // And it is said, with the number of sites.
    let notes = notes_in_part(&report);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains(SQL)
            && notes[0].contains("subgroups[0] is missing the field `members`")
            && notes[0].contains("3 of its 5 site(s) keep the placement"),
        "{notes:?}"
    );
}

#[tokio::test]
async fn the_retry_names_what_was_wrong_and_shows_the_form() {
    let mut report = report_of(&[(SQL, 5)]);
    let llm = Reviewer::new(|c| {
        Ok(if c.attempt == 1 {
            without_members()
        } else {
            one_group(c, "Raw SQL.")
        })
    });
    run(&mut report, &llm).await;
    let asked = llm.requests();
    assert_eq!(asked.len(), 2);
    let note = asked[1]
        .prompt
        .strip_prefix(asked[0].prompt.as_str())
        .expect("the same request, with a note at its end");
    assert!(note.contains("subgroups[0] is missing the field `members`"));
    // The form word for word as the system prompt states it, then the field that is left out.
    let system = group_review_system_prompt();
    let start = system.find("{\"summary\": \"...\",\n").unwrap();
    let form = &system[start..start + system[start..].find("\n\n").unwrap()];
    assert!(form.contains("\"members\": [index, ...]"));
    assert!(note.contains(form), "{note}");
    assert!(note.contains("Every sub-group has `members`"));
    assert!(notes_in_part(&report).is_empty(), "the second was whole");
}

#[tokio::test]
async fn the_last_try_is_a_fresh_conversation_and_its_reply_counts() {
    let mut report = report_of(&[(SQL, 3)]);
    let llm = Reviewer::new(|c| {
        Ok(if c.attempt <= 2 {
            "I sorted them.".to_string()
        } else {
            one_group(c, "Third try.")
        })
    });
    let outcome = run(&mut report, &llm).await;
    assert_eq!((outcome.rules_reviewed, outcome.rules_failed), (1, 0));
    assert!(report.incomplete_reasons().is_empty());
    let asked = llm.requests();
    assert_eq!(asked.len(), 3);
    assert!(asked[1].prompt.contains("previous reply was refused"));
    let note = asked[2]
        .prompt
        .strip_prefix(asked[0].prompt.as_str())
        .expect("the first request, with a note at its end");
    assert!(
        !note.is_empty(),
        "a request sent word for word again is answered from the run's store"
    );
    assert!(!note.contains("previous reply"), "{note}");
    assert!(note.contains("\"members\": [index, ...]"), "{note}");
}

/// Only an outlier or a sub-group may be left out: a dropped escalation would take a site the
/// architect must look at out of the queue without a word.
#[test]
fn an_escalation_that_cannot_be_read_is_never_left_out() {
    let whole = |escalated: &str| {
        reply(
            "S.",
            &[("A", "c", vec![0, 1])],
            &[(0, "just_odd", "?")],
            &[(1, escalated, 1, "look")],
            &[],
        )
    };
    assert!(Stage2Reply::parse(&whole("needs_more_code")).is_err());
    let read = Stage2Reply::parse_in_part(&whole("needs_more_code")).unwrap();
    assert!(read.outliers.is_empty() && read.escalations.len() == 1);
    assert_eq!(read.outliers_left_out.len(), 1);
    let why = Stage2Reply::parse_in_part(&whole("because_i_said_so")).unwrap_err();
    assert!(why.contains("escalations[0].reason"), "{why}");
    // Nothing placed at all is no reading of the group.
    let mut v: serde_json::Value = serde_json::from_str(&without_members()).unwrap();
    v["subgroups"][1].as_object_mut().unwrap().remove("members");
    assert!(Stage2Reply::parse_in_part(&v.to_string()).is_err());
}

#[tokio::test]
async fn a_resume_does_not_pay_again_for_a_reply_read_in_part() {
    let dir = tempfile::tempdir().unwrap();
    let rules: Vec<(String, String)> = Vec::new();
    let mut placed = Vec::new();
    for calls in [2, 0] {
        let llm = Reviewer::new(|_| Ok(without_members()));
        let mut report = report_of(&[(SQL, 5)]);
        let out = crate::checkpoint::with_run_checkpoints(
            Some(dir.path().to_path_buf()),
            review_groups(&mut report, &llm, &cfg(&rules), None),
        )
        .await;
        assert_eq!(llm.calls().len(), calls);
        assert_eq!((out.rules_reviewed, out.rules_failed), (1, 0));
        assert_eq!(notes_in_part(&report).len(), 1);
        placed.push(
            sites_of(&report, SQL)
                .iter()
                .map(|f| (f.group_path.clone(), f.review.subgroup_label.clone()))
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(placed[0], placed[1]);
}

/// The summary over the parts of a big rule is one small reply; it gets the last try too.
#[tokio::test]
async fn a_rule_level_summary_refused_twice_is_asked_a_last_time() {
    let mut report = report_of(&[(SQL, MAX_CHUNK_MEMBERS + 1)]);
    let llm = Reviewer::new(|c| {
        Ok(match (c.summary_call, c.attempt) {
            (false, _) => one_group(c, "A part."),
            (true, 1 | 2) => serde_json::json!({ "text": "Whole." }).to_string(),
            (true, _) => summary_reply("Whole."),
        })
    });
    run(&mut report, &llm).await;
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
    let rule = node(&report, &rule_node(&report, SQL));
    assert_eq!(rule.summary.as_deref(), Some("Whole."));
    let retry = llm
        .calls()
        .into_iter()
        .find(|c| c.summary_call && c.attempt == 2)
        .unwrap();
    let note = &retry.prompt[retry.prompt.find("Your previous reply").unwrap()..];
    assert!(note.contains("{\"summary\": \"...\"}"), "{note}");
}

/// A report of five sites, the last one critical, reviewed by replies that are all `text`.
async fn five_sites_with(text: &serde_json::Value) -> (ScanReport, Reviewer, GroupReviewOutcome) {
    let mut report = report_of(&[(SQL, 5)]);
    report.findings[4].severity = "critical".to_string();
    let text = text.to_string();
    let llm = Reviewer::new(move |_| Ok(text.clone()));
    let outcome = run(&mut report, &llm).await;
    (report, llm, outcome)
}

fn whole() -> serde_json::Value {
    serde_json::from_str(&reply(
        "S.",
        &[("A", "c", vec![0, 1, 2]), ("B", "d", vec![3, 4])],
        &[],
        &[],
        &[],
    ))
    .unwrap()
}

/// An escalation or a disagreement in the wrong list is never left out as something that could not
/// be read: the reply is turned down, asked for again, and then the rule is a failed part.
#[tokio::test]
async fn an_escalation_or_a_disagreement_in_the_wrong_list_is_never_left_out() {
    use serde_json::json;
    let outliers = [
        json!({"index": 4, "reason": "data_loss", "why": "deletes every row"}),
        json!({"index": 4, "reason": "Data Loss", "why": "deletes every row"}),
        json!({"index": 4, "reason": "critical_data_loss", "why": "deletes every row"}),
        json!({"index": 4, "reason": ["data_loss"], "why": "deletes every row"}),
        json!({"index": 4, "type": "data_loss", "why": "deletes every row"}),
        json!({"index": 4, "reason": "just_odd", "escalation": "", "why": "?"}),
        // The one field an outlier does not have, with a reason that is on its list.
        json!({"index": 4, "reason": "different_object", "rank": 1, "why": "?"}),
        json!({"index": 4, "reason": "different_object", "Rank": null, "why": "?"}),
        json!({"index": 4, "reason": "different_object", "field": "severity", "why": "?"}),
        json!({"index": 4, "reason": "different_object", "FIELD": "", "why": "?"}),
        json!({"index": 4, "reason": "different_object", "mine": "critical", "why": "?"}),
        json!({"index": 4, "reason": "different_object", "Mine": [], "why": "?"}),
        json!({"index": 4, "reason": "different_object", "severity": "critical", "why": "?"}),
        // Not an object at all.
        json!("4: data_loss, deletes every row"),
        json!("4: injection, runs the text of a request"),
        json!([4, "injection", 1]),
        json!({"index": 4, "reason": "injection", "why": "runs the text of a request"}),
        json!({"index": 4, "reason": "a case of data_loss", "why": "deletes every row"}),
        // More than the bare name.
        json!({"index": 4, "reason": "injection: user input reaches the query", "why": "?"}),
        json!({"index": 4, "reason": "data loss: deletes every row", "why": "?"}),
        json!({"index": 4, "reason": "Injection (SQL)", "why": "?"}),
        json!({"index": 4, "reason": "secret exposure / injection", "why": "?"}),
        json!({"index": 4, "reason": "unauthenticated reach - no login", "why": "?"}),
        json!({"index": 4, "reason": "unauthenticated reach \u{2013} no login", "why": "?"}),
        json!({"index": 4, "type": "Deletes rows. Data loss.", "why": "?"}),
        json!({"index": 4, "reasons": ["odd", "injection; no check"], "why": "?"}),
        json!({"index": 4, "reason": "critical-data-loss", "why": "?"}),
        json!({"index": 4, "reason": "DATA-LOSS-1", "why": "?"}),
        json!({"index": 4, "reason": "odd", "todo": "please escalate this", "why": "?"}),
        json!({"index": 4, "reason": "odd", "todo": "I disagree", "why": "?"}),
        json!({"index": 4, "reason": "injection", "rank": "1", "why": "?"}),
        json!({"index": 4, "Reason": "Injection", "rank": null, "why": "?"}),
        json!({"index": 4, "what": {"reason": "cross-tenant"}, "why": "?"}),
        json!("{\"index\": 4, \"reason\": \"different_object\", \"rank\": 1}"),
        json!([4, "data_loss", 1, "deletes every row"]),
    ];
    let inside = json!({"index": 4, "reason": "data_loss", "rank": 1, "why": "deletes every row"});
    let mut replies: Vec<serde_json::Value> = outliers
        .into_iter()
        .map(|item| {
            let mut v = whole();
            v["outliers"] = json!([item]);
            v
        })
        .collect();
    for (key, value) in [
        ("escalations", json!([inside])),
        // The name alone, and one level deeper.
        ("reason", json!("injection")),
        ("reason", json!("Data Loss")),
        ("note", json!([{"index": 4, "reason": "data_loss"}])),
        ("description", json!({"index": 4, "reason": "data_loss"})),
        ("extra", json!({"note": "data_loss"})),
        ("reason", json!("injection: user input reaches the query")),
        ("note", json!("escalate site 4: data_loss")),
        ("fix", json!("I disagree with site 4 (injection)")),
        ("why_business", json!({"index": 4, "reason": "data_loss"})),
        ("rank", json!(1)),
        ("escalations", json!([])),
        ("Escalations", json!(null)),
        ("ESCALATION", json!({})),
        ("outliers", json!([inside])),
        ("Outliers", json!([])),
        ("disagreements", json!([{"index": 4, "mine": "critical"}])),
        ("Disagreements", json!("")),
        ("disagreement", json!(null)),
    ] {
        let mut v = whole();
        v["subgroups"][1][key] = value;
        replies.push(v);
    }
    // The same among the members, and as a rule group of its own.
    let mut v = whole();
    v["subgroups"][1]["members"] = json!([3, inside]);
    replies.push(v);
    let mut v = whole();
    v["subgroups"].as_array_mut().unwrap().push(inside);
    replies.push(v);

    for text in replies {
        let (report, llm, outcome) = five_sites_with(&text).await;
        assert_eq!(
            llm.calls().len(),
            3,
            "the last try still has its chance: {text}"
        );
        assert_eq!(
            (outcome.rules_reviewed, outcome.rules_failed),
            (0, 1),
            "{text}"
        );
        assert_eq!(report.failed_passes.len(), 1, "{text}");
        assert!(!report.incomplete_reasons().is_empty(), "{text}");
        assert!(notes_in_part(&report).is_empty(), "{text}");
    }
}

/// What has nothing of a judgement about it is left out as before, also where its prose speaks of
/// one.
#[tokio::test]
async fn an_outlier_that_only_speaks_of_an_escalation_reason_is_left_out() {
    use serde_json::json;
    let mut v = whole();
    v["outliers"] = json!([
        {"index": 4, "reason": "just_odd", "why": "no data_loss and nothing to escalate"},
        {"index": "4", "reason": "evidence_unverified", "why": "?"},
        {"index": 1, "reason": "could_be_intentional", "why": "a fixture"},
    ]);
    v["subgroups"][0]["label"] = json!("Data loss");
    v["subgroups"][0]["note"] = json!("three sites");
    let (report, llm, outcome) = five_sites_with(&v).await;
    assert_eq!(llm.calls().len(), 2);
    assert_eq!((outcome.rules_reviewed, outcome.rules_failed), (1, 0));
    assert!(report.incomplete_reasons().is_empty());
    let notes = notes_in_part(&report);
    assert_eq!(notes.len(), 1, "{notes:?}");
    for said in [
        "subgroups[0] has a field the schema does not have: `note`",
        "outliers[0].reason `just_odd` is not on the outlier list",
        "outliers[1].index is not a whole number",
        "3 of its 5 site(s)",
    ] {
        assert!(notes[0].contains(said), "{said} in {notes:?}");
    }
    // The reviewer reads it at the rule.
    let rule = node(&report, &rule_node(&report, SQL));
    let last = sites_of(&report, SQL)[4];
    let flag = format!("read_in_part:3:{}:{}", last.path, last.line);
    assert!(rule.flags.contains(&flag), "{:?}", rule.flags);
}

#[tokio::test]
async fn a_reply_that_loses_only_outliers_is_said_too() {
    let mut v = whole();
    v["outliers"] = serde_json::json!([{"index": 4, "reason": "just_odd", "why": "?"}]);
    let (report, _, _) = five_sites_with(&v).await;
    let notes = notes_in_part(&report);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(
        notes[0].contains("just_odd") && notes[0].contains("0 of its 5 site(s)"),
        "{notes:?}"
    );
    let rule = node(&report, &rule_node(&report, SQL));
    assert!(
        rule.flags.iter().any(|f| f.starts_with("read_in_part:0:")),
        "{:?}",
        rule.flags
    );
}

#[tokio::test]
async fn the_note_shortens_the_replys_words_and_shows_no_key() {
    let key = format!("sk-ant-api03-{}", "A".repeat(40));
    let mut v = whole();
    v["outliers"] = serde_json::json!([
        {"index": 4, "reason": key, "why": "?"},
        {"index": 4, "reason": "odd ".repeat(50_000), "why": "?"},
    ]);
    let (report, _, _) = five_sites_with(&v).await;
    let notes = notes_in_part(&report);
    assert_eq!(notes.len(), 1);
    assert!(!notes[0].contains("AAAAAAAA"), "{}", notes[0]);
    assert!(notes[0].chars().count() < 1_000, "{}", notes[0].len());
}

/// Twice the room was not enough, so a third call would only be cut off again.
#[tokio::test]
async fn a_retry_that_was_cut_off_gets_no_last_try() {
    for (cut_off, calls) in [(&[1, 2][..], 2), (&[2][..], 2), (&[1][..], 3)] {
        let mut report = report_of(&[(SQL, 3)]);
        let llm = Reviewer::new(|_| Ok("{\"summary\": \"S.".to_string())).cut_off_on(cut_off);
        let outcome = run(&mut report, &llm).await;
        assert_eq!(llm.calls().len(), calls, "{cut_off:?}");
        assert_eq!(outcome.rules_failed, 1);
    }
}

/// `injection` is an ordinary word, and most apps have a rule about it. A rule group that only
/// speaks of it is left out like any other that cannot be read, and the rest of the reply counts.
#[tokio::test]
async fn a_rule_group_that_speaks_of_injection_is_left_out_and_the_rest_counts() {
    use serde_json::json;
    let words = "SQL injection through string-built queries";
    let mut replies = Vec::new();
    for (own, other) in [
        ("label", "title"),
        ("label", "name"),
        ("cause", "description"),
        ("summary", "reason"),
    ] {
        let mut v = whole();
        v["subgroups"][0].as_object_mut().unwrap().remove(own);
        v["subgroups"][0][other] = json!(words);
        replies.push(v);
    }
    for (key, value) in [
        ("note", json!("no data loss")),
        ("fix", json!("Stop the injection")),
        ("impact", json!("Secret exposure")),
        ("title", json!("Injection")),
        ("path", json!("src/injection.ts:4")),
        ("members", json!(["src/injection.ts:4", "src/b.ts:9"])),
        ("path", json!("src/data_loss/job.ts")),
        ("file", json!("sql_injection.ts:14")),
        (
            "files",
            json!("src/data_loss/job.ts:3-9, src/sql_injection.ts"),
        ),
        ("rule", json!("SEC-NO-SQL-INJECTION-1")),
        ("title", json!("Privilege escalation, then data_loss")),
    ] {
        let mut v = whole();
        v["subgroups"][0][key] = value;
        replies.push(v);
    }
    let mut v = whole();
    v["outliers"] = json!([{"index": 1, "reason": "uses dependency injection", "why": "?"}]);
    replies.push(v);
    for text in replies {
        let (report, llm, outcome) = five_sites_with(&text).await;
        assert_eq!(llm.calls().len(), 2, "{text}");
        assert_eq!(
            (outcome.rules_reviewed, outcome.rules_failed),
            (1, 0),
            "{text}"
        );
        assert_eq!(notes_in_part(&report).len(), 1, "{text}");
    }
}

/// An outlier may resemble an escalation in a spelling nobody thought of. It is left out, and the
/// reviewer is told which place it was about.
#[tokio::test]
async fn what_is_left_out_names_the_place_it_was_about() {
    use serde_json::json;
    let mut v = whole();
    v["outliers"] = json!([
        {"index": 4, "reason": "auth_bypass", "why": "?"},
        {"Index": "1", "reason": "hardcoded_secret", "why": "?"},
        // No place of this rule, and no place at all.
        {"index": 99, "reason": "false_alarm", "why": "?"},
        {"index": "the last", "reason": "more_code", "why": "?"},
    ]);
    let (report, _, outcome) = five_sites_with(&v).await;
    assert_eq!((outcome.rules_reviewed, outcome.rules_failed), (1, 0));
    let places: Vec<String> = [1, 4]
        .iter()
        .map(|&i: &usize| {
            let f = sites_of(&report, SQL)[i];
            format!("{}:{}", f.path, f.line)
        })
        .collect();
    let places = format!("{} and 2 others", places.join(", "));
    let rule = node(&report, &rule_node(&report, SQL));
    assert!(
        rule.flags.contains(&format!("read_in_part:0:{places}")),
        "{:?}",
        rule.flags
    );
    let notes = notes_in_part(&report);
    assert!(
        notes[0].ends_with(&format!("What was left out speaks of {places}")),
        "{notes:?}"
    );

    // Many are counted, not listed.
    let mut report = report_of(&[(SQL, 9)]);
    let llm = Reviewer::new(|c| {
        let mut v: serde_json::Value = serde_json::from_str(&one_group(c, "S.")).unwrap();
        v["outliers"] = c
            .indices
            .iter()
            .map(|i| json!({"index": i, "reason": "odd", "why": "?"}))
            .collect();
        Ok(v.to_string())
    });
    run(&mut report, &llm).await;
    let rule = node(&report, &rule_node(&report, SQL));
    assert!(
        rule.flags.iter().any(|f| f.ends_with(" and 4 others")),
        "{:?}",
        rule.flags
    );
}

/// A business or technical reason that is no text was read as an empty one without a word.
#[tokio::test]
async fn a_why_that_is_no_text_is_a_field_that_cannot_be_read() {
    use serde_json::json;
    for key in ["why_business", "why_technical"] {
        for value in [
            json!(["No data_loss, and nothing to escalate."]),
            json!({"text": "x"}),
            json!(3),
        ] {
            let mut v = whole();
            v["subgroups"][0][key] = value;
            let why = Stage2Reply::parse(&v.to_string()).unwrap_err();
            assert!(
                why.contains(&format!("subgroups[0].{key} is not a string")),
                "{why}"
            );
            // It is asked for again. Then its rule group counts without it, and that is said.
            let (report, llm, outcome) = five_sites_with(&v).await;
            assert_eq!(llm.calls().len(), 2);
            assert_eq!((outcome.rules_reviewed, outcome.rules_failed), (1, 0));
            let notes = notes_in_part(&report);
            assert_eq!(notes.len(), 1, "{v}");
            assert!(
                notes[0].contains(&why) && notes[0].contains("0 of its 5 site(s)"),
                "{notes:?}"
            );
            assert_eq!(sites_of(&report, SQL)[0].review.subgroup_label, "A");
            let rule = node(&report, &rule_node(&report, SQL));
            assert!(
                rule.flags.contains(&"read_in_part:0".to_string()),
                "{:?}",
                rule.flags
            );
        }
        // Also when it is the only rule group.
        let mut v = whole();
        v["subgroups"] = json!([{"label": "A", "cause": "c", "summary": "x", key: ["y"]}]);
        let (report, _, outcome) = five_sites_with(&v).await;
        assert_eq!((outcome.rules_reviewed, outcome.rules_failed), (1, 0));
        assert!(report.incomplete_reasons().is_empty());
        // None at all is still none.
        for value in [json!(null), json!(""), json!("  ")] {
            let mut v = whole();
            v["subgroups"][0][key] = value;
            assert!(Stage2Reply::parse(&v.to_string()).is_ok(), "{v}");
        }
    }
}

/// The index of a call about a part of a large rule says nothing about the other parts, and a place
/// that is a whole file has no line.
#[tokio::test]
async fn only_a_place_the_call_was_asked_about_is_named_and_a_whole_file_has_no_line() {
    use serde_json::json;
    let flags_with = |odd: usize, line: usize| async move {
        let mut report = report_of(&[(SQL, MAX_CHUNK_MEMBERS + 1)]);
        for f in &mut report.findings {
            f.line *= line;
        }
        report.assign_site_keys();
        let llm = Reviewer::new(move |c| {
            if c.summary_call {
                return Ok(summary_reply("Whole."));
            }
            let mut v: serde_json::Value = serde_json::from_str(&one_group(c, "S.")).unwrap();
            if c.indices.contains(&0) {
                v["outliers"] = json!([{"index": odd, "reason": "odd", "why": "?"}]);
            }
            Ok(v.to_string())
        });
        run(&mut report, &llm).await;
        let flags = node(&report, &rule_node(&report, SQL)).flags.clone();
        flags
            .into_iter()
            .find(|f| f.starts_with("read_in_part"))
            .expect("a flag")
    };
    assert_eq!(flags_with(MAX_CHUNK_MEMBERS, 1).await, "read_in_part:0");
    let named = flags_with(0, 1).await;
    let place = named.strip_prefix("read_in_part:0:").expect("a place");
    let (path, _) = place.rsplit_once(':').expect("with its line");
    assert_eq!(flags_with(0, 0).await, format!("read_in_part:0:{path}"));
}
