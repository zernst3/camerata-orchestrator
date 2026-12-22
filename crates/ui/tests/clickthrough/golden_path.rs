//! #1192: the golden path. One click-through that walks the operator's whole client path in order,
//! in real Chrome against the real app and server, from an app with no project to an exported
//! client package: no key, no network, a fixed seed and the zero-token rehearsal's recorded
//! judgments answering every model pass.
//!
//! The path is a list of named step functions, one per step of the issue, run in order by the one
//! test. A step that does not work today is not faked: a clearly marked `STEP MARKER` comment sits
//! where its story adds its own step function and its call. The stories that fill the markers are
//! #1184 (A0 packaged app), #1186 (A3 clone by URL), #1187 (A4 a failed
//! Propose rules), #1188 (A7 crash and resume), #1133 (A8 every major problem decided), #1129 (A9a
//! the client text says "inspection" everywhere), #1159 (A9b a deterministic only inspection
//! exports with no key) and #1189 (A10 open an earlier inspection after a restart).
//!
//! The place src/config/storage.rs:6 holds two critical rules, both held. The path merges the one
//! marked "Possible duplicate" (SEC-NO-VENDOR-TOKEN-1) into its carrier (SEC-NO-HARDCODED-SECRETS-1)
//! at the same place, then Confirms the carrier. That Confirmed is the only one on the path that
//! asks a reason: the place question names the carrier's rule and commits with a typed reason
//! (#1200, fixed by PR 1209). Every other row decides at once.
//!
//! A11 (the low-effort path): every point where the app asks the operator something with no
//! default, needs the docs or waits without saying why is written in [`A11_LOG`]. The test prints
//! the log and the PR lists it; each line becomes a story under #1190.

use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{
    get_json, js_str, made_up_secret, Screen, Seed, SeededProject, Stack, PROJECTS_HOME,
};

/// Settings on the Projects home: the keys and options that apply to every project (the in-project
/// Settings tab is a different screen with its own reads).
const HOME_SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".h1", "Settings"),
    boot_reads: &["/api/credentials"],
};

/// The place that holds two critical rules, one merged into the other, so its Confirmed asks a
/// reason.
const MERGE_PLACE: &str = "src/config/storage.rs:6";
/// The rule the merge folds into its carrier, and the carrier that is then Confirmed by name.
const MERGED_RULE: &str = "SEC-NO-VENDOR-TOKEN-1";
const CARRIER_RULE: &str = "SEC-NO-HARDCODED-SECRETS-1";
/// The reason typed for the carrier's place question.
const CARRIER_REASON: &str = "the literal is a real key and is rotated";

/// The made-up names the path uses. None is a real client.
const PROJECT_NAME: &str = "Example Client Inspection";
const CLIENT_NAME: &str = "Example Client Co";
/// The spend limit the operator types: a client engagement has none by default.
const SPEND_LIMIT: &str = "25";

/// The Anthropic key row on Settings, and its field.
const ANTHROPIC_KEY_ROW: &str = "#credential-row-anthropic_api_key";
const ANTHROPIC_KEY_INPUT: &str = "#credential-input-anthropic_api_key";

/// The one provider read the path makes: saving the key asks for the provider's model list.
const MODEL_LIST_READ: &str = "Anthropic API GET /v1/models (dead address)";

/// The repository the path adds, named by the folder's own git remote.
const REPO: &str = "acme/portal";

