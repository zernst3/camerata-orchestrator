//! #1642: the two waiting rules as the finder gets them, from the shipped rule library.
//!
//! What this proves: the finder is asked the right question (the checklist holds both rules, each
//! line of the brief, the severity guide and the options), and a report under either rule stays a
//! problem of that rule. What it does not prove: how well a real model judges the code. The agent
//! here is the scripted stand-in, which cites the planted places and calls the twins clean.

use super::*;
use crate::ai_audit::agent_finder::reply::FINDER_PROBLEM_CAPTURE;
use crate::onboard::Finding;

const SLOW: &str = "ARCH-SLOW-WORK-OUT-OF-REQUEST-1";
const PARALLEL: &str = "ARCH-PARALLEL-INDEPENDENT-1";
const RAILS: &str = "RUBY-RAILS-BACKGROUND-JOBS-1";
const GO_TIMEOUTS: &str = "GO-WEB-HANDLER-TIMEOUTS-1";
const NPLUSONE: &str = "SQL-DB-NPLUSONE-1";
const FLOATING: &str = "JAVASCRIPT-TYPESCRIPT-NO-FLOATING-PROMISES-1";
const OPTIMIZE: &str = "SPIRIT-OPTIMIZE-1";
const SEQUENTIAL: &str = "independent-concurrent-calls-in-any-code-path-ar";
const TOGETHER: &str =
    "independent-concurrent-calls-in-any-code-path-run-in-parallel-not-sequentially";

const JS: &str = include_str!("../../../../../tests/fixtures/waiting_rules/cases.js.txt");
const OTHER: &str = include_str!("../../../../../tests/fixtures/waiting_rules/cases.other.txt");
const PY: &str = include_str!("../../../../../tests/fixtures/waiting_rules/cases.py.txt");

/// One case of the fixture: a small file, the rule it is about, whether the rule reports it, the
/// words of the rule that decide it and the line they decide on.
#[derive(Debug, Clone)]
struct Case {
    path: String,
    rule: &'static str,
    planted: bool,
    phrase: String,
    line: usize,
    code: String,
    text: String,
}

impl Case {
    fn settled_here(&self) -> bool {
        !self.phrase.contains("not determined") && self.phrase != "one database query for each row"
    }
}

/// The cases of a fixture file: each starts with
/// `//// path | slow or parallel | planted or clean | the rule's words | the line of code`.
fn cases(fixture: &str) -> Vec<Case> {
    fixture
        .split("//// ")
        .skip(1)
        .map(|block| {
            let (head, text) = block.split_once('\n').expect("a header line");
            let part: Vec<&str> = head.splitn(5, " | ").collect();
            let [path, rule, verdict, phrase, code] = part[..] else {
                panic!("a case header has five parts: {head}");
            };
            let line = text
                .lines()
                .position(|l| l.trim() == code)
                .unwrap_or_else(|| panic!("{path}: the line is not in the file: {code}"))
                + 1;
            Case {
                path: path.to_string(),
                rule: match rule {
                    "slow" => SLOW,
                    "parallel" => PARALLEL,
                    other => panic!("{path}: unknown rule {other}"),
                },
                planted: match verdict {
                    "planted" => true,
                    "clean" => false,
                    other => panic!("{path}: unknown verdict {other}"),
                },
                phrase: phrase.to_string(),
                line,
                code: code.to_string(),
                text: text.to_string(),
            }
        })
        .collect()
}

fn files_of(cases: &[Case]) -> Vec<(String, String)> {
    cases
        .iter()
        .map(|c| (c.path.clone(), c.text.clone()))
        .collect()
}

async fn library() -> camerata_rules::RuleSet {
    let (set, errors) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    set
}

/// The library's rules as a scan with no saved choice sends them: the default directive and the
/// declared scope.
fn asked(library: &camerata_rules::RuleSet, ids: &[&str]) -> Vec<AuditRule> {
    let pairs: Vec<(String, String)> = ids
        .iter()
        .map(|id| {
            let rule = library
                .get_by_id(id)
                .unwrap_or_else(|| panic!("{id} is not in the library"));
            let option = rule.resolved_option(None).expect("a default option");
            ((*id).to_string(), option.directive.clone())
        })
        .collect();
    crate::scan_routing::audit_rules(&pairs, Some(library))
}

/// Records the checklist the finder was handed, then plays the script.
struct Spy {
    inner: ScriptedAgent,
    checklists: std::sync::Mutex<Vec<String>>,
}

