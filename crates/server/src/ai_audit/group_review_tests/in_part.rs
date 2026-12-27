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