/// A11: what the app asked of the operator with no default, what needed the docs and where it
/// waited without saying why, as the path walked it. Each entry names the step it was met in.
pub const A11_LOG: &[&str] = &[
    "Step 1: a 'Want a guided first inspection?' prompt sits above the Projects list on first \
     launch; it asks a question with no default the operator has to answer before the list is \
     clear.",
    "Step 1: a 'Corpus freshness: 23 rule packs have not been confirmed by a sweep yet.' banner \
     shows on every project screen with nothing the operator can do about it.",
    "Step 4: Spend limit (USD) is empty on a client engagement and Start stays off until it is \
     filled; the field says 'no limit' as its hint, and the figure the app suggests is only on \
     the pre-flight after the operator has pressed Inspect.",
    "Step 4: eleven of the proposed rules show 'no alternative chosen yet' in a yellow note the \
     operator is told to ignore ('The inspection will recommend one for you automatically').",
    "Step 5: the pre-flight shows 'Working out the pre-flight...' with no sign of how long it \
     takes, and Start is off the whole time.",
    "Step 5: 'Incomplete: 4 pass(es) or stage(s) did not run' shows after a default client \
     inspection because the repository's own tools are off on a client engagement; the \
     operator has to read each line to learn that this is the safe default, not a failure.",
    "Step 6: fifteen critical rows are held and each needs its own decision: a group Confirm \
     excludes held rows, so the operator merges one and makes fourteen separate decisions with \
     no 'decide all critical' action.",
    "Step 6: Confirmed on the place that holds two critical rules (src/config/storage.rs:6) asks \
     for a reason, where every other Confirmed in the path decides at once; the operator is not \
     told why this one differs.",
];

// ── The seed ──────────────────────────────────────────────────────────────────────────────

#[allow(non_upper_case_globals)]
impl Seed {
    /// An app with no project: the base project is removed through the app's own delete route
    /// after its clone is copied to `local-remote`, the local test remote the path adds as its
    /// repository. No key is saved: the path enters it on Settings (step 2).
    pub const FreshApp: Seed = Seed::variant("base").then(start_with_no_project);
}

fn start_with_no_project(project: &SeededProject) {
    let remote = project.data.join("local-remote");
    let copied = std::process::Command::new("cp")
        .arg("-R")
        .arg(project.clone)
        .arg(&remote)
        .output()
        .expect("cp runs");
    assert!(copied.status.success(), "copying the clone: {copied:?}");
    let id = project.project;
    let deleted = project.post(
        &format!("/api/projects/{id}/delete-all"),
        &json!({ "confirm": "Acme Portal" }),
    );
    assert_eq!(deleted["ok"], true, "{deleted}");
}

// ── The path ──────────────────────────────────────────────────────────────────────────────

/// What a step hands the next one.
struct Path {
    /// The project's id, read from the server once the app has created it.
    project: String,
}

#[test]
fn the_golden_path() {
    let stack = Stack::open_app(Seed::FreshApp);

    step_1_open_a_fresh_app(&stack);
    // STEP MARKER A0 (#1184): the packaged app and its keychain approval. Add
    // `step_0_the_packaged_app` before step 1.
    let path = step_2_settings_and_create_the_project(&stack);
    // A1 (#1185) is step 2: the Anthropic key is entered on Settings.
    step_3_add_a_repository(&stack, &path);
    // STEP MARKER A3 (#1186): add a repository by GitHub URL and clone it in the app. Add it
    // beside step 3.
    step_4_propose_rules_and_set_the_inspection(&stack);
    // STEP MARKER A4 (#1187): a failed Propose rules shows its reason and a Retry. Add it beside
    // step 4.
    step_5_estimate_preflight_and_run(&stack);
    // STEP MARKER A7 (#1188): a crash mid-inspection, then Run what remains. Add it between
    // steps 5 and 6.
    step_6_review_and_decide(&stack, &path);
    // STEP MARKER A8 (#1133): every major problem decided before export; once it lands, step 6
    // asserts the export refusal while one is open. Add it inside step 6. The gate then holds
    // high rows too (PR 1123), so `HELD_BEFORE_MERGE`, the decision counts in step 7 and the
    // "Export blocked: 15 held rows" text change, and `every_critical_and_unsure_decided` is renamed.
    let package = step_7_export_the_client_package(&stack);
    // STEP MARKER A9a (#1129): the client text says "inspection" and never "scan". Add it inside
    // step 7 as asserts on the PDF text (`flat`) and the workbook text.
    // STEP MARKER A9b (#1159): a deterministic only inspection exports with no key. It is a
    // separate no-key test beside this one (this path saves a key), not a step of this path.
    // STEP MARKER A10 (#1189): quit the app, reopen it, open this inspection again and export it
    // again with the same results. Add `step_8_reopen_and_open_the_inspection(&stack, &package)`
    // here; `package` is the first export to compare with.
    let _ = package;

    println!("A11 log ({} points):", A11_LOG.len());
    for line in A11_LOG {
        println!("  {line}");
    }
    stack.assert_no_model_calls_except(&[MODEL_LIST_READ]);
}

