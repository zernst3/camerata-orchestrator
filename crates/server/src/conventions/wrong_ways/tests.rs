use super::*;

const RULE: &str = "ACME-AWAIT-1";
const REPO: &str = "acme/app";

fn way(id: &str, count: usize, places: &[(&str, usize)]) -> OptionCensus {
    let place = |(path, line): &(&str, usize)| CensusPlace {
        path: (*path).into(),
        line: *line,
        text: format!("code at {path}:{line}"),
        checked: true,
        ..CensusPlace::default()
    };
    OptionCensus {
        option_id: id.into(),
        label: format!("way {id}"),
        violates: id == "lost",
        count: Some(count),
        places: places.iter().map(place).collect(),
    }
}

/// Two accepted ways that share the code, and three places of a way that is always wrong: one is
/// listed, two were only counted. No way holds two thirds, so there is no standard.
fn split() -> RuleConvention {
    RuleConvention {
        repo: REPO.into(),
        rule_id: RULE.into(),
        default_option_id: Some("par".into()),
        judged_option_id: Some("par".into()),
        assessed_places: Some(9),
        places_recorded: true,
        options: vec![
            way("par", 3, &[]),
            way("seq", 3, &[("a.ts", 4), ("a.ts", 5), ("a.ts", 6)]),
            way("lost", 3, &[("b.ts", 9)]),
        ],
        wrong_way_severity: Some("high".into()),
        ..RuleConvention::default()
    }
}