impl Spy {
    fn new(script: Vec<ScriptStep>) -> Self {
        Self {
            inner: ScriptedAgent::new(script),
            checklists: std::sync::Mutex::default(),
        }
    }

    /// The one checklist of a one piece run.
    fn checklist(&self) -> String {
        let seen = self.checklists.lock().unwrap();
        assert_eq!(seen.len(), 1, "one piece");
        seen[0].clone()
    }
}

#[async_trait::async_trait]
impl PieceAgent for Spy {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let text = room
            .read_plain("_camerata/checklist.md", 1, usize::MAX)
            .map(|r| r.text)
            .unwrap_or_default();
        self.checklists.lock().unwrap().push(text);
        self.inner.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.inner.follow_up(room, prior, turn, limits).await
    }

    fn release(&self, handle: &super::super::super::ConversationHandle) {
        self.inner.release(handle);
    }
}

/// One rule's block of the checklist, from its heading to the next.
fn block<'a>(checklist: &'a str, rule: &str) -> &'a str {
    let from = checklist
        .find(&format!("\n## {rule}: "))
        .unwrap_or_else(|| panic!("{rule} is not on the checklist: {checklist}"));
    let rest = &checklist[from + 1..];
    rest.find("\n## ").map_or(rest, |end| &rest[..end])
}

fn listed(checklist: &str, rule: &str) -> bool {
    checklist.contains(&format!("\n## {rule}: "))
}

/// The stand-in's review of `cases`: a problem for each planted case, cited to its rule, and for
/// each rule the option counts (the planted places follow the problem option).
fn review(cases: &[Case], library: &camerata_rules::RuleSet) -> Vec<ScriptStep> {
    let mut problems = Vec::new();
    let mut citations = Vec::new();
    let mut answers = Vec::new();
    for rule in [PARALLEL, SLOW] {
        if !cases.iter().any(|c| c.rule == rule) {
            answers.push(json!({"rule": rule, "answer": "not_applicable",
                "reason": "This part has no such code."}));
            continue;
        }
        let mut numbers = Vec::new();
        for c in cases.iter().filter(|c| c.rule == rule && c.planted) {
            let n = u32::try_from(problems.len() + 1).unwrap();
            problems.push(problem(n, &c.path, c.line, "medium", &c.code));
            citations.push(json!({"n": n, "rule": rule}));
            numbers.push(n);
        }
        let options = &library.get_by_id(rule).expect("in the library").options;
        let id_of = |violates: bool| {
            options
                .iter()
                .find(|o| o.violates == violates)
                .map(|o| o.id.clone())
                .unwrap_or_else(|| panic!("{rule} has no option with violates = {violates}"))
        };
        let bad: Vec<String> = cases
            .iter()
            .filter(|c| c.rule == rule && c.planted)
            .map(|c| format!("{}:{}", c.path, c.line))
            .collect();
        // A place the code doesn't settle, or that another rule covers, follows no option.
        let good: Vec<String> = cases
            .iter()
            .filter(|c| c.rule == rule && !c.planted && c.settled_here())
            .map(|c| format!("{}:{}", c.path, c.line))
            .collect();
        answers.push(json!({
            "rule": rule, "answer": "problems", "problems": numbers,
            "options": [
                {"id": id_of(true), "count": bad.len(), "places": bad},
                {"id": id_of(false), "count": good.len(), "places": good.iter().take(10).collect::<Vec<_>>()}
            ]
        }));
    }
    let paths: Vec<(&str, usize)> = cases
        .iter()
        .map(|c| (c.path.as_str(), c.text.lines().count()))
        .collect();
    full_script(&paths, problems, citations, answers)
}

/// Rows that name a problem of `rule` (never the information rows).
fn problems_of<'a>(rows: &'a [Finding], rule: &str) -> Vec<&'a Finding> {
    rows.iter()
        .filter(|f| {
            f.rule_id.eq_ignore_ascii_case(rule)
                && matches!(
                    f.kind,
                    None | Some(FindingKind::Defect | FindingKind::Deviation(_))
                )
        })
        .collect()
}

