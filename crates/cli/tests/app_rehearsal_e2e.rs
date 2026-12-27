#![allow(clippy::unwrap_used)]
//! A zero-token rehearsal of a whole inspection through the app's HTTP routes (#568): the
//! command line's rehearsal (`scan_rehearsal_e2e.rs`) played again, on the same fixture with the
//! same scripts, by the routes the app calls, on the real router in process.
//!
//! Every step is a request: save the key, create the project and set it up, point each repository
//! at its folder, propose the rules, pre-flight, plan, start, wait on the job, preview and resume
//! the saved run, read the review and its export gate and export the client package. The model
//! seams are the command line rehearsal's own (the real finder transport over a scripted wire, a
//! scripted model and a fake Message Batches API), handed to the app's job through its
//! `test-support` seams; nothing touches a network or a keychain.
//!
//! What it plays, in order, on one saved run:
//!
//! 1. a 429 burst on a batch submit, and 429s and 529s with a `retry-after` on the finder;
//! 2. a batch that stays "in progress" for many polls;
//! 3. the spend limit the inspection was started with pauses the run;
//! 4. a resume with the limit raised meets a credit error: the run stops;
//! 5. with the credit back, "Run what remains" until the run ends, sealed (a resume under the
//!    saved limit that pauses again is resumed with the limit raised, as the pause asks).
//!
//! The app refuses to start under the plan's projection (#564), and the scripts charge far less
//! than the API prices it projects at, so the rig charges every reply a multiple of its base
//! price: the spend outruns the estimate and the limit pauses the run. No money figure is in the
//! export, so the parity check does not see it. The app cannot force pieces as the command line
//! can, so the small size here is `APP_SMALL`, the command line's small size without forced
//! pieces, played against a command line rehearsal of that same size.
//!
//! It asserts what the command line rehearsal asserts where the app has the same stage: every
//! admitted file reaches a piece, Coverage names every file left out, no problem is lost across
//! the stops and the resumes, the run's spend is exactly the sum of what the scripts reported
//! and the export opens and agrees with the run.
//!
//! Parity: the export the app produces must match, field for field, the export the command line
//! rehearsal produced for the same fixture and scripts (it runs first, in the same test). Only
//! the fields named in [`NORMALIZED`] may differ, each for its reason; anything else that differs
//! is a failure, until #279 merges the two entry functions.
//!
//! Two sizes share one body: a small one in the normal suite, and the full size behind
//! `--ignored` because it takes minutes. Wall time and peak memory are printed, never asserted.

mod rehearsal;
mod workbook_cells;

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata::inspect_cmd::curated_rule_selection;
use camerata_server::ai_audit::agent_finder::run::with_agent_factory_override;
use camerata_server::ai_audit::BatchSeam;
use camerata_server::llm::LlmPort;
use camerata_server::network_wait::with_app_run_model;
use camerata_server::onboard::{ProposedRule, ScanReport};
use camerata_server::AppState;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use rehearsal::{
    expected_tool_findings, on_a_big_stack, rehearse, tool_rows, typst_available, zero_token_env,
    CliRehearsal, Faults, MemorySampler, Rig, Scale, APP_SMALL, APP_SMALL_FAULTS, FULL,
    FULL_FAULTS,
};

/// The client the inspection is for, as the command line rehearsal names it.
const CLIENT: &str = "Example Client Ltd";

/// A key that is saved in the app so the run resolves the API backend. The scripted seams answer
/// every call; this key never leaves the process.
const KEY: &str = "sk-ant-rehearsal-not-a-real-key";

// ---------------------------------------------------------------------------------------------
// The routes
// ---------------------------------------------------------------------------------------------

/// One request to the app's real router over `app`: the status and the body.
async fn call(app: &AppState, method: &str, uri: &str, body: Value) -> (StatusCode, Vec<u8>) {
    let resp = camerata_server::router(app.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, bytes)
}

fn json_of(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).unwrap_or_else(|e| {
        panic!(
            "not JSON ({e}): {}",
            String::from_utf8_lossy(&bytes[..bytes.len().min(400)])
        )
    })
}

/// A request that must answer 200 with JSON.
async fn ok_json(app: &AppState, method: &str, uri: &str, body: Value) -> Value {
    let (status, bytes) = call(app, method, uri, body).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{method} {uri}: {}",
        String::from_utf8_lossy(&bytes[..bytes.len().min(600)])
    );
    json_of(&bytes)
}

