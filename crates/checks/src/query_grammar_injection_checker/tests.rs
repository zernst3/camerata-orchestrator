//! What is read as a filter string, and what is never one.

use super::*;

fn view<'a>(files: &'a [(String, String)]) -> RepoView<'a> {
    RepoView {
        spec: "test/repo",
        files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    }
}

fn files(pairs: Vec<(&str, &str)>) -> Vec<(String, String)> {
    pairs
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}

fn rule_hits(vs: &[ArchViolation]) -> Vec<&ArchViolation> {
    vs.iter()
        .filter(|v| v.rule_id == RULE_QUERY_GRAMMAR_INJECTION)
        .collect()
}

// ── positives: PostgREST ────────────────────────────────────────────────

#[test]
fn flags_or_with_template_interpolation_of_request_values() {
    let f = files(vec![(
        "src/api/orders.ts",
        "const { data } = await supabase.from('orders').or(`user_id.eq.${req.query.userId},status.eq.${req.query.status}`);\n",
    )]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].grade, ViolationGrade::Defect);
    // Row Level Security may limit the rows, and the file does not say.
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert_eq!(vs[0].line, 1);
    assert!(vs[0].message.contains("Row Level Security"));
}

#[test]
fn flags_python_or_underscore_with_concatenation() {
    let f = files(vec![(
        "app/orders.py",
        "query = query.or_('status.eq.active,user_id.eq.' + user_id)\n",
    )]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

#[test]
fn flags_filter_with_single_interpolated_argument() {
    let f = files(vec![(
        "src/api/search.ts",
        "const rows = await table.filter(`name.ilike.*${term}*`);\n",
    )]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

// ── positives: Mongo / LDAP ─────────────────────────────────────────────

#[test]
fn flags_mongo_where_interpolation_as_high() {
    let f = files(vec![(
        "src/db/users.js",
        "db.users.find({ $where: `this.name == '${username}'` });\n",
    )]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

#[test]
fn flags_ldap_filter_interpolation_as_high() {
    let f = files(vec![(
        "src/directory/lookup.js",
        "client.search(base, { filter: `(uid=${username})` }, cb);\n",
    )]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

// ── safe twins: bound arguments ─────────────────────────────────────────

#[test]
fn eq_bound_argument_is_never_flagged() {
    // `.eq(` isn't even a scanned method name — a bound value is always safe.
    let f = files(vec![(
        "src/api/orders.ts",
        "const rows = await table.eq('status', status);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn ilike_bound_argument_is_never_flagged() {
    let f = files(vec![(
        "src/api/search.ts",
        "const rows = await table.ilike('name', pattern);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn filter_bound_three_argument_form_is_never_flagged() {
    let f = files(vec![(
        "src/api/orders.ts",
        "const rows = await table.filter('status', 'eq', status);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn or_with_a_static_string_is_never_flagged() {
    let f = files(vec![(
        "src/api/orders.ts",
        "const rows = await table.or('status.eq.active,status.eq.pending');\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn or_with_a_static_template_literal_is_never_flagged() {
    let f = files(vec![(
        "src/api/orders.ts",
        "const rows = await table.or(`status.eq.active,status.eq.pending`);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn parameterized_sql_with_numbered_placeholder_is_never_flagged() {
    let f = files(vec![(
        "src/db/orders.ts",
        "const rows = await db.query('SELECT * FROM orders WHERE id = $1', [orderId]);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn parameterized_sql_via_template_literal_with_no_interpolation_is_never_flagged() {
    let f = files(vec![(
        "src/db/orders.ts",
        "const rows = await db.query(`SELECT * FROM orders WHERE id = $1`, [orderId]);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn array_prototype_filter_callback_is_never_flagged() {
    let f = files(vec![(
        "src/lib/util.ts",
        "const active = items.filter(x => x.status === 'active');\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn array_prototype_find_is_not_scanned_at_all() {
    let f = files(vec![(
        "src/lib/util.ts",
        "const item = items.find(x => x.id === id);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn ldap_search_with_a_static_filter_is_never_flagged() {
    let f = files(vec![(
        "src/directory/lookup.js",
        "client.search(base, { filter: '(uid=service-account)' }, cb);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn mongo_find_without_where_is_never_flagged() {
    let f = files(vec![(
        "src/db/users.js",
        "db.users.find({ status: `${status}` });\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

// ── scoping / hygiene ────────────────────────────────────────────────────

#[test]
fn non_matching_extension_is_not_scoped_in() {
    let f = files(vec![(
        "README.md",
        "table.or(`user_id.eq.${req.query.id}`)\n",
    )]);
    assert!(!crate::arch_checker::checker_applies(
        &QueryGrammarInjectionChecker,
        &f
    ));
}

#[test]
fn vendor_and_build_output_paths_are_skipped() {
    let f = files(vec![
        (
            "node_modules/pkg/index.js",
            "table.or(`user_id.eq.${req.query.id}`)\n",
        ),
        (
            "apps/ui/dist/bundle.js",
            "table.or(`user_id.eq.${req.query.id}`)\n",
        ),
    ]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn ignores_a_line_comment_occurrence() {
    let f = files(vec![(
        "a.ts",
        "// table.or(`user_id.eq.${req.query.id}`); is banned\nconst x = 1;\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn ignores_a_block_comment_occurrence() {
    let f = files(vec![(
        "a.ts",
        "/* table.or(`user_id.eq.${req.query.id}`); */\nconst x = 1;\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn ignores_a_python_hash_comment_occurrence() {
    let f = files(vec![(
        "app.py",
        "# query.or_('status.eq.' + status)\nx = 1\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn empty_file_does_not_panic() {
    let f = files(vec![("a.ts", "")]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn unterminated_call_does_not_panic() {
    let f = files(vec![("a.ts", "table.or(`user_id.eq.${req.query.id}\n")]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn non_ascii_content_does_not_panic() {
    let f = files(vec![(
        "a.ts",
        "// 日本語のコメント\nconst rows = await table.eq('status', status);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn empty_or_call_does_not_panic_or_flag() {
    let f = files(vec![("a.ts", "table.or();\n")]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

// ── mutation-gap tests (the master sequence plan section 2b) ────────

/// The scan gates each checker on its interest globs: if they stopped matching, the checker
/// would silently never run on any repo.
#[test]
fn the_checker_applies_to_every_language_it_reads() {
    for path in [
        "a.ts", "a.tsx", "a.js", "a.jsx", "a.py", "a.go", "a.rb", "a.java", "a.cs",
    ] {
        let f = files(vec![(path, "x\n")]);
        assert!(
            crate::arch_checker::checker_applies(&QueryGrammarInjectionChecker, &f),
            "{path}"
        );
    }
    let f = files(vec![("a.md", "x\n")]);
    assert!(!crate::arch_checker::checker_applies(
        &QueryGrammarInjectionChecker,
        &f
    ));
}

#[test]
fn a_static_plus_join_of_literals_is_never_flagged() {
    let f = files(vec![("a.ts", "table.or('a.eq.1,' + 'b.eq.2');\n")]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn a_template_literal_concatenated_with_a_variable_is_flagged() {
    // Starts with a backtick but is not one template literal: a `+` chain with a variable.
    let f = files(vec![("a.ts", "table.or(`user_id.eq.` + userId);\n")]);
    assert_eq!(
        rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len(),
        1
    );
    // Ends with a backtick but does not start with one.
    let f = files(vec![("a.ts", "table.or(prefix + `.eq.1`);\n")]);
    assert_eq!(
        rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len(),
        1
    );
}

#[test]
fn a_nested_call_in_a_concatenated_argument_does_not_end_the_call_early() {
    let f = files(vec![("a.ts", "table.or(build(x) + ',status.eq.1');\n")]);
    assert_eq!(
        rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).len(),
        1
    );
}

#[test]
fn a_bound_filter_whose_first_argument_has_a_nested_call_is_never_flagged() {
    let f = files(vec![(
        "a.ts",
        "table.filter(col(a) + suffix, 'eq', value);\n",
    )]);
    assert!(rule_hits(&QueryGrammarInjectionChecker.check(&view(&f))).is_empty());
}

#[test]
fn every_call_on_a_line_is_reported() {
    let f = files(vec![("a.ts", "t.filter(`x.${p}`).or(`y.${q}`);\n")]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    let found: Vec<_> = vs.iter().filter_map(|v| v.object.as_deref()).collect();
    assert_eq!(found, ["`x.${p}`", "`y.${q}`"]);
}

#[test]
fn a_mongo_where_value_with_a_nested_call_is_read_whole() {
    let f = files(vec![(
        "a.js",
        "db.users.find({ $where: build(a, b) + userInput });\n",
    )]);
    let hits = QueryGrammarInjectionChecker.check(&view(&f));
    let vs = rule_hits(&hits);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].object.as_deref(), Some("build(a, b) + userInput"));
}