async fn the_cases_are_asked_about_and_reported(fixture: &str) {
    let library = library().await;
    let cases = cases(fixture);
    let spy = Spy::new(review(&cases, &library));
    let (rows, _, _, failed, _, _) = run_with(
        &spy,
        &files_of(&cases),
        &asked(&library, &[PARALLEL, SLOW]),
        &library,
        &options(),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    // The text sent: the words that decide each case are in its rule's block.
    let checklist = spy.checklist();
    for c in &cases {
        let block = block(&checklist, c.rule);
        // The checklist wraps a very long line, so the words can stand on two lines.
        let words = block.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            words.contains(&c.phrase),
            "{}: the finder is not told {:?}: {block}",
            c.path,
            c.phrase
        );
    }
    for rule in [PARALLEL, SLOW] {
        let block = block(&checklist, rule);
        assert!(block.contains("Severity: at most medium"), "{block}");
        for option in &library.get_by_id(rule).unwrap().options {
            let mark = if option.violates {
                " (ALWAYS WRONG)"
            } else {
                ""
            };
            assert!(
                block.contains(&format!("- {}{mark}: {}", option.id, option.label)),
                "{block}"
            );
        }
        // Each planted place is one problem of its rule and no twin is.
        let mut expected: Vec<(String, usize)> = cases
            .iter()
            .filter(|c| c.rule == rule && c.planted)
            .map(|c| (c.path.clone(), c.line))
            .collect();
        expected.sort();
        if rule == PARALLEL || fixture != OTHER {
            assert!(expected.len() >= 3, "{rule}: the fixture plants cases");
        }
        let mut got: Vec<(String, usize)> = problems_of(&rows, rule)
            .iter()
            .map(|f| (f.path.clone(), f.line))
            .collect();
        got.sort();
        assert_eq!(got, expected, "{rule}: {rows:?}");
        for f in problems_of(&rows, rule) {
            let severity = crate::severity_bounds::bounded_severity(f, Some(&library));
            assert!(matches!(severity.as_str(), "low" | "medium"), "{severity}");
        }
    }
}

#[tokio::test]
async fn every_javascript_case_is_asked_about_and_reported_and_no_twin_is() {
    the_cases_are_asked_about_and_reported(JS).await;
}

#[tokio::test]
async fn every_python_case_is_asked_about_and_reported_and_no_twin_is() {
    the_cases_are_asked_about_and_reported(PY).await;
}

/// Go, C# and Rust, each with the fix the rule prints for it and the calls that share a transaction
/// or a session.
#[tokio::test]
async fn every_go_csharp_and_rust_case_is_asked_about_and_reported_and_no_twin_is() {
    the_cases_are_asked_about_and_reported(OTHER).await;
}

/// The code after each of our fixes, and every other correct way, gives no row under any
/// deterministic check of the library. The finder's half of "silent with all rules on" needs a real
/// model and is left to the real runs.
#[test]
fn no_correct_case_is_reported_by_any_deterministic_check() {
    let ids: Vec<&'static str> = camerata_checks::arch_checker::all_checkers()
        .iter()
        .flat_map(|c| c.rule_ids().to_vec())
        .collect();
    let armed: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert!(armed.len() > 20);
    let mut seen = 0;
    let mut reported: Vec<String> = Vec::new();
    for c in [JS, PY, OTHER].into_iter().flat_map(cases) {
        if c.planted {
            continue;
        }
        seen += 1;
        let file = vec![(c.path.clone(), c.text.clone())];
        let mut rows = crate::onboard::audit_files(REPO, &file);
        rows.extend(crate::onboard::audit_architectural(
            REPO,
            &file,
            &armed,
            camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
        ));
        // One file alone is imported by nothing: that says nothing about a whole app.
        rows.retain(|f| f.rule_id != "ARCH-DEAD-CODE-1");
        reported.extend(
            rows.iter()
                .map(|f| format!("{}: {} {}", c.path, f.rule_id, f.detail)),
        );
    }
    assert!(reported.is_empty(), "{reported:#?}");
    assert!(seen > 70, "{seen}");
}

/// The two languages plant the same cases, so neither tests less than the other.
#[test]
fn both_languages_hold_the_same_cases() {
    // One case rests on the way each language has to wait for all calls.
    let shape = |fixture: &str| -> Vec<(&'static str, bool, String)> {
        cases(fixture)
            .into_iter()
            .map(|c| {
                let phrase = c
                    .phrase
                    .replace("a TaskGroup in Python", "Promise.all in JavaScript");
                (c.rule, c.planted, phrase)
            })
            .collect()
    };
    assert_eq!(shape(JS), shape(PY));
    let slow_planted = cases(JS)
        .iter()
        .filter(|c| c.rule == SLOW && c.planted)
        .count();
    assert!(slow_planted >= 5, "one for each line the brief reports");
}