fn finder(line: usize, rule: &str, severity: &str) -> Finding {
    let mut f = Finding {
        repo: REPO.into(),
        path: "b.ts".into(),
        line,
        rule_id: rule.into(),
        severity: severity.into(),
        snippet: format!("code at b.ts:{line}"),
        detail: "The mail is never sent".into(),
        kind: Some(FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert(FINDER_PROBLEM_CAPTURE.into(), "1".into());
    f.captures
        .insert(FINDER_RULES_CAPTURE.into(), format!("{rule},{RULE}"));
    f
}

fn ruled(choice: StandardChoice) -> [StandardRuling; 1] {
    [StandardRuling {
        id: "std-1".into(),
        repo: REPO.into(),
        rule_id: RULE.into(),
        choice,
        reason: String::new(),
        decided_by: "z".into(),
        decided_at: "t".into(),
        run_id: "run".into(),
        engine_version: "1".into(),
        revoked_at: None,
    }]
}

fn accept(id: &str) -> [StandardRuling; 1] {
    ruled(StandardChoice::Accept {
        option_id: id.into(),
    })
}

/// Path, severity and whether the row waits, of every row about a place that is always wrong.
fn wrong(rows: &[Finding]) -> Vec<(&str, &str, bool)> {
    rows.iter()
        .filter(|f| is_wrong_way_row(f))
        .map(|f| (f.path.as_str(), f.severity.as_str(), f.needs_review))
        .collect()
}

/// The remainder of the two places that were only counted, and the listed place.
const BOTH: [(&str, &str, bool); 2] = [("", "high", true), ("b.ts", "high", true)];

#[test]
fn a_split_without_a_standard_keeps_the_rows_at_wrong_places_and_only_those() {
    let rows = departure_rows(&split(), &[]);
    assert_eq!(wrong(&rows), BOTH, "{rows:?}");
    assert_eq!(rows.len(), 2, "{rows:?}");
}

#[test]
fn leaving_the_choice_to_the_client_keeps_the_rows_at_wrong_places() {
    let (mut rows, mut records) = (departure_rows(&split(), &[]), vec![split()]);
    resolve(
        &mut rows,
        &mut records,
        &ruled(StandardChoice::LeaveToClient),
    );
    assert_eq!(wrong(&rows), BOTH, "{rows:?}");
    let open = (rows.iter())
        .filter(|f| matches!(&f.kind, Some(FindingKind::NoConvention(k)) if k.left_to_client));
    assert_eq!(open.count(), 1, "{rows:?}");
    assert_eq!(rows.len(), 3, "{rows:?}");
}

#[test]
fn accepting_a_way_keeps_the_rows_at_wrong_places_beside_the_departures() {
    for (accepted, departing) in [("par", 3), ("seq", 1)] {
        let (mut rows, mut records) = (departure_rows(&split(), &[]), vec![split()]);
        resolve(&mut rows, &mut records, &accept(accepted));
        assert_eq!(wrong(&rows), BOTH, "{accepted}: {rows:?}");
        let others = (rows.iter())
            .filter(|f| matches!(f.kind, Some(FindingKind::Deviation(_))))
            .count();
        assert_eq!(others, departing, "{accepted}: {rows:?}");
    }
}

/// Whatever the order of the rulings is, the last one leaves the rows it would have left alone.
#[test]
fn changing_the_ruling_afterwards_keeps_the_rows_at_wrong_places() {
    let rulings = [
        accept("par"),
        ruled(StandardChoice::LeaveToClient),
        accept("seq"),
        ruled(StandardChoice::LeaveToClient),
        accept("par"),
    ];
    let mut wrote = departure_rows(&split(), &[]);
    let mut records = vec![split()];
    for (n, ruling) in rulings.iter().enumerate() {
        resolve(&mut wrote, &mut records, ruling);
        assert_eq!(wrong(&wrote), BOTH, "ruling {n}: {wrote:?}");
        let mut alone = departure_rows(&split(), &[]);
        resolve(&mut alone, &mut [split()], ruling);
        let said = |rows: &[Finding]| -> Vec<(String, String)> {
            (rows.iter())
                .map(|f| (f.snippet.clone(), f.detail.clone()))
                .collect()
        };
        assert_eq!(said(&wrote), said(&alone), "ruling {n}");
    }
}

/// When the wrong way is what the app does, one row says so for the whole app.
#[test]
fn a_wrong_way_that_is_reported_for_the_whole_app_gets_no_rows_without_a_standard() {
    let mut c = split();
    c.observed_option_id = Some("lost".into());
    assert!(departure_rows(&c, &[]).is_empty());
    let (mut rows, mut records) = (vec![], vec![c]);
    resolve(
        &mut rows,
        &mut records,
        &ruled(StandardChoice::LeaveToClient),
    );
    assert!(wrong(&rows).is_empty(), "{rows:?}");
}

#[test]
fn a_rule_that_only_notes_gets_no_rows_at_a_wrong_way() {
    let mut c = split();
    c.note_only = true;
    assert!(departure_rows(&c, &[]).is_empty());
}

/// A place that could not be checked is a question for the reviewer, with and without a standard.
#[test]
fn an_unchecked_place_of_a_wrong_way_is_asked_about_without_a_standard() {
    let mut c = split();
    for o in &mut c.options {
        o.places.iter_mut().for_each(|p| p.checked = false);
    }
    let held = held_place_rows(&c, &[], "Waits");
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!(held[0].1.path, "b.ts");
}

/// The row says what is wrong with the place, under every standard and without one.
#[test]
fn the_row_says_what_is_wrong_and_not_how_most_of_the_code_does_it() {
    let mut records = vec![split(), split()];
    records[1].standard = StandardState {
        option_id: Some("par".into()),
        source: StandardSource::Observed,
        ..StandardState::default()
    };
    for c in &records {
        let rows = departure_rows(c, &[]);
        let listed = rows.iter().find(|f| f.path == "b.ts").unwrap();
        assert_eq!(
            listed.detail,
            "This place uses \"way lost\". That is a fault in every app, whatever the rest of the \
             code does."
        );
        let counted = rows
            .iter()
            .find(|f| f.path.is_empty() && is_wrong_way_row(f))
            .unwrap();
        assert!(counted.snippet.starts_with("2 more places"), "{counted:?}");
        assert!(counted.detail.starts_with(&counted.snippet), "{counted:?}");
        assert!(!counted.detail.contains("Most of the code"), "{counted:?}");
    }
}

/// A problem of the agent under another rule reports the place already: there is one row, it stays
/// asserted and keeps its title, its rule and its severity. The agent rated it by the texts.
#[test]
fn a_problem_under_another_rule_takes_the_place_of_the_engines_row() {
    for rated in ["low", "medium", "critical"] {
        let mut rows = vec![finder(9, "ACME-MAIL-1", rated)];
        give_way(&mut rows, &split());
        assert_eq!(rows[0].severity, rated);
        assert_eq!(rows[0].rule_id, "ACME-MAIL-1");
        assert_eq!(rows[0].also_matches, vec![RULE.to_string()]);
        assert_eq!(rows[0].detail, "The mail is never sent");
        assert!(!rows[0].needs_review);
        let notes = crate::severity_bounds::recorded_adjustments(&rows[0]);
        assert!(notes.is_empty(), "{notes:?}");
        // The remainder stays, the listed place has no second row, under any ruling.
        assert_eq!(wrong(&departure_rows(&split(), &rows)), BOTH[..1]);
        resolve(&mut rows, &mut [split()], &accept("par"));
        assert_eq!(wrong(&rows), BOTH[..1], "{rows:?}");
    }
}

/// The problem stays with its own rule, also when that one allows less than this rule's text names,
/// and the rule is named once.
#[test]
fn a_problem_stays_under_its_own_rule_when_the_engines_row_gives_way() {
    let mut rows = vec![finder(9, "ACME-MAIL-1", "medium")];
    give_way(&mut rows, &split());
    give_way(&mut rows, &split());
    assert_eq!(rows[0].rule_id, "ACME-MAIL-1");
    assert_eq!(rows[0].severity, "medium");
    assert_eq!(rows[0].also_matches, vec![RULE.to_string()]);
    assert_eq!(wrong(&departure_rows(&split(), &rows)), BOTH[..1]);
}

/// The wrong way is what the app does. Its one row stays beside a problem under another rule as long
/// as places are left that no problem reports, and it names one of those.
#[test]
fn the_row_for_the_app_stays_while_a_place_is_left_that_nobody_reports() {
    let app = Finding {
        repo: REPO.into(),
        rule_id: RULE.into(),
        path: "b.ts".into(),
        line: 9,
        snippet: "b.ts:9".into(),
        evaluated_option_id: Some("lost".into()),
        located: true,
        ..Finding::default()
    };
    let mut c = split();
    c.observed_option_id = Some("lost".into());
    c.standard.option_id = Some("lost".into());
    c.options[2] = way("lost", 3, &[("b.ts", 9), ("b.ts", 20), ("b.ts", 30)]);
    let left = |rows: &[Finding]| row_for_the_app(app.clone(), &c, rows).map(|f| f.line);
    let of = |line: usize, rule: &str| finder(line, rule, "medium");
    assert_eq!(left(&[]), Some(9));
    assert_eq!(left(&[of(9, "ACME-MAIL-1")]), Some(20));
    assert_eq!(left(&[of(20, "ACME-MAIL-1")]), Some(9));
    let mut all = vec![of(9, "ACME-MAIL-1"), of(20, "ACME-MAIL-1")];
    assert_eq!(left(&all), Some(30));
    all.push(of(30, "ACME-MAIL-1"));
    assert_eq!(left(&all), None, "every place is reported");
    assert_eq!(left(&[of(9, RULE)]), None, "the rule's own problem says it");
    let mut uncited = of(9, "ACME-MAIL-1");
    uncited.captures.remove(FINDER_RULES_CAPTURE);
    assert_eq!(
        left(&[uncited]),
        Some(9),
        "that problem is about another thing"
    );
    // Counted places that are not listed are places too.
    let mut counted = c.clone();
    counted.options[2] = way("lost", 3, &[("b.ts", 9)]);
    let row = row_for_the_app(app.clone(), &counted, &[of(9, "ACME-MAIL-1")]);
    assert_eq!(row.map(|f| f.line), Some(9));
    // A problem beyond the list tells of a place beyond it, never of a listed one. The wrong way is the
    // only other one in use here, so a place that no way lists belongs to it.
    c.options.remove(1);
    c.options[1] = way("lost", 3, &[("b.ts", 9), ("b.ts", 20), ("b.ts", 30)]);
    let left = |rows: &[Finding]| row_for_the_app(app.clone(), &c, rows).map(|f| f.line);
    let beyond = [40, 50, 60].map(|line| of(line, "ACME-MAIL-1"));
    assert_eq!(left(&beyond), Some(9), "nobody reports the listed places");
    // Two problems on one line are one place.
    let mut counted = c.clone();
    counted.options[1] = way("lost", 3, &[("b.ts", 9)]);
    let twice = [9, 40, 40].map(|line| of(line, "ACME-MAIL-1"));
    assert!(row_for_the_app(app.clone(), &counted, &twice).is_some());
    let each = [9, 40, 50].map(|line| of(line, "ACME-MAIL-1"));
    assert!(row_for_the_app(app.clone(), &counted, &each).is_none());
    let mut noting = c.clone();
    noting.note_only = true;
    assert!(row_for_the_app(app.clone(), &noting, &[of(9, "ACME-MAIL-1")]).is_none());
}

/// A problem that stands under the rule only because the agent said that the rule names its fault speaks
/// for its own place, also when it is read back from a saved inspection. One saved without the note
/// is taken as such a problem: a row too many is better than one too few.
#[test]
fn a_problem_that_only_the_statement_put_there_leaves_the_row_for_the_app() {
    let app = Finding {
        repo: REPO.into(),
        rule_id: RULE.into(),
        path: "b.ts".into(),
        line: 9,
        snippet: "b.ts:9".into(),
        evaluated_option_id: Some("lost".into()),
        located: true,
        ..Finding::default()
    };
    let mut c = split();
    c.observed_option_id = Some("lost".into());
    c.standard.option_id = Some("lost".into());
    c.options[2] = way("lost", 3, &[("b.ts", 9), ("b.ts", 20)]);
    for (note, cited, expect) in [
        (Some(RULE), "ACME-MAIL-1", None),
        (Some("ACME-MAIL-1"), "ACME-MAIL-1", Some(20)),
        (None, "ACME-MAIL-1", Some(20)),
        // Cited to this rule alone, so nothing can have moved it.
        (None, RULE, None),
    ] {
        let mut problem = finder(9, RULE, "medium");
        let cited = format!("{cited},{RULE}");
        problem.captures.insert(FINDER_RULES_CAPTURE.into(), cited);
        let note = note.map(|n| (FINDER_RULE_BY_ITSELF_CAPTURE.to_string(), n.to_string()));
        problem.captures.extend(note.clone());
        let left = row_for_the_app(app.clone(), &c, &[problem]).map(|f| f.line);
        assert_eq!(left, expect, "{note:?}");
    }
}

/// A problem under the rule itself says it for the whole app only when it is about the wrong way. One at
/// a place of another way doesn't, and then the row stays.
#[test]
fn a_problem_about_another_way_leaves_the_row_for_the_app() {
    let app = Finding {
        repo: REPO.into(),
        rule_id: RULE.into(),
        path: "b.ts".into(),
        line: 9,
        snippet: "b.ts:9".into(),
        evaluated_option_id: Some("lost".into()),
        located: true,
        ..Finding::default()
    };
    let mut c = split();
    c.observed_option_id = Some("lost".into());
    c.standard.option_id = Some("lost".into());
    c.options[2] = way("lost", 3, &[("b.ts", 9), ("b.ts", 20)]);
    let left = |rows: &[Finding]| row_for_the_app(app.clone(), &c, rows).map(|f| f.line);
    let at = |path: &str, line: usize| {
        let mut f = finder(line, RULE, "medium");
        f.path = path.into();
        f
    };
    let other = c.options[1].places[0].clone();
    let another_way = at(&other.path, other.line);
    assert_eq!(left(std::slice::from_ref(&another_way)), Some(9));
    // Nobody knows which way the place of this one uses.
    assert_eq!(left(&[at("c.ts", 70)]), Some(9));
    // The look-alikes: one at a listed place of the wrong way, alone, beside the other one, and with
    // lines that hold a place of each way.
    assert_eq!(left(&[at("b.ts", 20)]), None);
    assert_eq!(left(&[another_way, at("b.ts", 20)]), None);
    c.options[1] = way("seq", 3, &[("b.ts", 19)]);
    let mut both = at("b.ts", 19);
    let end = "20".to_string();
    both.captures.insert(FINDER_END_LINE_CAPTURE.into(), end);
    assert!(row_for_the_app(app.clone(), &c, &[both]).is_none());
    // One beyond the list tells of the wrong way when that is the only other one in use.
    c.options.truncate(1);
    c.options.push(way("lost", 3, &[("b.ts", 9), ("b.ts", 20)]));
    assert!(row_for_the_app(app, &c, &[at("c.ts", 70)]).is_none());
}

/// Two rows stay where the two say different things: a problem that doesn't cite the rule, one that
/// stands at another way, and one that the agent rated under the rule itself.
#[test]
fn a_problem_that_says_something_else_changes_nothing() {
    let mut elsewhere = finder(9, "ACME-MAIL-1", "medium");
    elsewhere.captures.remove(FINDER_RULES_CAPTURE);
    let mut at_another_way = finder(4, "ACME-MAIL-1", "medium");
    at_another_way.path = "a.ts".into();
    let mut rows = vec![elsewhere, at_another_way];
    let before = rows.clone();
    give_way(&mut rows, &split());
    assert_eq!(rows, before);
    assert_eq!(wrong(&departure_rows(&split(), &rows)), BOTH);

    let mut own = vec![finder(9, RULE, "medium")];
    give_way(&mut own, &split());
    assert_eq!(own[0].severity, "medium");
    assert_eq!(wrong(&departure_rows(&split(), &own)), BOTH[..1]);
}

/// The row of a check under the rule on the same line and the engine's row are one fault. The row
/// that is left is the check's, asserted, with the check's own severity.
#[test]
fn a_checks_row_on_the_line_takes_the_place_of_the_engines_row() {
    let engines = departure_rows(&split(), &[]).pop().unwrap();
    let check = Finding {
        repo: REPO.into(),
        path: "b.ts".into(),
        line: 9,
        rule_id: RULE.into(),
        severity: "medium".into(),
        snippet: "code at b.ts:9".into(),
        detail: "The promise is dropped.".into(),
        located: true,
        ..Finding::default()
    };
    let collapse = |other: Finding| {
        let mut engines = engines.clone();
        engines.located = true;
        let tools = crate::review_tree::ToolMap::builtin();
        crate::review_tree::collapse_identical(vec![engines, other], &tools).rows
    };
    let rows = collapse(check.clone());
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].severity, "medium");
    assert!(!rows[0].needs_review, "{:?}", rows[0]);
    assert!(rows[0].detail.starts_with("The promise is dropped."));
    assert!(!rows[0].captures.contains_key(FINDER_UNSURE_WHY_CAPTURE));
    assert!(!rows[0].captures.contains_key(CONVENTION_PLACE_CAPTURE));
    // A ruling does not write the engine's row again beside it, nor one that says all is well.
    let mut after = rows;
    resolve(&mut after, &mut [split()], &accept("par"));
    assert_eq!(wrong(&after), BOTH[..1], "{after:?}");
    let mut c = split();
    c.options[1] = way("seq", 0, &[]);
    c.options[2].count = Some(1);
    after.retain(|f| f.path == "b.ts");
    resolve(&mut after, &mut [c], &accept("par"));
    assert_eq!(after.len(), 1, "{after:?}");

    let mut next_line = check.clone();
    next_line.line = 10;
    assert_eq!(collapse(next_line).len(), 2);
    let mut other_rule = check.clone();
    other_rule.rule_id = "ACME-MAIL-1".into();
    assert_eq!(collapse(other_rule).len(), 2);
    let mut asks = check;
    asks.needs_review = true;
    let both_held = collapse(asks);
    assert!(both_held.iter().all(|f| f.needs_review), "{both_held:?}");
}