/// Poll the job until it is no longer running, through `GET /api/onboard/audit/job/:id`, and
/// return its state. The deadline is the scale's: a job that does not end by then is a failure.
async fn finish_job(app: &AppState, job_id: &str, deadline: Duration) -> Value {
    let until = Instant::now() + deadline;
    loop {
        let v = ok_json(
            app,
            "GET",
            &format!("/api/onboard/audit/job/{job_id}"),
            Value::Null,
        )
        .await;
        let job = v["job"].clone();
        if job["status"].as_str() != Some("running") {
            return job;
        }
        assert!(
            Instant::now() < until,
            "the job {job_id} was still running after {deadline:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The report a job that ended returns. A job that failed is a failure here, with its message.
fn report_of(job: &Value, what: &str) -> ScanReport {
    assert_eq!(
        job["status"].as_str(),
        Some("done"),
        "{what}: the job did not end with a report: {}",
        job["message"]
    );
    serde_json::from_value(job["report"].clone())
        .unwrap_or_else(|e| panic!("{what}: the job's report does not read back: {e}"))
}

/// What an attempt paid for itself: its usage figure less the stored replies it counts again.
fn paid_by(report: &ScanReport) -> f64 {
    report
        .actual_usage
        .as_ref()
        .map_or(0.0, |u| u.cost_usd - u.resumed_cost_usd)
}

// ---------------------------------------------------------------------------------------------
// The export, and its parity with the command line's
// ---------------------------------------------------------------------------------------------

/// Every entry of a zip, by name.
fn zip_entries(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().unwrap().to_string();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        out.insert(name, data);
    }
    out
}

/// What may differ between the command line's export and the app's, and why. Everything else
/// must be equal, field for field. Each entry is matched by the JSON key it is found under, or,
/// in text, by the pattern it rewrites.
const NORMALIZED: &[(&str, &str)] = &[
    (
        "absolute temp paths",
        "each run builds its fixture, state folder and export folder in a temp folder of its own",
    ),
    (
        "run ids",
        "each run is saved under an id of its own, drawn when it starts",
    ),
    (
        "timestamps",
        "the run's start and end and each artifact's build time and date are the wall clock's",
    ),
    (
        "the PDF's bytes",
        "Typst stamps its own build time into the PDF; it is compiled from the same data the \
         JSON entries carry, and those are compared",
    ),
    (
        "manifest.json files[].sha256",
        "each hash covers an entry that carries a timestamp, a run id or a temp path, so the \
         hashes differ whenever those do; the entries themselves are compared, field by field",
    ),
];

/// The two runs' volatile strings, replaced by their names in every text compared.
struct Volatile {
    /// (the string, its stand-in).
    pairs: Vec<(String, String)>,
}

impl Volatile {
    fn new(roots: &[PathBuf], run_id: Option<&str>) -> Self {
        let mut pairs = Vec::new();
        for (i, root) in roots.iter().enumerate() {
            let text = root.display().to_string();
            // macOS hands out /var/folders/... and /private/var/folders/... for the same folder.
            if let Some(rest) = text.strip_prefix("/private") {
                pairs.push((text.clone(), format!("<temp-{i}>")));
                pairs.push((rest.to_string(), format!("<temp-{i}>")));
            } else {
                pairs.push((format!("/private{text}"), format!("<temp-{i}>")));
                pairs.push((text, format!("<temp-{i}>")));
            }
        }
        if let Some(id) = run_id.filter(|id| !id.is_empty()) {
            pairs.push((id.to_string(), "<run-id>".to_string()));
        }
        Self { pairs }
    }

    fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for (from, to) in &self.pairs {
            out = out.replace(from.as_str(), to.as_str());
        }
        timestamps().replace_all(&out, "<time>").into_owned()
    }
}

/// Wall clock times as the export writes them: RFC 3339 (with or without fraction and zone), the
/// workbook's "generated at" minute, a PDF date and a date in words ("3 December 2026", the
/// workbook's footer), which differs when the two runs fall either side of midnight.
fn timestamps() -> regex::Regex {
    regex::Regex::new(
        r"\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?(Z| UTC|[+-]\d{2}:\d{2})?|D:\d{14}|\d{1,2} (January|February|March|April|May|June|July|August|September|October|November|December) \d{4}",
    )
    .unwrap()
}

/// The run id a package records, from its `manifest.json` or its `json/inspection.json`.
fn run_id_of(entries: &BTreeMap<String, Vec<u8>>) -> Option<String> {
    for name in ["manifest.json", "json/inspection.json"] {
        let Some(bytes) = entries.get(name) else {
            continue;
        };
        let Ok(v) = serde_json::from_slice::<Value>(bytes) else {
            continue;
        };
        let mut found = None;
        find_key(&v, "run_id", &mut found);
        if found.is_some() {
            return found;
        }
    }
    None
}

fn find_key(v: &Value, key: &str, found: &mut Option<String>) {
    match v {
        Value::Object(map) => {
            for (k, x) in map {
                if k == key {
                    if let Some(s) = x.as_str() {
                        found.get_or_insert_with(|| s.to_string());
                    }
                }
                find_key(x, key, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|x| find_key(x, key, found)),
        _ => {}
    }
}

/// A JSON value as a difference line shows it: its text, cut at 300 bytes.
fn shown(v: &Value) -> String {
    let t = v.to_string();
    match t.char_indices().nth(300) {
        Some((at, _)) => format!("{}...", &t[..at]),
        None => t,
    }
}

/// Where two JSON values differ, as `path: cli = .., app = ..` lines; a key on one side only is
/// named as such.
fn json_diff(path: &str, cli: &Value, app: &Value, out: &mut Vec<String>) {
    match (cli, app) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for k in keys {
                // NORMALIZED: "manifest.json files[].sha256".
                if k == "sha256" && path.starts_with("manifest.json.files[") {
                    continue;
                }
                // A key on one side only is a difference, even when the other side's value is
                // null: a field the app writes as null and the command line leaves out differs.
                match (a.get(k), b.get(k)) {
                    (Some(x), Some(y)) => json_diff(&format!("{path}.{k}"), x, y, out),
                    (Some(x), None) => out.push(format!(
                        "{path}.{k}: in the command line's only, = {}",
                        shown(x)
                    )),
                    (None, Some(y)) => {
                        out.push(format!("{path}.{k}: in the app's only, = {}", shown(y)))
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                json_diff(&format!("{path}[{i}]"), x, y, out);
            }
        }
        _ if cli != app => {
            out.push(format!(
                "{path}: cli = {}, app = {}",
                shown(cli),
                shown(app)
            ));
        }
        _ => {}
    }
}

/// Where two texts differ: the first differing line of each, from a little before the first
/// character that differs (a workbook's sheet is one long line).
fn text_diff(name: &str, cli: &str, app: &str, out: &mut Vec<String>) {
    if cli == app {
        return;
    }
    let (a, b): (Vec<&str>, Vec<&str>) = (cli.lines().collect(), app.lines().collect());
    let at = a
        .iter()
        .zip(&b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let (x, y) = (
        a.get(at).copied().unwrap_or("<end>"),
        b.get(at).copied().unwrap_or("<end>"),
    );
    let first = x
        .chars()
        .zip(y.chars())
        .position(|(p, q)| p != q)
        .unwrap_or(0);
    let around =
        |t: &str| -> String { t.chars().skip(first.saturating_sub(80)).take(240).collect() };
    out.push(format!(
        "{name} line {}: cli = {:?}, app = {:?} ({} and {} lines)",
        at + 1,
        around(x),
        around(y),
        a.len(),
        b.len()
    ));
}

/// Every difference between the command line's package and the app's, after [`NORMALIZED`].
fn parity_differences(
    cli: &BTreeMap<String, Vec<u8>>,
    cli_volatile: &Volatile,
    app: &BTreeMap<String, Vec<u8>>,
    app_volatile: &Volatile,
) -> Vec<String> {
    let mut out = Vec::new();
    let cli_names: BTreeMap<String, &String> =
        cli.keys().map(|n| (cli_volatile.apply(n), n)).collect();
    let app_names: BTreeMap<String, &String> =
        app.keys().map(|n| (app_volatile.apply(n), n)).collect();
    let all: BTreeSet<&String> = cli_names.keys().chain(app_names.keys()).collect();
    for name in all {
        let (Some(c), Some(a)) = (cli_names.get(name), app_names.get(name)) else {
            out.push(format!(
                "{name}: in the {} package only",
                if cli_names.contains_key(name) {
                    "command line's"
                } else {
                    "app's"
                }
            ));
            continue;
        };
        let (c, a) = (&cli[*c], &app[*a]);
        if name.ends_with(".pdf") {
            // NORMALIZED: "the PDF's bytes".
            continue;
        }
        if name.ends_with(".xlsx") {
            let cells = |bytes: &[u8], volatile: &Volatile| {
                workbook_cells::with_texts_in_place(
                    zip_entries(bytes)
                        .into_iter()
                        .map(|(inner, b)| (inner, volatile.apply(&String::from_utf8_lossy(&b))))
                        .collect(),
                )
            };
            let (ci, ai) = (cells(c, &cli_volatile), cells(a, &app_volatile));
            for (inner, ct) in &ci {
                match ai.get(inner) {
                    Some(at) => text_diff(&format!("{name}/{inner}"), ct, at, &mut out),
                    None => out.push(format!("{name}/{inner}: in the command line's only")),
                }
            }
            for inner in ai.keys().filter(|k| !ci.contains_key(*k)) {
                out.push(format!("{name}/{inner}: in the app's only"));
            }
            continue;
        }
        let (ct, at) = (
            cli_volatile.apply(&String::from_utf8_lossy(c)),
            app_volatile.apply(&String::from_utf8_lossy(a)),
        );
        match (
            serde_json::from_str::<Value>(&ct),
            serde_json::from_str::<Value>(&at),
        ) {
            (Ok(cv), Ok(av)) => json_diff(name, &cv, &av, &mut out),
            _ => text_diff(name, &ct, &at, &mut out),
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The rehearsal
// ---------------------------------------------------------------------------------------------

/// How long one job may run at `scale` before it is a failure.
fn job_deadline(scale: &Scale) -> Duration {
    if scale.divisor == 1 {
        Duration::from_secs(60 * 60)
    } else {
        Duration::from_secs(10 * 60)
    }
}

async fn rehearse_app(scale: Scale, faults: Faults) {
    // ---- The command line's rehearsal first: its export is the one the app's must match ----
    let cli: CliRehearsal = rehearse(scale, faults).await;

    let began = Instant::now();
    let memory = MemorySampler::start();
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let rig = Rig::new(&scale, &faults);
    let app =
        AppState::from_data_dir(&state.path().join("app")).with_tool_env(rig.tools.env.clone());
    // The app's job runs on the same scripted seams as the command line: the real finder
    // transport over the scripted wire, and the scripted model behind the fake batch API.
    let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(rig.fake.clone()));
    let factory = rig.factory.clone();
    let deadline = job_deadline(&scale);
    let (package, differences) = Box::pin(with_agent_factory_override(
        factory,
        with_app_run_model(model, drive(&app, &rig, &scale, &faults, &cli, deadline)),
    ))
    .await;

    let peak = memory.finish();
    eprintln!(
        "[app-rehearsal:{}] DONE in {:.1}s wall time (the app's part), peak resident memory {:.0} \
         MiB, export {} KiB",
        scale.name,
        began.elapsed().as_secs_f64(),
        peak as f64 / 1024.0,
        package.len() / 1024
    );
    // Checked after the timings are printed, so a parity failure still reports them.
    if !differences.is_empty() {
        let kept = std::env::temp_dir().join(format!("app-rehearsal-{}-parity.txt", scale.name));
        std::fs::write(&kept, differences.join("\n")).unwrap();
        panic!(
            "the app's export differs from the command line's in {} places beyond {:?} (all of \
             them in {}): {:#?}",
            differences.len(),
            NORMALIZED.iter().map(|(n, _)| *n).collect::<Vec<_>>(),
            kept.display(),
            &differences[..differences.len().min(40)]
        );
    }
}

/// The setup every rehearsal through the routes shares: save the key, create the project and set
/// it up, point each repository at its folder, take the rules the scan screen proposes and
/// pre-flight. Returns the project's id and the start request (no spend limit yet).
async fn set_up(app: &AppState, rig: &Rig) -> (String, Value) {
    let fx = &rig.fx;
    let names: Vec<String> = fx.repos.iter().map(|(n, _)| n.clone()).collect();

    // ---- Setup: the key, the project, its settings, each repository's folder ----
    let saved = ok_json(
        app,
        "POST",
        "/api/credentials/anthropic_api_key",
        json!({ "value": KEY }),
    )
    .await;
    assert_eq!(saved["ok"], true, "{saved}");
    let created = ok_json(
        app,
        "POST",
        "/api/projects",
        json!({ "name": "acme", "repos": names }),
    )
    .await;
    assert_eq!(created["ok"], true, "{created}");
    let pid = created["project"]["id"].as_str().unwrap().to_string();
    // The maintainer's own run, as the command line rehearsal's is (`--internal`).
    let set = ok_json(
        app,
        "POST",
        &format!("/api/projects/{pid}/client-engagement"),
        json!({ "client_engagement": false }),
    )
    .await;
    assert_eq!(set["ok"], true, "{set}");
    let set = ok_json(
        app,
        "POST",
        &format!("/api/projects/{pid}/client-name"),
        json!({ "client_name": CLIENT }),
    )
    .await;
    assert_eq!(set["ok"], true, "{set}");
    let set = ok_json(
        app,
        "POST",
        &format!("/api/projects/{pid}/backend"),
        json!({ "backend": "api" }),
    )
    .await;
    assert_eq!(set["ok"], true, "{set}");
    for (name, dir) in &fx.repos {
        let set = ok_json(
            app,
            "POST",
            "/api/repo-path",
            json!({ "repo": name, "path": dir }),
        )
        .await;
        assert_eq!(set["ok"], true, "{set}");
    }

    // ---- The rules: the scan screen's proposal, with the defaults it picks ----
    let scanned = ok_json(app, "POST", "/api/onboard/scan", json!({ "repos": names })).await;
    let proposed: Vec<ProposedRule> =
        serde_json::from_value(scanned["proposed_rules"].clone()).unwrap();
    let rules: Vec<Value> = curated_rule_selection(&proposed)
        .into_iter()
        .map(|r| json!({ "id": r.id, "directive": r.directive, "repos": r.repos }))
        .collect();
    assert!(!rules.is_empty(), "the scan proposed rules to inspect with");

    // ---- Pre-flight: what each repository feeds the inspection ----
    let sizes = ok_json(
        app,
        "POST",
        "/api/onboard/preflight",
        json!({ "repos": names }),
    )
    .await;
    let rows = sizes.as_array().expect("one row per repository");
    assert_eq!(rows.len(), fx.repos.len(), "{sizes}");

    let req = json!({
        "repos": names,
        "rules": rules,
        "mode": "batch",
        "incremental": false,
    });
    (pid, req)
}

/// What a whole run costs in these tests, in spend limits. Over one, so the limit pauses the run.
/// Well under what a single part may cost, which is four times its own estimate: a part over that
/// ceiling stops and is split on every resume, and the run never ends.
const RUN_COST_IN_LIMITS: f64 = 2.0;

/// Every step of the inspection, through the routes. Returns the exported package and where it
/// differs from the command line's beyond [`NORMALIZED`].
async fn drive(
    app: &AppState,
    rig: &Rig,
    scale: &Scale,
    faults: &Faults,
    cli: &CliRehearsal,
    deadline: Duration,
) -> (Vec<u8>, Vec<String>) {
    let (fx, spend, shared, fake) = (&rig.fx, &rig.spend, &rig.shared, &rig.fake);

    let (pid, mut req) = set_up(app, rig).await;

    // ---- The plan, and the spend limit the inspection starts under ----
    let plan = ok_json(app, "POST", "/api/onboard/plan", req.clone()).await;
    assert_eq!(plan["ok"], true, "{plan}");
    assert_eq!(
        plan["plan"]["total_lines"].as_u64().map(|n| n as usize),
        Some(fx.admitted_lines),
        "the plan counts the lines the fixture holds"
    );
    // The least the app starts under: the projection, to the cent above. A start under it is
    // refused (#564), so the limit cannot be set lower, as the command line's resume sets it.
    let projected = plan["plan"]["projected_usd"]
        .as_f64()
        .expect("the plan projects the cost");
    let limit = (projected * 100.0).ceil() / 100.0;
    req["max_cost_usd"] = json!(limit);
    let plan = ok_json(app, "POST", "/api/onboard/plan", req.clone()).await;
    assert!(
        plan["start_refusal"].is_null(),
        "the projection is a limit the app starts under: {plan}"
    );
    // The scripts charge far less than the API prices the projection is made at, so under that
    // limit they would never be stopped. This rig charges every reply a multiple of its base price,
    // picked so the whole run's spend comes to about twice the limit: the projection made
    // from the first pieces then goes over the approved amount, as a run whose spend outruns its
    // estimate does. No figure of money is in the export, so the parity check is not touched.
    let price = ((RUN_COST_IN_LIMITS * limit) / cli.spent_usd)
        .ceil()
        .max(1.0) as u64;
    spend.set_price(price);
    eprintln!(
        "[app-rehearsal:{}] plan: projected ${projected:.2}; started under ${limit:.2}; replies \
         charged {price} times their base price",
        scale.name
    );

    // ---- Attempt A: start; the 429 burst, then the spend limit pauses the run ----
    let a_began = Instant::now();
    let started = ok_json(app, "POST", "/api/onboard/audit/start", req.clone()).await;
    let job = started["job_id"].as_str().unwrap().to_string();
    let a = report_of(&finish_job(app, &job, deadline).await, "attempt A");
    eprintln!(
        "[app-rehearsal:{}] attempt A took {:.1}s: capped {}, outage stop {}, spent ${:.2}; \
         incomplete {:?}",
        scale.name,
        a_began.elapsed().as_secs_f64(),
        a.ledger.is_cost_capped(),
        a.ledger.is_outage_stopped(),
        spend.usd(),
        a.incomplete_reasons()
    );
    let run_id = a.run_id.clone().expect("the run was saved");
    assert!(
        a.ledger.is_cost_capped() && !a.ledger.is_outage_stopped(),
        "the spend limit paused the run: {:?}",
        a.incomplete_reasons()
    );
    assert!(spend.micro() > 0, "the run did some work before the pause");
    assert_eq!(
        shared.credit_errors.load(Ordering::SeqCst),
        0,
        "the credit had not run out yet"
    );
    let mut paid = paid_by(&a);

    // ---- What remains, as "Run what remains" previews it ----
    let preview = ok_json(
        app,
        "GET",
        &format!("/api/inspections/{run_id}/plan"),
        Value::Null,
    )
    .await;
    assert_eq!(
        preview["run_id"].as_str(),
        Some(run_id.as_str()),
        "{preview}"
    );
    assert_eq!(preview["state"], "incomplete", "{preview}");
    assert!(
        preview["saved_limit_usd"]
            .as_f64()
            .is_some_and(|l| (l - limit).abs() < 1e-9),
        "the preview offers the limit the run was saved with: {preview}"
    );

    // ---- Attempt B: the operator raises the limit; the credit runs out ----
    let b_began = Instant::now();
    let resumed = ok_json(
        app,
        "POST",
        &format!("/api/inspections/{run_id}/resume?max_cost_usd=1000000"),
        Value::Null,
    )
    .await;
    let job = resumed["job_id"].as_str().unwrap().to_string();
    let b = report_of(&finish_job(app, &job, deadline).await, "attempt B");
    eprintln!(
        "[app-rehearsal:{}] attempt B took {:.1}s: capped {}, outage stop {}, spent ${:.2}; \
         incomplete {:?}",
        scale.name,
        b_began.elapsed().as_secs_f64(),
        b.ledger.is_cost_capped(),
        b.ledger.is_outage_stopped(),
        spend.usd(),
        b.incomplete_reasons()
    );
    assert_eq!(b.run_id.as_deref(), Some(run_id.as_str()), "one run");
    if faults.finder_credit_after.is_some() {
        assert!(
            shared.credit_errors.load(Ordering::SeqCst) > 0,
            "the finder met a credit error"
        );
        assert!(
            b.ledger.is_outage_stopped(),
            "a credit error in the finder stops the run: {:?}",
            b.incomplete_reasons()
        );
    }
    paid += paid_by(&b);
    let sends_after_credit_error = shared.credit_errors.load(Ordering::SeqCst);
    rig.restore_credit();

    // ---- The credit is back: "Run what remains" until the run ends, sealed ----
    // A resume runs under the limit the run was saved with unless the operator raises it, and a
    // raise is offered only on a run the spend limit stopped: so a run the limit pauses again is
    // resumed with the limit raised, as the pause message asks.
    let mut c = b;
    for attempt in ["C", "D", "E"] {
        if c.incomplete_reasons().is_empty() {
            break;
        }
        let began = Instant::now();
        let raise = if c.ledger.is_cost_capped() {
            "?max_cost_usd=1000000"
        } else {
            ""
        };
        let resumed = ok_json(
            app,
            "POST",
            &format!("/api/inspections/{run_id}/resume{raise}"),
            Value::Null,
        )
        .await;
        let job = resumed["job_id"].as_str().unwrap().to_string();
        c = report_of(
            &finish_job(app, &job, deadline).await,
            &format!("attempt {attempt}"),
        );
        paid += paid_by(&c);
        eprintln!(
            "[app-rehearsal:{}] attempt {attempt} ({}) took {:.1}s: capped {}, outage stop {}, \
             spent ${:.2} in all; incomplete {:?}",
            scale.name,
            if raise.is_empty() {
                "the saved limit"
            } else {
                "the limit raised"
            },
            began.elapsed().as_secs_f64(),
            c.ledger.is_cost_capped(),
            c.ledger.is_outage_stopped(),
            spend.usd(),
            c.incomplete_reasons()
        );
    }
    assert_eq!(c.run_id.as_deref(), Some(run_id.as_str()), "one run");
    assert!(
        !c.ledger.is_outage_stopped() && !c.ledger.is_cost_capped(),
        "the run finished: {:?}",
        c.incomplete_reasons()
    );
    assert!(
        c.incomplete_reasons().is_empty(),
        "{:?}",
        c.incomplete_reasons()
    );
    assert_eq!(
        shared.credit_errors.load(Ordering::SeqCst),
        sends_after_credit_error,
        "the credit was back: no more credit errors"
    );

    // ---- What the faults must have shown ----
    assert_eq!(
        fake.burst_played.load(Ordering::SeqCst),
        scale.burst,
        "the 429 burst on a batch submit was played"
    );
    assert!(
        fake.polls
            .lock()
            .unwrap()
            .values()
            .any(|n| *n > scale.slow_polls),
        "a batch stayed in progress for {} polls and then ended",
        scale.slow_polls
    );
    assert!(
        shared.pauses.load(Ordering::SeqCst) >= scale.finder_hiccups,
        "the finder transport waited out its 429s and 529s"
    );
    {
        use camerata_server::pinned_tools::fixtures::FakeTools;
        use camerata_server::pinned_tools::Artifact;
        assert!(
            !FakeTools::runs_of(&rig.tools.entry(Artifact::Ruff)).is_empty(),
            "the ruff preview ran on the fake ruff"
        );
        assert!(
            FakeTools::recorded(&rig.tools.entry(Artifact::Node), "eslint-runs")
                .lines()
                .count()
                > 0,
            "the eslint preview ran on the fake Node.js"
        );
    }

    // ---- Coverage: every admitted file reaches a piece, every file left out is named ----
    let ledger = &c.ledger;
    let coverage = ledger.finder_coverage();
    assert_eq!(coverage.len(), fx.repos.len(), "a coverage block per repo");
    let owed: usize = coverage
        .iter()
        .flat_map(|b| &b.pieces)
        .map(|p| p.files_owed)
        .sum();
    assert_eq!(ledger.input().files_scanned, fx.admitted_files);
    assert_eq!(owed, ledger.input().files_scanned);
    for block in coverage {
        for piece in &block.pieces {
            assert!(piece.complete(), "{}: {piece:?}", block.repo);
            assert_eq!(
                piece.read_in_full + piece.sent_again,
                piece.files_owed,
                "{piece:?}"
            );
        }
    }
    let core_pieces = coverage
        .iter()
        .find(|b| b.repo == "acme/core")
        .map_or(0, |b| b.pieces.len());
    assert!(
        core_pieces >= scale.core_min_pieces,
        "the large repository split into {core_pieces} pieces"
    );
    let skipped = &ledger.input().skipped_files;
    for (repo, path, reason) in &fx.left_out {
        assert!(
            skipped
                .iter()
                .any(|s| &s.repo == repo && &s.path == path && s.reason == *reason),
            "{repo} {path} should be named as left out ({reason:?})"
        );
    }
    assert_eq!(
        ledger.input().skipped_totals.total(),
        skipped.len() + ledger.input().skipped_beyond_cap_total,
        "every skipped file is named or counted as beyond the list"
    );
    assert!(
        !shared.sentinel_seen.load(Ordering::SeqCst),
        "a file outside the repositories was sent to the model through a link"
    );

    // ---- The spend: exactly what the scripts reported ----
    let usage = c.actual_usage.as_ref().expect("the run has usage");
    assert!(
        (paid - spend.usd()).abs() < 1e-6,
        "the attempts paid ${paid} in all and the scripts reported ${}",
        spend.usd()
    );
    assert!(usage.cost_complete);

    // ---- Review: the sealed run is what the review shows, and the gate lets it out ----
    let shell = ok_json(
        app,
        "GET",
        &format!("/api/projects/{pid}/review"),
        Value::Null,
    )
    .await;
    let tree = ok_json(
        app,
        "GET",
        &format!("/api/projects/{pid}/review/tree"),
        Value::Null,
    )
    .await;
    assert!(!tree.is_null(), "{shell}");
    let gate = ok_json(
        app,
        "GET",
        &format!("/api/projects/{pid}/review/export-gate"),
        Value::Null,
    )
    .await;
    // The list is left out of the answer when it is empty.
    assert!(
        gate["incomplete_run"]
            .as_array()
            .is_none_or(std::vec::Vec::is_empty),
        "the gate sees a finished run: {gate}"
    );
    assert!(gate["corpus_problem"].is_null(), "{gate}");

    // ---- Export: the client package ----
    let (status, package) = call(
        app,
        "POST",
        &format!("/api/projects/{pid}/product-export"),
        json!({}),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&package[..package.len().min(600)])
    );
    let entries = zip_entries(&package);
    let inspection_text = String::from_utf8(entries["json/inspection.json"].clone()).unwrap();
    for (_, path, _) in &fx.left_out {
        assert!(
            inspection_text.contains(path.as_str()),
            "the export's Coverage names {path}"
        );
    }
    let inspection: Value = serde_json::from_str(&inspection_text).unwrap();
    let rows = inspection["findings"].as_array().expect("findings array");
    let scripted = shared.problems.lock().unwrap().clone();
    assert!(!scripted.is_empty());
    let missing: Vec<&(String, String)> = scripted
        .iter()
        .filter(|(path, code)| {
            !rows.iter().any(|r| {
                r["path"].as_str() == Some(path.as_str())
                    && r["snippet"].as_str().map(str::trim) == Some(code.as_str())
            })
        })
        .collect();
    assert!(
        missing.is_empty(),
        "{} of {} scripted problems are not in the export: {:?}",
        missing.len(),
        scripted.len(),
        &missing[..missing.len().min(8)]
    );
    // The deterministic tool path (#719): every row the fake ruff reported reaches the export.
    assert_eq!(
        tool_rows(&inspection, "ruff"),
        expected_tool_findings(fx),
        "the fake ruff's findings reach the export"
    );
    assert_eq!(
        rows.len(),
        c.findings.len(),
        "rows in the export and the run"
    );
    let manifest: Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    assert!(
        !manifest["inspection"]["run_incomplete"]
            .as_bool()
            .unwrap_or(false),
        "{manifest}"
    );
    assert_eq!(manifest["inspection"]["cost_cap_reached"], false);
    assert_eq!(
        manifest["inspection"]["counted_lines"]
            .as_u64()
            .map(|n| n as usize),
        Some(fx.admitted_lines)
    );
    assert!(entries.keys().any(|n| n.ends_with(".pdf")), "{entries:?}");
    assert!(entries.keys().any(|n| n.ends_with("-findings.xlsx")));

    // ---- Parity: the same export as the command line's, field for field ----
    let cli_entries = zip_entries(&cli.export);
    let cli_volatile = Volatile::new(&cli.roots, run_id_of(&cli_entries).as_deref());
    let app_roots = vec![
        rig.fixture_root().to_path_buf(),
        std::env::var_os("CAMERATA_STATE_DIR").map_or_else(PathBuf::new, PathBuf::from),
        rig.export_root().to_path_buf(),
    ];
    let app_volatile = Volatile::new(&app_roots, Some(&run_id));
    let differences = parity_differences(&cli_entries, &cli_volatile, &entries, &app_volatile);
    (package, differences)
}

#[test]
#[serial_test::serial(process_env)]
fn a_small_rehearsal_through_the_app_routes_matches_the_command_line_export() {
    if !typst_available("a_small_rehearsal_through_the_app_routes") {
        return;
    }
    on_a_big_stack(rehearse_app(APP_SMALL, APP_SMALL_FAULTS));
}

#[test]
#[serial_test::serial(process_env)]
#[ignore = "full size: about 200K lines, the command line's rehearsal and then the app's, minutes of wall time"]
fn the_full_size_rehearsal_through_the_app_routes_matches_the_command_line_export() {
    if !typst_available("the_full_size_rehearsal_through_the_app_routes") {
        return;
    }
    on_a_big_stack(rehearse_app(FULL, FULL_FAULTS));
}

// ---------------------------------------------------------------------------------------------
// A credit error on one row of a batch, through the routes
// ---------------------------------------------------------------------------------------------

/// The app's side of the command line's
/// `a_resume_after_a_credit_row_in_a_batch_sends_the_row_again_and_finishes`: a credit error on
/// one row of a batch stops the run the app started and the row is not sent again; "Run what
/// remains", with the credit back, sends that row again and finishes the run.
async fn credit_row_then_resume_through_the_routes(scale: Scale) {
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let faults = Faults {
        finder_credit_after: None,
        batch_credit_row: true,
        limit_usd: None,
        limit_stops_before: None,
    };
    let rig = Rig::new(&scale, &faults);
    let app =
        AppState::from_data_dir(&state.path().join("app")).with_tool_env(rig.tools.env.clone());
    let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(rig.fake.clone()));
    let factory = rig.factory.clone();
    let deadline = job_deadline(&scale);
    Box::pin(with_agent_factory_override(
        factory,
        with_app_run_model(model, async {
            let app = &app;
            // No spend limit: this run is about the credit row alone.
            let (_pid, req) = set_up(app, &rig).await;
            let started = ok_json(app, "POST", "/api/onboard/audit/start", req).await;
            let job = started["job_id"].as_str().unwrap().to_string();
            let a = report_of(&finish_job(app, &job, deadline).await, "the start");
            let run_id = a.run_id.clone().expect("the run was saved");
            assert!(
                !rig.fake.credit_armed.load(Ordering::SeqCst),
                "the credit error row was played"
            );
            assert!(
                a.ledger.is_outage_stopped(),
                "a credit error on a batch row stops the run: {:?}",
                a.incomplete_reasons()
            );
            let credit_id = rig.fake.credit_custom_id.lock().unwrap().clone().unwrap();
            assert_eq!(
                rig.fake.times_accepted(&credit_id),
                1,
                "the row that failed for credit was not sent again in the run that stopped"
            );

            // The credit is back: "Run what remains".
            let resumed = ok_json(
                app,
                "POST",
                &format!("/api/inspections/{run_id}/resume"),
                Value::Null,
            )
            .await;
            let job = resumed["job_id"].as_str().unwrap().to_string();
            let c = report_of(&finish_job(app, &job, deadline).await, "the resume");
            assert_eq!(c.run_id.as_deref(), Some(run_id.as_str()), "one run");
            assert!(
                c.incomplete_reasons().is_empty() && !c.ledger.is_outage_stopped(),
                "the resume finishes the run; it said: {:?}",
                c.incomplete_reasons()
            );
            assert!(
                rig.fake.times_accepted(&credit_id) >= 2,
                "the row that failed for credit was sent again by the resume"
            );
        }),
    ))
    .await;
}

#[test]
#[serial_test::serial(process_env)]
fn a_resume_through_the_routes_after_a_credit_row_in_a_batch_sends_the_row_again_and_finishes() {
    if !typst_available("a_resume_through_the_routes_after_a_credit_row") {
        return;
    }
    on_a_big_stack(credit_row_then_resume_through_the_routes(APP_SMALL));
}

// ---------------------------------------------------------------------------------------------
// A spend limit raised on a resume is the run's limit for every later resume (#746)
// ---------------------------------------------------------------------------------------------

/// Start an inspection under the least limit the app starts under, with the scripts charged so
/// the whole run costs about twice that limit, and let the spend limit pause it. Returns
/// the run's id, its limit and what the paused run counted.
async fn start_and_pause_at_the_limit(
    app: &AppState,
    rig: &Rig,
    base_spend_usd: f64,
    deadline: Duration,
) -> (String, f64, f64) {
    let (_pid, mut req) = set_up(app, rig).await;
    let plan = ok_json(app, "POST", "/api/onboard/plan", req.clone()).await;
    let projected = plan["plan"]["projected_usd"]
        .as_f64()
        .expect("the plan projects the cost");
    let limit = (projected * 100.0).ceil() / 100.0;
    req["max_cost_usd"] = json!(limit);
    rig.spend.set_price(
        ((RUN_COST_IN_LIMITS * limit) / base_spend_usd)
            .ceil()
            .max(1.0) as u64,
    );
    let started = ok_json(app, "POST", "/api/onboard/audit/start", req).await;
    let job = started["job_id"].as_str().unwrap().to_string();
    let a = report_of(&finish_job(app, &job, deadline).await, "the start");
    assert!(
        a.ledger.is_cost_capped() && !a.ledger.is_outage_stopped(),
        "the spend limit paused the run: {:?}",
        a.incomplete_reasons()
    );
    let counted = a.actual_usage.as_ref().map_or(0.0, |u| u.cost_usd);
    (a.run_id.expect("the run was saved"), limit, counted)
}

/// The limit "Run what remains" offers for the run, as the confirmation shows it.
async fn limit_offered(app: &AppState, run_id: &str) -> f64 {
    let preview = ok_json(
        app,
        "GET",
        &format!("/api/inspections/{run_id}/plan"),
        Value::Null,
    )
    .await;
    preview["saved_limit_usd"]
        .as_f64()
        .unwrap_or_else(|| panic!("the confirmation offers a limit: {preview}"))
}

/// "Run what remains", with `raise` as the new limit when there is one. Returns the attempt.
async fn resume_with(
    app: &AppState,
    run_id: &str,
    raise: Option<f64>,
    deadline: Duration,
    what: &str,
) -> ScanReport {
    let query = raise.map_or(String::new(), |h| format!("?max_cost_usd={h}"));
    let resumed = ok_json(
        app,
        "POST",
        &format!("/api/inspections/{run_id}/resume{query}"),
        Value::Null,
    )
    .await;
    let job = resumed["job_id"].as_str().unwrap().to_string();
    let r = report_of(&finish_job(app, &job, deadline).await, what);
    assert_eq!(r.run_id.as_deref(), Some(run_id), "{what}: one run");
    r
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// The failing case of #746: the limit raised on one resume is gone after an outage stop, and
/// the next plain resume pauses at once under the limit the run was started with.
async fn raised_limit_survives_an_outage_stop(scale: Scale, faults: Faults) {
    let cli: CliRehearsal = rehearse(scale, faults).await;
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let rig = Rig::new(&scale, &faults);
    let app =
        AppState::from_data_dir(&state.path().join("app")).with_tool_env(rig.tools.env.clone());
    let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(rig.fake.clone()));
    let factory = rig.factory.clone();
    let deadline = job_deadline(&scale);
    Box::pin(with_agent_factory_override(
        factory,
        with_app_run_model(model, async {
            let app = &app;
            let (run_id, limit, _) =
                start_and_pause_at_the_limit(app, &rig, cli.spent_usd, deadline).await;
            assert!(same(limit_offered(app, &run_id).await, limit));

            // Raise the limit; the credit runs out during this resume.
            let raised = 1_000_000.0;
            let b = resume_with(app, &run_id, Some(raised), deadline, "the raised resume").await;
            assert!(
                b.ledger.is_outage_stopped(),
                "a credit error stops the resume: {:?}",
                b.incomplete_reasons()
            );
            // The confirmation shows the limit the run was last approved at.
            let offered = limit_offered(app, &run_id).await;
            assert!(
                same(offered, raised),
                "after the raised resume the confirmation offers {offered}, not {raised}"
            );
            rig.restore_credit();

            // A plain resume continues under the raised limit.
            let c = resume_with(app, &run_id, None, deadline, "the plain resume").await;
            assert!(
                !c.ledger.is_cost_capped(),
                "the plain resume runs under the raised limit, not the first one: {:?}",
                c.incomplete_reasons()
            );
            assert!(
                c.incomplete_reasons().is_empty(),
                "the plain resume finishes the run: {:?}",
                c.incomplete_reasons()
            );
            assert!(same(limit_offered(app, &run_id).await, raised));
        }),
    ))
    .await;
}

/// Each resume's limit is the run's limit afterwards: the newest raise wins, a plain resume
/// keeps it, and a value below what the run already spent is run as it is today (the resume
/// pauses again at once, with no new work) and is then the run's limit.
async fn the_newest_limit_is_the_runs_limit(scale: Scale) {
    let faults = Faults {
        finder_credit_after: None,
        batch_credit_row: false,
        limit_usd: None,
        limit_stops_before: None,
    };
    let cli: CliRehearsal = rehearse(scale, faults).await;
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let rig = Rig::new(&scale, &faults);
    let app =
        AppState::from_data_dir(&state.path().join("app")).with_tool_env(rig.tools.env.clone());
    let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(rig.fake.clone()));
    let factory = rig.factory.clone();
    let deadline = job_deadline(&scale);
    Box::pin(with_agent_factory_override(
        factory,
        with_app_run_model(model, async {
            let app = &app;
            let (run_id, limit, counted) =
                start_and_pause_at_the_limit(app, &rig, cli.spent_usd, deadline).await;

            // A value below what the run has spent: the resume pauses again with no new work.
            let spent_before = rig.spend.micro();
            let lowered = limit / 100.0;
            let b = resume_with(app, &run_id, Some(lowered), deadline, "the lowered").await;
            assert!(
                b.ledger.is_cost_capped(),
                "a limit below the spend pauses the resume: {:?}",
                b.incomplete_reasons()
            );
            assert_eq!(
                rig.spend.micro(),
                spent_before,
                "a limit below the spend pays for no new work"
            );
            assert!(same(limit_offered(app, &run_id).await, lowered));

            // A raise that the work after it outruns pauses again, and is then the limit.
            let first = counted * 1.5;
            let c = resume_with(app, &run_id, Some(first), deadline, "the first raise").await;
            assert!(c.ledger.is_cost_capped(), "{:?}", c.incomplete_reasons());
            assert!(same(limit_offered(app, &run_id).await, first));

            // A later raise uses the newest value.
            let second = counted * 2.2;
            let d = resume_with(app, &run_id, Some(second), deadline, "the second raise").await;
            assert!(d.ledger.is_cost_capped(), "{:?}", d.incomplete_reasons());
            assert!(
                same(limit_offered(app, &run_id).await, second),
                "the newest raise is the limit, not the first"
            );

            // A plain resume keeps the newest value and pauses under it, not under an older one.
            let e = resume_with(app, &run_id, None, deadline, "the plain resume").await;
            assert!(e.ledger.is_cost_capped(), "{:?}", e.incomplete_reasons());
            assert!(same(limit_offered(app, &run_id).await, second));
            let cap = e.ledger.cost_cap().expect("the pause records the limit");
            assert!(
                cap.cap_usd > first && same(cap.cap_usd, second),
                "the plain resume ran under {}, not under {second}",
                cap.cap_usd
            );

            // Raised far enough, the run finishes.
            let f = resume_with(app, &run_id, Some(1_000_000.0), deadline, "the last").await;
            assert!(
                f.incomplete_reasons().is_empty(),
                "{:?}",
                f.incomplete_reasons()
            );
        }),
    ))
    .await;
}

/// A resume the job refuses after the run is opened (here: the client lock, on a kept model it
/// does not allow) saves no limit: the run keeps the one it had.
async fn a_refused_resume_keeps_the_saved_limit(scale: Scale) {
    let faults = Faults {
        finder_credit_after: None,
        batch_credit_row: false,
        limit_usd: None,
        limit_stops_before: None,
    };
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let rig = Rig::new(&scale, &faults);
    let app =
        AppState::from_data_dir(&state.path().join("app")).with_tool_env(rig.tools.env.clone());
    let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(rig.fake.clone()));
    let factory = rig.factory.clone();
    let deadline = job_deadline(&scale);
    Box::pin(with_agent_factory_override(
        factory,
        with_app_run_model(model, async {
            let app = &app;
            let (run_id, limit, _) = start_and_pause_at_the_limit(app, &rig, 1.0, deadline).await;
            // The project becomes a client engagement, and the run's kept group review model is
            // one the client lock refuses.
            let pid = ok_json(app, "GET", "/api/projects", Value::Null).await[0]["id"]
                .as_str()
                .expect("the project")
                .to_string();
            let set = ok_json(
                app,
                "POST",
                &format!("/api/projects/{pid}/client-engagement"),
                json!({ "client_engagement": true }),
            )
            .await;
            assert_eq!(set["ok"], true, "{set}");
            let path = camerata_server::run_store::runs_dir()
                .join(&run_id)
                .join("run.json");
            let mut record: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            record["models"]["group_review"] = json!("vendor/x");
            std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();

            let resumed = ok_json(
                app,
                "POST",
                &format!("/api/inspections/{run_id}/resume?max_cost_usd=1000000"),
                Value::Null,
            )
            .await;
            let job = resumed["job_id"].as_str().unwrap().to_string();
            let job = finish_job(app, &job, deadline).await;
            assert_eq!(
                job["status"].as_str(),
                Some("failed"),
                "the client lock refuses the resume: {job}"
            );
            let saved = camerata_server::run_store::read_record(&run_id).unwrap();
            assert!(
                same(saved.args["max_cost_usd"].as_f64().unwrap(), limit),
                "a refused resume leaves the saved limit: {}",
                saved.args["max_cost_usd"]
            );
        }),
    ))
    .await;
}

#[test]
#[serial_test::serial(process_env)]
fn a_resume_the_job_refuses_does_not_save_the_limit_it_was_given_through_the_routes() {
    if !typst_available("a_resume_the_job_refuses_does_not_save") {
        return;
    }
    on_a_big_stack(a_refused_resume_keeps_the_saved_limit(APP_SMALL));
}

#[test]
#[serial_test::serial(process_env)]
fn a_limit_raised_on_a_resume_survives_a_later_outage_stop_through_the_routes() {
    if !typst_available("a_limit_raised_on_a_resume_survives") {
        return;
    }
    on_a_big_stack(raised_limit_survives_an_outage_stop(
        APP_SMALL,
        APP_SMALL_FAULTS,
    ));
}

#[test]
#[serial_test::serial(process_env)]
fn the_newest_limit_approved_on_a_resume_is_the_limit_of_the_next_through_the_routes() {
    if !typst_available("the_newest_limit_approved_on_a_resume") {
        return;
    }
    on_a_big_stack(the_newest_limit_is_the_runs_limit(APP_SMALL));
}