/// The point of #1642 for the parallel rule: an app where every call waits in line has a problem,
/// not a habit. Before, the same answers gave a "convention observed" row and the finder's rows
/// left the rule.
#[tokio::test]
async fn an_app_where_every_call_waits_in_line_has_a_problem_not_a_habit() {
    let library = library().await;
    let cases: Vec<Case> = cases(JS)
        .into_iter()
        .filter(|c| c.rule == PARALLEL && c.planted)
        .collect();
    let places: Vec<String> = cases
        .iter()
        .map(|c| format!("{}:{}", c.path, c.line))
        .collect();
    let paths: Vec<(&str, usize)> = cases
        .iter()
        .map(|c| (c.path.as_str(), c.text.lines().count()))
        .collect();
    let script = |problems: Vec<Value>, citations: Vec<Value>, answer: Value| {
        full_script(&paths, problems, citations, vec![answer])
    };
    let options_json = json!([
        {"id": SEQUENTIAL, "count": places.len(), "places": places},
        {"id": TOGETHER, "count": 0, "places": []}
    ]);

    // The finder wrote the problems: they stay under the rule.
    let written: Vec<Value> = cases
        .iter()
        .zip(1..)
        .map(|(c, n)| problem(n, &c.path, c.line, "medium", &c.code))
        .collect();
    let numbers: Vec<usize> = (1..=cases.len()).collect();
    let cited: Vec<Value> = numbers
        .iter()
        .map(|n| json!({"n": n, "rule": PARALLEL}))
        .collect();
    let spy = Spy::new(script(
        written,
        cited,
        json!({"rule": PARALLEL, "answer": "problems", "problems": numbers,
               "options": options_json}),
    ));
    let rules = asked(&library, &[PARALLEL]);
    let (rows, _, _, failed, _, _) =
        run_with(&spy, &files_of(&cases), &rules, &library, &options()).await;
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(
        kinds_of(&rows, PARALLEL),
        vec!["defect"; cases.len()],
        "{rows:?}"
    );
    assert!(rows
        .iter()
        .all(|f| f.captures.contains_key(FINDER_PROBLEM_CAPTURE)));

    // The finder only counted: the engine still writes one problem, and never a convention row.
    let first = &cases[0];
    let spy = Spy::new(script(
        vec![],
        vec![],
        json!({"rule": PARALLEL, "answer": "clean",
               "places": [{"path": first.path, "line": first.line}],
               "options": options_json}),
    ));
    let (rows, ..) = run_with(&spy, &files_of(&cases), &rules, &library, &options()).await;
    assert_eq!(kinds_of(&rows, PARALLEL), vec!["defect"], "{rows:?}");
    let row = problems_of(&rows, PARALLEL)[0];
    assert_eq!(
        crate::severity_bounds::bounded_severity(row, Some(&library)),
        "medium",
        "the engine's own `high` is held to the rule's maximum"
    );
}