/// Step 1: open a fresh app with no project.
fn step_1_open_a_fresh_app(stack: &Stack) {
    // The Projects home is the first screen, with nothing on it to open.
    stack.wait_for_screen(&PROJECTS_HOME);
    stack.wait_text(
        ".project-gate",
        "No projects yet. Create one below to begin.",
    );
    assert_eq!(
        stack.js("T.count('.pg-card')").as_u64(),
        Some(0),
        "a fresh app lists no project: {}",
        stack.page_text()
    );
    let tabs =
        stack.js_string("T.all('.cockpit-nav-tab').map(e => e.textContent.trim()).join('|')");
    assert_eq!(tabs, "Projects|Docs|Settings", "the home nav");
    // The usage meter has spent nothing: 0 tokens, $0.00, 0 calls.
    stack.wait_for(
        "the usage meter to read zero",
        "T.all('.usage-meter .usage-num').map(e => e.textContent.trim()).join('|') === '0|$0.00|0'",
    );
    // The server agrees: no project exists.
    let projects = get_json(&format!("{}/api/projects", stack.server));
    assert_eq!(
        projects.as_array().map(Vec::len),
        Some(0),
        "the server holds no project: {projects}"
    );
}

/// Step 2: Settings shows the keys, then the operator creates a project (a client engagement
/// by default).
fn step_2_settings_and_create_the_project(stack: &Stack) -> Path {
    stack.open_screen(&HOME_SETTINGS);
    // The three key rows on Settings are unset on a fresh app. The Anthropic key is the one a
    // client inspection needs, and it shows with the Chat backend at its default (A1, #1185): the
    // operator types a made-up key and saves it. The OpenRouter and GitHub keys are read, not
    // saved: a save makes the app call out, which the zero-network check refuses. Saving the
    // Anthropic key makes the server read the provider's model list once, which goes to the dead
    // local address and is the one provider read the path allows (see the closing check).
    stack.wait_text(ANTHROPIC_KEY_ROW, "Anthropic API Key");
    assert!(
        stack.text(ANTHROPIC_KEY_ROW).contains("Not set"),
        "the Anthropic key shows Not set on a fresh app: {}",
        stack.text(ANTHROPIC_KEY_ROW)
    );
    let key = made_up_secret(&["sk", "ant", "test"]);
    stack.enter(ANTHROPIC_KEY_INPUT, &key);
    stack.click_in(ANTHROPIC_KEY_ROW, "", ".credentials-save-btn");
    stack.wait_text(ANTHROPIC_KEY_ROW, "Saved: sk-a");
    assert!(
        !stack.page_text().contains(&key),
        "the full key is never shown"
    );
    let creds = get_json(&format!("{}/api/credentials", stack.server));
    assert!(
        creds.as_array().is_some_and(|rows| rows
            .iter()
            .any(|r| r["name"] == "anthropic_api_key" && r["is_set"] == true)),
        "the server holds the saved key: {creds}"
    );
    for row in ["OpenRouter API Key", "GitHub Token"] {
        assert!(
            stack.js_bool(&format!(
                "T.all('.credentials-field-section').some(e => e.innerText.includes({}) && \
                 e.innerText.includes('Not set'))",
                js_str(row)
            )),
            "{row} shows Not set on a fresh app: {}",
            stack.page_text()
        );
    }
    stack.open_screen(&PROJECTS_HOME);

    // Create the project by its name; it opens on the Inspection screen.
    stack.create_project(PROJECT_NAME, &INSPECTION);
    stack.wait_text(".cockpit-nav-tab.on", "Inspection");
    let created = the_project(stack);
    assert_eq!(created["name"], PROJECT_NAME, "{created}");
    let project = created["id"].as_str().expect("an id").to_string();

    // A new project is a client engagement on the Anthropic API: the screen says so.
    stack.wait_text(
        ".inspection-settings",
        "On. Client work runs only on the Anthropic API with Claude models",
    );
    let saved = the_project(stack);
    assert_eq!(saved["client_engagement"], true, "{saved}");

    // The client name is typed once, and saved when the field loses focus.
    stack.enter("#inspection-client-name", CLIENT_NAME);
    stack.key("Tab");
    stack.wait_text(".toast-msg", "Client name saved.");
    let saved = the_project(stack);
    assert_eq!(saved["client_name"], CLIENT_NAME, "{saved}");
    Path { project }
}