/// The smoke test of #1642: a sign up address that sends the welcome email before it answers.
#[tokio::test]
async fn a_sign_up_that_sends_the_email_first_is_one_finding_whose_fix_moves_it_out() {
    let library = library().await;
    let signup: Vec<Case> = cases(JS)
        .into_iter()
        .filter(|c| c.path == "app/api/signup/route.js")
        .collect();
    let c = &signup[0];
    let spy = Spy::new(full_script(
        &[(c.path.as_str(), c.text.lines().count())],
        vec![problem(1, &c.path, c.line, "medium", &c.code)],
        vec![json!({"n": 1, "rule": SLOW})],
        vec![json!({"rule": SLOW, "answer": "problems", "problems": [1]})],
    ));
    let (rows, _, _, failed, _, _) = run_with(
        &spy,
        &files_of(&signup),
        &asked(&library, &[SLOW]),
        &library,
        &options(),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    let found = problems_of(&rows, SLOW);
    assert_eq!(found.len(), 1, "{rows:?}");
    let fix = crate::report_export::resolve_fix(SLOW, Some(&library), found[0], None)
        .expect("the rule has a fix");
    assert!(
        fix.contains("out of the request") && fix.contains("app/api/signup/route.js"),
        "{fix}"
    );
}

/// One place, one finding (#1707, lists B1 and E): where a neighbor covers the same place too, a
/// problem cited to both is one row of the neighbor, in whichever order the finder cites them.
#[tokio::test]
async fn a_place_a_neighbor_covers_is_one_row_of_the_neighbor_in_either_order() {
    let library = library().await;
    let dashboard = cases(JS)
        .into_iter()
        .find(|c| c.path == "app/dashboard/page.js")
        .expect("the dashboard case");
    // Each framework's own rule on loading related records speaks before the general one.
    let of_a_framework = [
        ("RUBY-RAILS-EAGER-LOAD-1", "app/models/report.rb", "orders.each { |order| puts order.items.count }\n"),
        ("GO-GORM-NO-N-PLUS-ONE-1", "store/orders.go", "for i := range orders { db.Find(&orders[i].Items) }\n"),
        ("JAVA-SPRING-NO-NPLUS1-FETCH-JOIN-1", "src/Orders.java", "orders.forEach(order -> order.getItems().size());\n"),
        ("CSHARP-EFCORE-NO-NPLUS1-1", "Orders.cs", "foreach (var order in orders) order.Items = db.Items.Where(i => i.OrderId == order.Id).ToList();\n"),
    ]
    .map(|(rule, path, text)| (NPLUSONE, rule, path, 1, text));
    for (ours, neighbor, path, line, text) in [
        (
            OPTIMIZE,
            PARALLEL,
            dashboard.path.as_str(),
            dashboard.line,
            dashboard.text.as_str(),
        ),
        (
            PARALLEL,
            NPLUSONE,
            "server/orders.js",
            4,
            "app.get('/orders', async (req, res) => {
  const orders = await db.order.findMany({ take: 50 });
  for (const order of orders) {
    order.items = await db.item.findMany({ where: { orderId: order.id } });
  }
  res.json(orders);
});
",
        ),
        (
            SLOW,
            RAILS,
            "app/controllers/signups_controller.rb",
            4,
            RAILS_CONTROLLER,
        ),
        (
            SLOW,
            FLOATING,
            "app/api/join/route.ts",
            3,
            "export async function POST(request: Request) {
  const user = await createUser(await request.json());
  sendWelcome(user);
  return Response.json({ id: user.id }, { status: 201 });
}
",
        ),
        (
            SLOW,
            GO_TIMEOUTS,
            "internal/http/reports.go",
            3,
            "func (s *Server) CreateReport(w http.ResponseWriter, r *http.Request) {
	order := s.orders.Find(r.Context(), r.PathValue(\"id\"))
	s.mailer.Send(r.Context(), renderReport(order))
	w.WriteHeader(http.StatusCreated)
}
",
        ),
    ]
    .into_iter()
    .chain(of_a_framework)
    {
        let files = vec![
            (path.to_string(), text.to_string()),
            (
                "web/ok.js".to_string(),
                "export const ok = true;\n".to_string(),
            ),
        ];
        let code = text.lines().nth(line - 1).unwrap().trim();
        for order in [[ours, neighbor], [neighbor, ours]] {
            let agent = ScriptedAgent::new(full_script(
                &[(path, text.lines().count()), ("web/ok.js", 1)],
                vec![problem(1, path, line, "medium", code)],
                order
                    .iter()
                    .map(|rule| json!({"n": 1, "rule": rule}))
                    .collect(),
                order
                    .iter()
                    .map(|rule| json!({"rule": rule, "answer": "problems", "problems": [1]}))
                    .collect(),
            ));
            let (rows, _, _, failed, _, _) = run_with(
                &agent,
                &files,
                &asked(&library, &order),
                &library,
                &options(),
            )
            .await;
            assert!(failed.is_empty(), "{order:?}: {failed:?}");
            assert_eq!(problems_of(&rows, neighbor).len(), 1, "{order:?}: {rows:?}");
            assert!(problems_of(&rows, ours).is_empty(), "{order:?}: {rows:?}");
            assert_eq!(problems_of(&rows, neighbor)[0].severity, "medium");
        }
    }
}

/// `SPIRIT-OPTIMIZE-1` hands a case over only to a rule the project has. With that rule on, the
/// problem is one row of it; with it off, the problem stays one row of `SPIRIT-OPTIMIZE-1`, also
/// when the finder names the missing rule. So no place goes quiet. For each rule it names, cited in
/// either order.
#[tokio::test]
async fn the_optimize_rule_speaks_itself_where_the_rule_it_names_is_off() {
    let library = library().await;
    let text = "export async function orders(userId) {
  const rows = await db.order.findMany({ where: { userId } });
  return rows;
}
";
    let files = vec![("src/orders.js".to_string(), text.to_string())];
    let code = "const rows = await db.order.findMany({ where: { userId } });";
    let directive = asked(&library, &[OPTIMIZE])[0].directive.clone();
    let named: Vec<&str> = [
        PARALLEL,
        NPLUSONE,
        "SQL-DB-INDEX-1",
        "SQL-DB-INDEX-2",
        "ARCH-HOT-READ-CACHE-1",
    ]
    .into_iter()
    .filter(|id| directive.contains(id))
    .collect();
    assert_eq!(named.len(), 5, "{directive}");
    for id in named {
        for order in [[OPTIMIZE, id], [id, OPTIMIZE]] {
            for on in [true, false] {
                let on_the_list: Vec<&str> =
                    order.iter().copied().filter(|r| on || *r != id).collect();
                let agent = ScriptedAgent::new(full_script(
                    &[("src/orders.js", 4)],
                    vec![problem(1, "src/orders.js", 2, "low", code)],
                    order
                        .iter()
                        .map(|rule| json!({"n": 1, "rule": rule}))
                        .collect(),
                    on_the_list
                        .iter()
                        .map(|rule| json!({"rule": rule, "answer": "problems", "problems": [1]}))
                        .collect(),
                ));
                let (rows, _, _, failed, _, _) = run_with(
                    &agent,
                    &files,
                    &asked(&library, &on_the_list),
                    &library,
                    &options(),
                )
                .await;
                assert!(failed.is_empty(), "{order:?} on={on}: {failed:?}");
                let (speaks, silent) = if on { (id, OPTIMIZE) } else { (OPTIMIZE, id) };
                assert_eq!(
                    problems_of(&rows, speaks).len(),
                    1,
                    "{order:?} on={on}: {rows:?}"
                );
                assert!(
                    problems_of(&rows, silent).is_empty(),
                    "{order:?} on={on}: {rows:?}"
                );
            }
        }
    }
}