/// Step 3: add a repository (a local test remote).
fn step_3_add_a_repository(stack: &Stack, path: &Path) {
    let remote = stack.data.path().join("local-remote");
    stack.script_platform(&json!({ "folders": [remote] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", REPO);
    assert_eq!(
        stack.js("T.count('.onboard-repo-chip-name')").as_u64(),
        Some(1),
        "one repository is listed"
    );
    // It is the project's own: the one the app created in step 2.
    assert_eq!(the_project(stack)["id"], path.project.as_str());
}

/// Step 4: propose rules (recorded answers), see them, and set the inspection settings.
fn step_4_propose_rules_and_set_the_inspection(stack: &Stack) {
    stack.click(".onboard-cta", "Propose rules");
    stack.wait_text(".onboard", "1. Choose rules");
    // The stack of the repository is read and rules are proposed for it.
    stack.wait_text(".onboard", "JavaScript \u{b7} Rust");
    stack.wait_text(".onboard", "19 files scanned");
    // Rules are proposed and ticked: at least one rule id is drawn and at least one box is on.
    let ids = stack
        .js("new Set((T.text('.onboard').match(/\\b[A-Z]+(?:-[A-Z0-9]+)+-\\d+\\b/g) || [])).size");
    assert!(
        ids.as_u64().unwrap_or(0) > 0,
        "at least one proposed rule is shown: {}",
        stack.page_text()
    );
    assert!(
        stack
            .js("T.count('.onboard input[type=checkbox]:checked')")
            .as_u64()
            .unwrap_or(0)
            > 0,
        "at least one proposed rule is ticked"
    );
    assert!(
        stack.js_bool("T.has('.onboard', 'Inspect code against selected rules')"),
        "the inspect button is on screen: {}",
        stack.page_text()
    );
    // The inspection settings: a client engagement has no spend limit until one is typed.
    assert_eq!(
        stack.js_string("document.querySelector('#inspection-spend-limit').value"),
        "",
        "the spend limit has no default"
    );
    stack.enter("#inspection-spend-limit", SPEND_LIMIT);
}

/// Step 5: the estimate and pre-flight, then start the run and watch it finish.
fn step_5_estimate_preflight_and_run(stack: &Stack) {
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    // The estimate, priced for the stages the plan runs.
    stack.wait_text("#inspection-estimate", "Estimated cost");
    stack.wait_text("#inspection-estimate .audit-cost-val", "about $");
    stack.wait_text(".audit-cost-stages", "Finder stage about $");
    // The pre-flight, with its figures, and Start on once it has them.
    stack.wait_for(
        "the pre-flight to count lines above zero",
        "(() => { const m = /Lines: ([\\d,]+)/.exec(T.text('.preflight-panel')); \
         return !!m && Number(m[1].replace(/,/g, '')) > 0; })()",
    );
    stack.wait_text(".preflight-panel", "Files admitted: 19");
    stack.wait_text(
        ".preflight-panel",
        &format!("Spend limit: ${SPEND_LIMIT}.00"),
    );
    stack.wait_text(".preflight-panel", "Warnings: none");
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    let before = stack.mark();
    stack.click("#preflight-start", "Start inspection");
    // The run finishes on the recorded judgments, and says what it cost against the limit.
    stack.wait_text("#review-open", "Review");
    stack.wait_text(".onboard", "Actual cost");
    stack.wait_text(".onboard", &format!("of ${SPEND_LIMIT}.00 approved"));
    stack.wait_text(".onboard", "Coverage");
    stack.wait_text(".onboard", "100.0% (19 of 19 files read)");
    let started: Vec<_> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/audit/start")
        .collect();
    assert_eq!(started.len(), 1, "one inspection was started by the click");
    stack.assert_no_model_calls_except(&[MODEL_LIST_READ]);
}

/// Step 6: review the findings and decide every row the release gate holds.
fn step_6_review_and_decide(stack: &Stack, path: &Path) {
    stack.open_review();
    expand_the_tree(stack);

    // The gate holds the critical rows, and the export says so.
    let strip = stack.strip();
    assert_eq!(
        strip.held, HELD_BEFORE_MERGE,
        "the held count on the strip: {strip:?}"
    );
    assert!(
        stack.js_bool(&format!(
            "T.has('.export-blocked', 'Export blocked: {HELD_BEFORE_MERGE} held rows need a decision')"
        )),
        "the export panel says it is blocked: {}",
        stack.text(".audit-export-panel")
    );

    // Merge the duplicate: the row marked "Possible duplicate" folds into its carrier at the same
    // place, said why. The merge settles that row, so one fewer is held and the strip counts one
    // merged row.
    open_the_row_of(stack, MERGED_RULE, MERGE_PLACE);
    assert!(
        stack.js_bool("T.has('.site-detail', 'Possible duplicate of')"),
        "the row is marked as a possible duplicate: {}",
        stack.text(".site-detail")
    );
    stack.click(".site-detail-merge", "");
    stack.wait_for("the merge form", "T.count('.site-detail-merge-form') === 1");
    stack.enter(".site-detail-merge-form .site-detail-input", MERGE_PLACE);
    stack.wait_for(
        "the carrier among the candidates",
        &format!("T.has('.site-detail-candidate', {})", js_str(CARRIER_RULE)),
    );
    stack.click(".site-detail-candidate", CARRIER_RULE);
    stack.wait_for("the pick", "T.count('.site-detail-candidate.picked') === 1");
    stack.enter(
        ".site-detail-merge-form .queue-reason-input",
        "the same literal is reported by both rules",
    );
    stack.click(".site-detail-merge-form .queue-prompt-commit", "");
    stack.wait_for(
        "the merge to release a held row",
        &format!("T.has('.review-strip', 'Held {}')", HELD_BEFORE_MERGE - 1),
    );
    assert_eq!(stack.strip().merged, 1, "{:?}", stack.strip());

    // Decide the rest, one by one, as the gate requires: every row is Confirmed.
    let mut decided = 0;
    let mut held = HELD_BEFORE_MERGE - 1;
    let mut asked_a_reason: Vec<String> = Vec::new();
    while held > 0 {
        assert!(
            decided < HELD_BEFORE_MERGE - 1,
            "more decisions than held rows: {decided}"
        );
        let open_rows = stack
            .js("T.count('.site-row.row-held:has(.dec-unresolved)')")
            .as_u64()
            .unwrap_or(0);
        let after = stack.press_row(".site-row.row-held:has(.dec-unresolved) .col-loc", "");
        // The pane of the row just picked, not the one of the row decided before it: only the
        // picked row reads Unresolved.
        stack.wait_for(
            "the detail pane of an unresolved row",
            "!!document.querySelector('.site-detail') && \
             /Decision\\s*Unresolved/.test(document.querySelector('.site-detail').innerText)",
        );
        after.wait(stack);
        let place = stack.js_string(
            "(document.querySelector('.site-detail .site-detail-where, .site-detail') || \
             {innerText: ''}).innerText.match(/src\\/[\\w\\/.]+:\\d+/g)?.[0] || ''",
        );
        stack.click(".site-detail-actions .pane-dispose", "Confirmed");
        decided += 1;
        // The row itself reads decided before the next one is picked: a row that still reads
        // Unresolved would be picked again and its Confirmed would change nothing.
        stack.wait_for(
            "the row to read decided or ask its reason",
            &format!(
                "T.count('.queue-reason-input') > 0 || \
                 T.count('.site-row.row-held:has(.dec-unresolved)') < {open_rows}"
            ),
        );
        if stack.js_bool("T.count('.queue-reason-input') > 0") {
            // The carrier's place question: it names the carrier's rule, writes its ruling by
            // name and commits with a typed reason. It is the one place that asks, so a question
            // anywhere else fails the path.
            assert_eq!(
                place, MERGE_PLACE,
                "a reason is asked at a place other than the merged one"
            );
            let question = stack.text(".queue-reason-prompt");
            assert!(
                question.contains(CARRIER_RULE) && !question.contains("writes no rule records"),
                "the place question names the carrier and writes its ruling: {question}"
            );
            asked_a_reason.push(place);
            stack.enter(".queue-reason-input", CARRIER_REASON);
            stack.wait_for(
                "the question to be committable",
                "!document.querySelector('.queue-prompt-commit').disabled",
            );
            stack.click(".queue-prompt-commit", "");
        }
        stack.wait_for(
            "the decided row to read decided",
            &format!("T.count('.site-row.row-held:has(.dec-unresolved)') < {open_rows}"),
        );
        // A decision releases its own row, and a row its carrier decides goes with it.
        stack.wait_for(
            "a held row to be released",
            &format!(
                "(() => {{ const m = /Held (\\d+)/.exec(T.text('.review-strip')); \
                 return (m ? Number(m[1]) : 0) < {held}; }})()"
            ),
        );
        held = stack.strip().held;
        println!("decision {decided}: {held} still held");
    }
    assert_eq!(
        asked_a_reason,
        vec![MERGE_PLACE.to_string()],
        "exactly the merged place asks a reason"
    );
    // Nothing is held and the export is on offer.
    stack.wait_for(
        "the export button",
        "T.count('.export-clear .btn-run') === 1",
    );
    assert_eq!(stack.js("T.count('.export-blocked')").as_u64(), Some(0));
    let strip = stack.strip();
    assert_eq!(strip.held, 0, "{strip:?}");
    assert_eq!(strip.merged, 1, "{strip:?}");
    // The carrier has exactly one live Confirmed record by name, with the typed reason, and the
    // merge record is still live.
    let decisions = get_json(&format!(
        "{}/api/projects/{}/decisions",
        stack.server, path.project
    ));
    let live: Vec<&Value> = decisions["decisions"]
        .as_array()
        .expect("the decisions")
        .iter()
        .filter(|d| d["revoked_at"].is_null())
        .collect();
    assert_eq!(
        live.iter()
            .filter(|d| d["state"] == "confirmed" && d["reason"] == CARRIER_REASON)
            .count(),
        1,
        "one Confirmed with the carrier's reason: {decisions}"
    );
    assert_eq!(
        live.iter()
            .filter(|d| d["state"]["merged_into"].is_string())
            .count(),
        1,
        "the merge record stays live: {decisions}"
    );
}

/// How many rows the gate holds before the merge.
const HELD_BEFORE_MERGE: usize = 15;

/// Open the detail of the row of `rule` at `place` in the opened tree: the rows at one place are
/// tried in turn until the pane's own stack line shows the rule.
fn open_the_row_of(stack: &Stack, rule: &str, place: &str) {
    let rows = stack
        .js(&format!(
            "T.all('.site-row').filter(r => (r.querySelector('.col-loc') || r).textContent.includes({})).length",
            js_str(place)
        ))
        .as_u64()
        .unwrap_or(0);
    for i in 0..rows {
        let after = stack.begin_row_press();
        stack.js(&format!(
            "T.all('.site-row').filter(r => (r.querySelector('.col-loc') || r).textContent.includes({}))[{i}]\
             .querySelector('.col-loc').click()",
            js_str(place)
        ));
        stack.wait_for(
            "the detail pane",
            &format!(
                "T.has('.site-detail .site-detail-where', {})",
                js_str(place)
            ),
        );
        after.wait(stack);
        // The pane's stack line names the row's own rule between two `>`; a carrier's pane also
        // lists the rules that match at its place, so the rule's name alone is not enough.
        if stack.js_bool(&format!(
            "T.has('.site-detail', {})",
            js_str(&format!("> {rule} >"))
        )) {
            return;
        }
    }
    panic!("no row of {rule} at {place}: {}", stack.page_text());
}

/// Read one member of the package as text.
fn member_text(archive: &mut zip::ZipArchive<std::io::Cursor<&Vec<u8>>>, name: &str) -> String {
    use std::io::Read;
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap_or_else(|e| panic!("the package has no {name}: {e}"))
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// The number of records in a CSV text (a quoted field may hold line breaks; the first record is
/// the header and is not counted).
fn csv_records(text: &str) -> usize {
    let (mut quoted, mut records, mut open) = (false, 0usize, false);
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                open = true;
            }
            '\n' if !quoted => {
                if open {
                    records += 1;
                }
                open = false;
            }
            _ => open = true,
        }
    }
    if open {
        records += 1;
    }
    records.saturating_sub(1)
}

/// Step 7: export the client package and check that its members exist and agree on the count of
/// major problems (the Tasks rated critical or high, and the problems under them).
fn step_7_export_the_client_package(stack: &Stack) -> Vec<u8> {
    let bytes = super::export_zip(stack);
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("the export is a zip");
    let names = super::zip_names(&archive);
    for want in [
        "manifest.json",
        "README.txt",
        "json/inspection.json",
        "json/decisions.json",
        "json/all-findings.json",
        "csv/all-findings.csv",
        "csv/tickets.csv",
        "csv/coverage.csv",
    ] {
        assert!(
            names.iter().any(|n| n == want),
            "{want} is in the package: {names:?}"
        );
    }
    let pdf = names
        .iter()
        .find(|n| n.ends_with(".pdf"))
        .expect("a PDF report")
        .clone();
    assert!(
        names.iter().any(|n| n.ends_with(".xlsx")),
        "a workbook: {names:?}"
    );

    // The JSON is the reference: the counts the operator saw come from it.
    let inspection: Value =
        serde_json::from_str(&member_text(&mut archive, "json/inspection.json")).unwrap();
    let counts = &inspection["counts"];
    assert_eq!(counts["tasks"]["total"], 3, "{counts}");
    assert_eq!(counts["tasks"]["by_severity"]["critical"], 2, "{counts}");
    assert_eq!(counts["tasks"]["by_severity"]["high"], 0, "{counts}");
    assert_eq!(counts["problems"]["total"], 17, "{counts}");
    assert_eq!(
        counts["problems"]["by_severity"]["critical"], 14,
        "{counts}"
    );
    assert_eq!(counts["problems"]["by_severity"]["high"], 2, "{counts}");
    assert_eq!(
        counts["review"]["every_critical_and_unsure_decided"], true,
        "{counts}"
    );
    assert_eq!(
        inspection["tasks"].as_array().map(Vec::len),
        Some(3),
        "the task list"
    );
    assert!(
        inspection["coverage"].is_object() || inspection["coverage"].is_array(),
        "the inspection JSON has its coverage: {}",
        inspection["coverage"]
    );
    assert_eq!(inspection["provenance"]["files_scanned"], 19);

    // The decisions file holds what the operator decided: one Confirmed per row the gate held
    // after the merge, and the merge itself.
    let decisions: Value =
        serde_json::from_str(&member_text(&mut archive, "json/decisions.json")).unwrap();
    let decided = decisions
        .as_array()
        .or_else(|| decisions["decisions"].as_array())
        .unwrap_or_else(|| panic!("a decisions list: {decisions}"));
    let confirmed = decided.iter().filter(|d| d["state"] == "confirmed").count();
    let merges: Vec<&Value> = decided
        .iter()
        .filter(|d| d["state"] == "merged_into")
        .collect();
    assert_eq!(
        (confirmed, merges.len(), decided.len()),
        (HELD_BEFORE_MERGE - 1, 1, HELD_BEFORE_MERGE),
        "one Confirmed per held row left after the merge, and the merge: {decisions}"
    );
    // Only the carrier's Confirmed carries a typed reason, and the merge points at it.
    let with_reason: Vec<&Value> = decided
        .iter()
        .filter(|d| d["state"] == "confirmed" && d["has_reason"] == true)
        .collect();
    assert_eq!(
        with_reason.len(),
        1,
        "exactly one Confirmed has a reason: {decisions}"
    );
    assert_eq!(
        with_reason[0]["site_id"], merges[0]["merged_into"],
        "the merge points at the carrier that was Confirmed: {decisions}"
    );

    // Every row appears once in the findings JSON and the findings CSV.
    let findings: Value =
        serde_json::from_str(&member_text(&mut archive, "json/all-findings.json")).unwrap();
    let rows = findings
        .as_array()
        .or_else(|| findings["findings"].as_array())
        .expect("json/all-findings.json holds a list of findings");
    let reference = inspection["findings"]
        .as_array()
        .expect("json/inspection.json holds a list of findings");
    assert_eq!(rows.len(), 19, "the findings JSON");
    assert_eq!(reference.len(), 19, "the inspection JSON's findings");
    assert_eq!(
        csv_records(&member_text(&mut archive, "csv/all-findings.csv")),
        19,
        "the findings CSV"
    );

    // One ticket per Task, named by its id.
    let tickets = member_text(&mut archive, "csv/tickets.csv");
    for task in inspection["tasks"].as_array().unwrap() {
        let id = task["id"].as_str().unwrap();
        assert!(tickets.contains(id), "the tickets CSV has task {id}");
    }
    assert_eq!(csv_records(&tickets), 3, "one ticket per Task");

    // The workbook says the same on its first sheet: 2 critical Tasks, 0 high, 17 problems.
    let start = super::workbook_sheet_rows(&bytes, "Start here");
    assert!(
        start
            .iter()
            .any(|r| r.first().map(String::as_str) == Some("Tasks")
                && r[1..] == ["2", "0", "0", "1", "3"]),
        "the workbook's Tasks by severity row: {start:?}"
    );
    assert!(
        start
            .iter()
            .any(|r| r.first().map(String::as_str) == Some("All problems")
                && r.last().map(String::as_str) == Some("17")),
        "the workbook's problem count: {start:?}"
    );

    // The PDF's cover says the same.
    let mut pdf_bytes = Vec::new();
    {
        use std::io::Read;
        archive
            .by_name(&pdf)
            .unwrap()
            .read_to_end(&mut pdf_bytes)
            .unwrap();
    }
    let pdf_text = pdf_extract::extract_text_from_mem(&pdf_bytes).expect("the PDF has text");
    let flat = pdf_text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        flat.contains("3 Tasks: 2 critical \u{b7} 0 high"),
        "the PDF cover count: {}",
        flat.chars().take(900).collect::<String>()
    );
    assert!(
        flat.contains("Prepared for Example Client Co"),
        "the client name is on the PDF"
    );
    bytes
}

/// The one project the server holds, as the project list gives it.
fn the_project(stack: &Stack) -> Value {
    let projects = get_json(&format!("{}/api/projects", stack.server));
    let list = projects.as_array().expect("the project list");
    assert_eq!(list.len(), 1, "one project: {projects}");
    list[0].clone()
}

/// Open every node of the review tree, one chevron at a time, until the sites are drawn.
fn expand_the_tree(stack: &Stack) {
    for _ in 0..60 {
        let closed = stack
            .js("T.count('.tree-chevron[aria-expanded=\"false\"]')")
            .as_u64()
            .unwrap_or(0);
        if closed == 0 {
            return;
        }
        let drawn = stack
            .js("T.count('.tree-node') + T.count('.site-row')")
            .as_u64()
            .unwrap_or(0);
        stack.js("document.querySelector('.tree-chevron[aria-expanded=\"false\"]').click()");
        stack.wait_for(
            "the node to open",
            &format!("T.count('.tree-node') + T.count('.site-row') > {drawn}"),
        );
    }
    panic!("the review tree did not finish opening");
}