/// In the shipped library no rule that is only our own opinion can take a place from a rule with a
/// source: every such pair, cited in either order. A rule that reports nothing leads no other rule
/// and is left out here.
#[tokio::test]
async fn no_policy_rule_of_the_library_leads_a_rule_with_a_source() {
    use crate::ai_audit::agent_finder::{checklist, reply::citation_map};
    let library = library().await;
    let ids: Vec<&str> = library.iter().map(|r| r.id.0.as_str()).collect();
    let rules: Vec<AuditRule> = ids.iter().map(|id| AuditRule::new(*id, "d")).collect();
    // One file of each routed language, so every rule is on the list.
    let files: Vec<(String, String)> = [
        "rs", "js", "py", "go", "java", "kt", "rb", "php", "cs", "swift", "cpp", "sql",
    ]
    .iter()
    .map(|ext| (format!("src/a.{ext}"), "x\n".to_string()))
    .collect();
    let list = checklist::build(&rules, &library, &files, false);
    assert_eq!(list.rules.len(), ids.len(), "every rule is listed");
    let (opinions, sourced): (Vec<_>, Vec<_>) = list
        .rules
        .iter()
        .filter(|r| !r.note_only)
        .partition(|r| r.policy);
    assert!(opinions.iter().any(|r| r.id == OPTIMIZE));
    assert!(opinions.len() > 10 && sourced.len() > 300);
    for opinion in &opinions {
        for other in &sourced {
            let cite = |rule: &str| checklist::Citation {
                problem: 1,
                rule: rule.to_string(),
                severity: None,
                named_fault: false,
            };
            let both = [cite(&opinion.id), cite(&other.id)];
            assert_eq!(
                citation_map(&list, &both, &[])[&1][0],
                other.id,
                "{} takes a place from {}",
                opinion.id,
                other.id
            );
        }
    }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The unsafe fix the PO named: a check of who is asking stays in front, and only what comes after
/// it runs together. The case where three reads follow the check is reported at the reads.
#[tokio::test]
async fn the_fix_keeps_the_check_of_the_caller_in_front() {
    let library = library().await;
    for fixture in [JS, PY] {
        let after_the_check = cases(fixture)
            .into_iter()
            .find(|c| c.planted && c.phrase == "always finishes before the calls it protects")
            .expect("three reads after the check are planted");
        let check = after_the_check
            .text
            .lines()
            .position(|l| l.contains("requireUser") || l.contains("require_user"))
            .expect("the check is in the case")
            + 1;
        assert!(check < after_the_check.line, "the finding starts after it");
    }
    for option in &library.get_by_id(PARALLEL).unwrap().options {
        let fix = option.remediation.as_deref().unwrap();
        assert!(
            one_line(fix).contains(
                "Whatever has to be true before the next step runs stays in front: a check of the caller"
            ),
            "{fix}"
        );
    }
}

/// An app that uses two correct ways side by side is right: both ways are the same option, so
/// there is no departure from the more common one.
#[tokio::test]
async fn an_app_that_mixes_two_correct_ways_has_no_problem() {
    let library = library().await;
    for fixture in [JS, PY] {
        let mixed: Vec<Case> = cases(fixture)
            .into_iter()
            .filter(|c| !c.planted && c.settled_here())
            .collect();
        for (rule, ways) in [
            (
                SLOW,
                [
                    "Sending email or messages",
                    "the platform's own background task",
                ],
            ),
            (
                PARALLEL,
                [
                    "A page or a request handler that somebody waits for",
                    "started first and awaited afterwards",
                ],
            ),
        ] {
            for way in ways {
                assert!(
                    mixed.iter().any(|c| c.rule == rule && c.phrase == way),
                    "{rule}: the app uses {way}"
                );
            }
        }
        let paths: Vec<(&str, usize)> = mixed
            .iter()
            .map(|c| (c.path.as_str(), c.text.lines().count()))
            .collect();
        let answers = [PARALLEL, SLOW]
            .into_iter()
            .map(|rule| {
                let good = library
                    .get_by_id(rule)
                    .and_then(|r| r.default_option.clone())
                    .unwrap();
                let places: Vec<&Case> = mixed.iter().filter(|c| c.rule == rule).collect();
                json!({
                    "rule": rule, "answer": "clean",
                    "places": [{"path": places[0].path, "line": places[0].line}],
                    "options": [{
                        "id": good, "count": places.len(),
                        "places": places.iter().take(10)
                            .map(|c| format!("{}:{}", c.path, c.line)).collect::<Vec<_>>()
                    }]
                })
            })
            .collect();
        let agent = ScriptedAgent::new(full_script(&paths, vec![], vec![], answers));
        let (rows, _, _, failed, _, _) = run_with(
            &agent,
            &files_of(&mixed),
            &asked(&library, &[PARALLEL, SLOW]),
            &library,
            &options(),
        )
        .await;
        assert!(failed.is_empty(), "{failed:?}");
        for rule in [PARALLEL, SLOW] {
            assert_eq!(
                kinds_of(&rows, rule),
                vec!["convention_observed"],
                "{rows:?}"
            );
        }
    }
}

const RAILS_CONTROLLER: &str = "class SignupsController < ApplicationController
  def create
    user = User.create!(signup_params)
    WelcomeMailer.with(user: user).welcome.deliver_now
    render json: { id: user.id }, status: :created
  end
end
";

fn rails_files() -> Vec<(String, String)> {
    [
        (
            "Gemfile",
            "source 'https://rubygems.org'\ngem 'rails', '~> 8.0'\n",
        ),
        ("app/controllers/signups_controller.rb", RAILS_CONTROLLER),
        (
            "config/routes.rb",
            "Rails.application.routes.draw do\n  resources :signups, only: :create\nend\n",
        ),
        (
            "config/database.yml",
            "production:\n  adapter: postgresql\n",
        ),
    ]
    .into_iter()
    .map(|(p, t)| (p.to_string(), t.to_string()))
    .collect()
}

/// The rules a project picks by itself hold the general rule and not the parked Rails one, so on a
/// Rails sample the general rule is asked and reports.
#[tokio::test]
async fn on_a_rails_sample_the_general_rule_is_asked_and_reports() {
    let library = library().await;
    let files = rails_files();
    let paths: Vec<(&str, usize)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.lines().count()))
        .collect();
    let spy = Spy::new(full_script(
        &paths,
        vec![problem(
            1,
            "app/controllers/signups_controller.rb",
            4,
            "medium",
            "WelcomeMailer.with(user: user).welcome.deliver_now",
        )],
        vec![json!({"n": 1, "rule": SLOW})],
        vec![json!({"rule": SLOW, "answer": "problems", "problems": [1]})],
    ));
    let (rows, _, _, failed, _, _) = run_with(
        &spy,
        &files,
        &asked(&library, &[SLOW]),
        &library,
        &options(),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    let checklist = spy.checklist();
    assert!(listed(&checklist, SLOW), "{checklist}");
    assert_eq!(problems_of(&rows, SLOW).len(), 1, "{rows:?}");
}

/// A project can still pick the parked Rails rule by hand. Both are asked then, and a problem cited
/// to both is one row, of the Rails rule.
#[tokio::test]
async fn the_rails_rule_picked_by_hand_and_the_general_one_give_one_row() {
    let library = library().await;
    let files = rails_files();
    let paths: Vec<(&str, usize)> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.lines().count()))
        .collect();
    let spy = Spy::new(full_script(
        &paths,
        vec![problem(
            1,
            "app/controllers/signups_controller.rb",
            4,
            "medium",
            "WelcomeMailer.with(user: user).welcome.deliver_now",
        )],
        vec![
            json!({"n": 1, "rule": SLOW}),
            json!({"n": 1, "rule": RAILS}),
        ],
        vec![
            json!({"rule": SLOW, "answer": "problems", "problems": [1]}),
            json!({"rule": RAILS, "answer": "problems", "problems": [1]}),
        ],
    ));
    let (rows, _, _, failed, _, _) = run_with(
        &spy,
        &files,
        &asked(&library, &[SLOW, RAILS]),
        &library,
        &options(),
    )
    .await;
    assert!(failed.is_empty(), "{failed:?}");
    let checklist = spy.checklist();
    assert!(
        listed(&checklist, SLOW) && listed(&checklist, RAILS),
        "{checklist}"
    );
    assert_eq!(problems_of(&rows, RAILS).len(), 1, "{rows:?}");
    assert!(problems_of(&rows, SLOW).is_empty(), "{rows:?}");
}

/// Ruby without Rails is asked the general rule as well.
#[tokio::test]
async fn ruby_without_rails_is_asked_the_general_rule() {
    let library = library().await;
    let rule = asked(&library, &[SLOW]).remove(0);
    for (path, text) in [
        (
            "app.rb",
            "require 'sinatra'\npost('/signup') { Mail.deliver { to params[:email] } }\n",
        ),
        (
            "handler.rb",
            "def lambda_handler(event:, context:)\n  send_welcome(event)\nend\n",
        ),
    ] {
        let files = vec![(path.to_string(), text.to_string())];
        assert_eq!(
            crate::scan_routing::files_for_rule(&rule, true, &files).len(),
            1,
            "{path}"
        );
    }
}

/// What #1642 does to a project that had chosen an option it removed. The choice is read as no
/// choice: the rule's default is the standard, never the name of an option that is gone (which
/// made every place a departure from nothing).
#[tokio::test]
async fn a_saved_choice_of_a_removed_option_is_read_as_no_choice() {
    let library = library().await;
    for gone in [
        "concurrency-strategy-is-decided-case-by-case-at",
        "the-slower-independent-calls-are-fired-in-the-ba",
    ] {
        let saved = HashMap::from([(PARALLEL.to_string(), gone.to_string())]);
        let alternatives =
            crate::onboard::build_rule_alternatives(&library, [PARALLEL].into_iter(), &saved);
        assert_eq!(
            alternatives[0].selected_option_id.as_deref(),
            Some(TOGETHER),
            "{gone}"
        );
    }
    // A choice that is still offered is untouched.
    let saved = HashMap::from([(PARALLEL.to_string(), SEQUENTIAL.to_string())]);
    let alternatives =
        crate::onboard::build_rule_alternatives(&library, [PARALLEL].into_iter(), &saved);
    assert_eq!(
        alternatives[0].selected_option_id.as_deref(),
        Some(SEQUENTIAL)
    );
}

/// The operator is told about a saved choice whose meaning changed, and about no other.
#[tokio::test]
async fn a_saved_choice_whose_meaning_changed_is_said_on_the_run() {
    let library = library().await;
    let notes = |chosen: &str| {
        crate::onboard::audit::saved_choice_notes(
            &library,
            [PARALLEL, SLOW].into_iter(),
            &HashMap::from([(PARALLEL.to_string(), chosen.to_string())]),
        )
    };
    let removed = notes("concurrency-strategy-is-decided-case-by-case-at");
    assert_eq!(removed.len(), 1, "{removed:?}");
    assert!(
        removed[0].contains(PARALLEL)
            && removed[0].contains("no longer has")
            && removed[0].contains("\"Calls that do not depend on each other and that someone waits for run together\""),
        "{removed:?}"
    );
    let problem_now = notes(SEQUENTIAL);
    assert_eq!(problem_now.len(), 1, "{problem_now:?}");
    assert!(
        problem_now[0].contains("counts as a problem"),
        "{problem_now:?}"
    );
    assert!(notes(TOGETHER).is_empty(), "a good choice says nothing");
    // A rule that is not part of the run says nothing either.
    let other = crate::onboard::audit::saved_choice_notes(
        &library,
        [SLOW].into_iter(),
        &HashMap::from([(PARALLEL.to_string(), "gone".to_string())]),
    );
    assert!(other.is_empty(), "{other:?}");
}
