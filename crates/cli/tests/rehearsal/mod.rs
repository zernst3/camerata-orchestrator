//! The shared kit of the two zero-token rehearsals of a whole inspection: the command line's
//! (`scan_rehearsal_e2e.rs`) and the app's, through its HTTP routes (`app_rehearsal_e2e.rs`).
//!
//! It holds the fixture (13 neutral repositories of mixed languages), the scripts every model
//! call answers from, the fake Message Batches API, the real finder transport over a scripted
//! wire, the spend ledger the scripts write, the two sizes, the fault plan and the command
//! line's own rehearsal body ([`rehearse`]), which the app's rehearsal also runs for its parity
//! check. See `scan_rehearsal_e2e.rs` for what the rehearsal plays and asserts.
#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::future::Future;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use camerata::inspect_cmd::finder::FinderArgs;
use camerata::inspect_cmd::{
    resume_inspect, run_inspect_pipeline_with, InspectArgs, InspectError, InspectOutcome, Seams,
};
use camerata_server::ai_audit::agent_finder::api_agent::scripted::{ScriptedFailure, ScriptedWire};
use camerata_server::ai_audit::agent_finder::api_agent::ApiPieceAgent;
use camerata_server::ai_audit::agent_finder::brief_text::JOINTS_BRIEF;
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::{
    AgentRun, FinderChoice, FollowUp, PieceAgent, PieceLimits, Room, DEFAULT_FINDER_MODEL,
};
use camerata_server::ai_audit::group_review::{
    group_review_estimate_usd_for_tests, resolve_group_review_model,
};
use camerata_server::ai_audit::{
    BatchApi, BatchSeam, UsageMeter, STAGE_FINDER, STAGE_GROUP_REVIEW,
};
use camerata_server::failure::{AttemptRecord, FailureClass, LlmCallFailure};
use camerata_server::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse, ProjectBackend,
};
use camerata_server::run_store::journal::classify;
use camerata_server::run_store::PartKind;
use camerata_server::scan_ledger::{ScanLedger, SkipReason};
use serde_json::{json, Value};

// ---------------------------------------------------------------------------------------------
// What the scripts charge. Every scripted reply carries its own dollar figure, so the run's
// total spend is a sum that can be computed here, never estimated.
// ---------------------------------------------------------------------------------------------

pub const FINDER_TURN_MICRO: u64 = 20_000;
pub const REALTIME_CALL_MICRO: u64 = 10_000;
pub const BATCH_ROW_MICRO: u64 = 5_000;

pub const CREDIT_ERROR: &str =
    "Your credit balance is too low to access the Anthropic API. Please go to Plans & Billing.";

/// Text that exists only outside every repository. A tracked symbolic link points at it. If it
/// ever appears in a request the finder sends, a link was read through.
pub const OUTSIDE_SENTINEL: &str = "OUTSIDE-SENTINEL-6d1f0c2e";

/// The money the scripts reported, in micro-dollars.
pub struct Spend {
    total: AtomicU64,
    /// The finder's turns, the real-time calls and the batch rows.
    by_kind: [AtomicU64; 3],
    /// What every reply is charged, as a multiple of its base price above. 1 unless a rig raises
    /// it ([`Spend::set_price`]).
    price: AtomicU64,
}

impl Default for Spend {
    fn default() -> Self {
        Self {
            total: AtomicU64::new(0),
            by_kind: Default::default(),
            price: AtomicU64::new(1),
        }
    }
}

impl Spend {
    /// What a reply of base price `base` (one of the `*_MICRO` constants) is charged now.
    pub fn priced(&self, base: u64) -> u64 {
        base * self.price.load(Ordering::SeqCst)
    }
    /// Charge one reply of base price `base`, and return what it was charged.
    pub fn charge(&self, base: u64) -> u64 {
        let micro = self.priced(base);
        self.total.fetch_add(micro, Ordering::SeqCst);
        let slot = match base {
            FINDER_TURN_MICRO => 0,
            REALTIME_CALL_MICRO => 1,
            _ => 2,
        };
        self.by_kind[slot].fetch_add(micro, Ordering::SeqCst);
        micro
    }
    /// Charge every later reply `price` times its base price.
    pub fn set_price(&self, price: u64) {
        self.price.store(price, Ordering::SeqCst);
    }
    /// What the finder, the real-time calls and the batch rows were charged, in dollars.
    pub fn by_kind(&self) -> [f64; 3] {
        [0, 1, 2].map(|i| self.by_kind[i].load(Ordering::SeqCst) as f64 / 1_000_000.0)
    }
    pub fn micro(&self) -> u64 {
        self.total.load(Ordering::SeqCst)
    }
    pub fn usd(&self) -> f64 {
        self.micro() as f64 / 1_000_000.0
    }
}

// ---------------------------------------------------------------------------------------------
// The scale
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
pub struct Scale {
    pub name: &'static str,
    /// Divides every repository's line count.
    pub divisor: usize,
    /// Lines in one source file.
    pub file_lines: usize,
    pub force_pieces: Option<usize>,
    /// Polls a slow batch answers "in progress" before it ends.
    pub slow_polls: usize,
    /// Submits answered with a 429 before one is accepted.
    pub burst: usize,
    /// Finder sends answered with a 429 or a 529 before the first good reply.
    pub finder_hiccups: usize,
    /// The fewest pieces the large repository must split into.
    pub core_min_pieces: usize,
}

pub const SMALL: Scale = Scale {
    name: "small",
    divisor: 40,
    file_lines: 50,
    force_pieces: Some(3),
    slow_polls: 3,
    burst: 3,
    finder_hiccups: 4,
    core_min_pieces: 3,
};

/// The small size for the app's rehearsal and its command line reference: [`SMALL`] without
/// forced pieces. `--force-pieces` is the command line's internal knob and the app has no such
/// setting, so both runs of the parity check let the finder cut its pieces as a real run does.
pub const APP_SMALL: Scale = Scale {
    name: "app-small",
    force_pieces: None,
    core_min_pieces: 1,
    ..SMALL
};

/// The faults of [`APP_SMALL`]: those of [`SMALL_FAULTS`], with the spend limit for the work that
/// remains after attempt A set for this size's figures (the unforced pieces cost less to resume
/// than the forced ones, so the small size's $0.60 lets the command line's resume run the whole
/// finder).
pub const APP_SMALL_FAULTS: Faults = Faults {
    limit_usd: Some(0.3),
    ..SMALL_FAULTS
};

pub const SMALL_FAULTS: Faults = Faults {
    finder_credit_after: Some(40),
    batch_credit_row: false,
    limit_usd: Some(0.6),
    // At this size the limit pauses the resume in the finder (#719).
    limit_stops_before: Some(STAGE_FINDER),
};

/// The limit for the work that remains after attempt A, from this rig's own figures (#587).
///
/// The previews run the rig's fixture tools, never the machine's own: before #587 a machine
/// with `ruff` and `eslint` on its PATH added about 4,150 lint findings, the group review was
/// priced at about $7.10 from them, and a $4.00 limit paused the resume before it; a Linux CI
/// runner had neither tool, so the same resume finished under the limit there (#631). On the rig
/// alone (deterministic): attempt A counts $3.29; the resume spends $1.30 (the rest of the
/// finder, the fixes and the clone judge) before the group review. Since #719 the fake ruff
/// reports 38 findings at its fixed rate, so the group review is priced at $1.83 (117 findings,
/// 38 of them the tool's, batched; $1.36 from 79 before). A limit between $1.30 and $3.13 lets
/// the resume do that work and pauses it before the group review, which the rehearsal checks
/// ([`Faults::limit_stops_before`]); $2.00 sits $0.70 from the lower edge.
pub const FULL_FAULTS: Faults = Faults {
    finder_credit_after: Some(150),
    batch_credit_row: false,
    limit_usd: Some(2.0),
    limit_stops_before: Some(STAGE_GROUP_REVIEW),
};

pub const FULL: Scale = Scale {
    name: "full",
    divisor: 1,
    file_lines: 200,
    force_pieces: None,
    slow_polls: 8,
    burst: 3,
    finder_hiccups: 6,
    core_min_pieces: 8,
};

// ---------------------------------------------------------------------------------------------
// The fixture: 13 repositories, about 200K lines at full size
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    Python,
    Js,
    CSharp,
    Java,
    Go,
    Ruby,
    Php,
}

impl Lang {
    pub fn ext(self) -> &'static str {
        match self {
            Lang::Rust => "rs",
            Lang::Python => "py",
            Lang::Js => "js",
            Lang::CSharp => "cs",
            Lang::Java => "java",
            Lang::Go => "go",
            Lang::Ruby => "rb",
            Lang::Php => "php",
        }
    }

    pub fn comment(self) -> &'static str {
        match self {
            Lang::Python | Lang::Ruby => "#",
            _ => "//",
        }
    }

    /// Statement templates. `{v}` and `{i}` are names, `{a}` and `{b}` numbers, `{n}` a unique
    /// number. A `\n` inside a template is a line break at the same indent plus its own spaces.
    pub fn statements(self) -> [&'static str; 8] {
        match self {
            Lang::Rust => [
                "let mut {v} = {a} + {b};",
                "if {v} > {a} {\n    {v} -= {b};\n}",
                "for {i} in 0..{a} {\n    {v} += {i} * {b};\n}",
                "{v} = helper_{n}({v}, {b});",
                "println!(\"step {n} {{}}\", {v});",
                "let {i} = {v}.min({a}).max({b});",
                "match {v} % {b} {\n    0 => {v} += 1,\n    _ => {v} -= 1,\n}",
                "assert!({v} >= 0, \"negative at {n}\");",
            ],
            Lang::Python => [
                "{v} = {a} + {b}",
                "if {v} > {a}:\n    {v} -= {b}",
                "for {i} in range({a}):\n    {v} += {i} * {b}",
                "{v} = helper_{n}({v}, {b})",
                "print('step {n}', {v})",
                "{i} = min(max({v}, {b}), {a})",
                "while {v} > {a} * {b}:\n    {v} //= 2",
                "assert {v} >= 0, 'negative at {n}'",
            ],
            Lang::Js => [
                "let {v} = {a} + {b};",
                "if ({v} > {a}) {\n  {v} -= {b};\n}",
                "for (let {i} = 0; {i} < {a}; {i}++) {\n  {v} += {i} * {b};\n}",
                "{v} = helper{n}({v}, {b});",
                "console.log('step {n}', {v});",
                "const {i} = Math.min(Math.max({v}, {b}), {a});",
                "switch ({v} % {b}) {\n  case 0: {v} += 1; break;\n  default: {v} -= 1;\n}",
                "if ({v} < 0) throw new Error('negative at {n}');",
            ],
            Lang::CSharp => [
                "var {v} = {a} + {b};",
                "if ({v} > {a})\n{\n    {v} -= {b};\n}",
                "for (var {i} = 0; {i} < {a}; {i}++)\n{\n    {v} += {i} * {b};\n}",
                "{v} = Helper{n}({v}, {b});",
                "Console.WriteLine(\"step {n} \" + {v});",
                "var {i} = Math.Min(Math.Max({v}, {b}), {a});",
                "switch ({v} % {b})\n{\n    case 0: {v} += 1; break;\n    default: {v} -= 1; break;\n}",
                "if ({v} < 0) throw new InvalidOperationException(\"negative at {n}\");",
            ],
            Lang::Java => [
                "int {v} = {a} + {b};",
                "if ({v} > {a}) {\n    {v} -= {b};\n}",
                "for (int {i} = 0; {i} < {a}; {i}++) {\n    {v} += {i} * {b};\n}",
                "{v} = helper{n}({v}, {b});",
                "System.out.println(\"step {n} \" + {v});",
                "int {i} = Math.min(Math.max({v}, {b}), {a});",
                "switch ({v} % {b}) {\n    case 0: {v} += 1; break;\n    default: {v} -= 1;\n}",
                "if ({v} < 0) throw new IllegalStateException(\"negative at {n}\");",
            ],
            Lang::Go => [
                "{v} := {a} + {b}",
                "if {v} > {a} {\n\t{v} -= {b}\n}",
                "for {i} := 0; {i} < {a}; {i}++ {\n\t{v} += {i} * {b}\n}",
                "{v} = helper{n}({v}, {b})",
                "fmt.Println(\"step {n}\", {v})",
                "{i} := min(max({v}, {b}), {a})",
                "switch {v} % {b} {\ncase 0:\n\t{v}++\ndefault:\n\t{v}--\n}",
                "if {v} < 0 {\n\tpanic(\"negative at {n}\")\n}",
            ],
            Lang::Ruby => [
                "{v} = {a} + {b}",
                "if {v} > {a}\n  {v} -= {b}\nend",
                "{a}.times do |{i}|\n  {v} += {i} * {b}\nend",
                "{v} = helper_{n}({v}, {b})",
                "puts \"step {n} #{{v}}\"",
                "{i} = [[{v}, {b}].max, {a}].min",
                "case {v} % {b}\nwhen 0 then {v} += 1\nelse {v} -= 1\nend",
                "raise 'negative at {n}' if {v} < 0",
            ],
            Lang::Php => [
                "${v} = {a} + {b};",
                "if (${v} > {a}) {\n    ${v} -= {b};\n}",
                "for (${i} = 0; ${i} < {a}; ${i}++) {\n    ${v} += ${i} * {b};\n}",
                "${v} = helper{n}(${v}, {b});",
                "echo 'step {n} ' . ${v};",
                "${i} = min(max(${v}, {b}), {a});",
                "switch (${v} % {b}) {\n    case 0: ${v} += 1; break;\n    default: ${v} -= 1;\n}",
                "if (${v} < 0) { throw new Exception('negative at {n}'); }",
            ],
        }
    }

    /// The first and last line of a function, and the indent of its body.
    pub fn function(self, name: &str) -> (String, Option<&'static str>, &'static str) {
        match self {
            Lang::Rust => (
                format!("pub fn {name}(input: i64) -> i64 {{"),
                Some("}"),
                "    ",
            ),
            Lang::Python => (format!("def {name}(input):"), None, "    "),
            Lang::Js => (format!("function {name}(input) {{"), Some("}"), "  "),
            Lang::CSharp => (
                format!("public static long {name}(long input) {{"),
                Some("}"),
                "    ",
            ),
            Lang::Java => (
                format!("static long {name}(long input) {{"),
                Some("}"),
                "    ",
            ),
            Lang::Go => (format!("func {name}(input int) int {{"), Some("}"), "\t"),
            Lang::Ruby => (format!("def {name}(input)"), Some("end"), "  "),
            Lang::Php => (format!("function {name}($input) {{"), Some("}"), "    "),
        }
    }
}

/// A small deterministic generator, so a fixture is the same on every run.
pub struct Rng(u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Exactly `n_lines` non-blank lines of plausible code in `lang`, seeded by `seed`.
pub fn render_file(lang: Lang, seed: u64, n_lines: usize) -> String {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let templates = lang.statements();
    let mut lines: Vec<String> = vec![format!("{} acme module {seed}", lang.comment())];
    if lang == Lang::Php {
        lines[0] = "<?php".to_string();
    }
    if lang == Lang::Go {
        lines.push("package acme".to_string());
    }
    let mut f = 0u64;
    while lines.len() < n_lines {
        f += 1;
        let (head, tail, indent) = lang.function(&format!("handle_{seed}_{f}"));
        lines.push(head);
        let statements = 3 + rng.below(6);
        for _ in 0..statements {
            let template = templates[rng.below(8) as usize];
            let text = template
                .replace("{v}", &format!("v{}", rng.below(9)))
                .replace("{i}", &format!("i{}", rng.below(4)))
                .replace("{a}", &(2 + rng.below(900)).to_string())
                .replace("{b}", &(1 + rng.below(97)).to_string())
                .replace("{n}", &rng.below(100_000).to_string());
            for line in text.split('\n') {
                lines.push(format!("{indent}{line}"));
            }
        }
        lines.push(format!("{indent}return input;"));
        if let Some(tail) = tail {
            lines.push(tail.to_string());
        }
    }
    lines.truncate(n_lines);
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub struct RepoSpec {
    pub name: &'static str,
    pub lang: Lang,
    /// Lines at full size.
    pub lines: usize,
}

pub const REPOS: [RepoSpec; 13] = [
    RepoSpec {
        name: "core",
        lang: Lang::Rust,
        lines: 80_000,
    },
    RepoSpec {
        name: "api",
        lang: Lang::CSharp,
        lines: 12_000,
    },
    RepoSpec {
        name: "web",
        lang: Lang::Js,
        lines: 12_000,
    },
    RepoSpec {
        name: "ui",
        lang: Lang::Js,
        lines: 8_000,
    },
    RepoSpec {
        name: "billing",
        lang: Lang::Java,
        lines: 12_000,
    },
    RepoSpec {
        name: "ledger",
        lang: Lang::Go,
        lines: 10_000,
    },
    RepoSpec {
        name: "etl",
        lang: Lang::Python,
        lines: 12_000,
    },
    RepoSpec {
        name: "ml",
        lang: Lang::Python,
        lines: 8_000,
    },
    RepoSpec {
        name: "mail",
        lang: Lang::Ruby,
        lines: 8_000,
    },
    RepoSpec {
        name: "cms",
        lang: Lang::Php,
        lines: 10_000,
    },
    RepoSpec {
        name: "auth",
        lang: Lang::Go,
        lines: 8_000,
    },
    RepoSpec {
        name: "sdk",
        lang: Lang::Java,
        lines: 10_000,
    },
    RepoSpec {
        name: "tools",
        lang: Lang::Python,
        lines: 10_000,
    },
];

pub struct Fixture {
    /// (name as the run shows it, folder).
    pub repos: Vec<(String, PathBuf)>,
    /// Source files the run should admit, and their lines.
    pub admitted_files: usize,
    pub admitted_lines: usize,
    /// Files the run must name as left out: repo, path, reason.
    pub left_out: Vec<(String, String, SkipReason)>,
}

pub fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Commit everything staged in `dir` with a fixed author, committer and time, so the fixture's
/// commits are the same on every build of it: two runs over two builds of the fixture inspect the
/// same commits, as the app's parity check needs.
pub fn commit_at_a_fixed_time(dir: &Path) {
    let out = std::process::Command::new("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(dir)
        .args(["commit", "-q", "-m", "fixture"])
        .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
        .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git commit: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

pub fn build_fixture(root: &Path, scale: &Scale) -> Fixture {
    let outside = root.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    let outside_file = outside.join("notes.txt");
    std::fs::write(
        &outside_file,
        format!("{OUTSIDE_SENTINEL}\nnot part of any repository\n"),
    )
    .unwrap();

    let mut fx = Fixture {
        repos: Vec::new(),
        admitted_files: 0,
        admitted_lines: 0,
        left_out: Vec::new(),
    };
    for (r, spec) in REPOS.iter().enumerate() {
        let dir = root.join(format!("acme-{}", spec.name));
        let display = format!("acme/{}", spec.name);
        let total = (spec.lines / scale.divisor).max(scale.file_lines * 6);
        let files = total.div_ceil(scale.file_lines);
        for i in 0..files {
            let lines = scale.file_lines.min(total - i * scale.file_lines);
            let at = dir.join(format!("src/mod_{}/file_{i}.{}", i % 8, spec.lang.ext()));
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(
                &at,
                render_file(spec.lang, (r as u64) * 100_000 + i as u64, lines),
            )
            .unwrap();
            fx.admitted_files += 1;
            fx.admitted_lines += lines;
        }
        match spec.name {
            // One file over the 1 MiB limit.
            "api" => {
                let mut big = String::new();
                let mut n = 0u64;
                while big.len() < 1_300_000 {
                    big.push_str(&format!("    public const int Entry{n} = {n};\n"));
                    n += 1;
                }
                std::fs::create_dir_all(dir.join("data")).unwrap();
                std::fs::write(dir.join("data/lookup_table.cs"), big).unwrap();
                fx.left_out.push((
                    display.clone(),
                    "data/lookup_table.cs".into(),
                    SkipReason::Oversize,
                ));
            }
            // Two tracked symbolic links: one out of the repository, one inside it.
            "web" => {
                // Relative, so the link (and so the commit) is the same in every build.
                std::os::unix::fs::symlink("../outside/notes.txt", dir.join("outside_link.js"))
                    .unwrap();
                std::os::unix::fs::symlink("src/mod_0/file_0.js", dir.join("latest.js")).unwrap();
                fx.left_out.push((
                    display.clone(),
                    "outside_link.js".into(),
                    SkipReason::Symlink,
                ));
                fx.left_out
                    .push((display.clone(), "latest.js".into(), SkipReason::Symlink));
            }
            // A file in a legacy code page: not UTF-8 text.
            "mail" => {
                std::fs::create_dir_all(dir.join("legacy")).unwrap();
                let mut bytes = b"# caf\xe9 notes in a legacy code page\n".to_vec();
                bytes.extend_from_slice(b"def old_handler(x)\n  x\nend\n");
                std::fs::write(dir.join("legacy/notes.rb"), bytes).unwrap();
                fx.left_out.push((
                    display.clone(),
                    "legacy/notes.rb".into(),
                    SkipReason::NotText,
                ));
            }
            _ => {}
        }
        git(&dir, &["init", "-q", "-b", "main"]);
        git(&dir, &["config", "user.email", "rehearsal@camerata.local"]);
        git(&dir, &["config", "user.name", "Rehearsal"]);
        git(&dir, &["add", "."]);
        commit_at_a_fixed_time(&dir);
        fx.repos.push((display, dir));
    }
    fx
}

// ---------------------------------------------------------------------------------------------
// The scan tools' findings (#719)
// ---------------------------------------------------------------------------------------------

/// The fake ruff's fixed finding rate: of a repository's `.py` files, in byte order of their
/// paths, the one at index [`TOOL_FINDING_SEED`] and every [`TOOL_FINDING_EVERY`]th after it get
/// one finding each. Fixed, so the group review is priced from the same tool rows on every run.
pub const TOOL_FINDING_EVERY: usize = 4;
/// See [`TOOL_FINDING_EVERY`].
pub const TOOL_FINDING_SEED: usize = 1;

fn python_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            python_files(root, &path, out);
        } else if path.extension().is_some_and(|e| e == "py") {
            let rel = path.strip_prefix(root).unwrap();
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// The (repo, path) of every finding the fake ruff reports on `fx`, sorted. Computed here from
/// the fixture and the rate, never read back from the fake.
pub fn expected_tool_findings(fx: &Fixture) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (repo, dir) in &fx.repos {
        let mut files = Vec::new();
        python_files(dir, dir, &mut files);
        files.sort();
        for (i, path) in files.into_iter().enumerate() {
            if i % TOOL_FINDING_EVERY == TOOL_FINDING_SEED % TOOL_FINDING_EVERY {
                out.push((repo.clone(), path));
            }
        }
    }
    out.sort();
    out
}

/// The (repo, path) of the rows `tool` found, in an export's `inspection.json` (their
/// provenance is `Preview: <tool>`), sorted.
pub fn tool_rows(inspection: &Value, tool: &str) -> Vec<(String, String)> {
    let provenance = format!("Preview: {tool}");
    let mut out: Vec<(String, String)> = inspection["findings"]
        .as_array()
        .expect("findings array")
        .iter()
        .filter(|r| r["provenance"].as_str() == Some(provenance.as_str()))
        .map(|r| {
            (
                r["repo"].as_str().unwrap_or_default().to_string(),
                r["path"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    out.sort();
    out
}

// ---------------------------------------------------------------------------------------------
// The scripted model for the stages under the finder, and the fake batch API behind it
// ---------------------------------------------------------------------------------------------

pub struct Model {
    pub spend: Arc<Spend>,
    pub calls: AtomicUsize,
}

/// A well-formed judge reply for `req`: every candidate id the batch asks about, answered with the
/// second word of the vocabulary the system prompt lists.
pub fn judge_reply(req: &LlmRequest) -> String {
    let word = req
        .system
        .as_deref()
        .unwrap_or("")
        .lines()
        .filter_map(|l| l.strip_prefix("- \""))
        .filter_map(|rest| rest.split('"').next())
        .nth(1)
        .unwrap_or("unsure")
        .to_string();
    let batch = req
        .prompt
        .split_once(camerata_server::onboard::clone_advisory::prompt::BATCH_MARKER)
        .map(|(_, rest)| rest)
        .unwrap_or_default();
    let verdicts: Vec<Value> = batch
        .lines()
        .filter(|l| l.starts_with('{'))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|c| c["id"].as_str().map(str::to_string))
        .map(|id| json!({"id": id, "verdict": word, "concept": ""}))
        .collect();
    json!({ "verdicts": verdicts }).to_string()
}

impl Model {
    /// The model's answer to a request, as a pure function of the request.
    pub fn answer(&self, req: &LlmRequest, micro: u64) -> LlmResponse {
        // The rule fit judge (#616) is answered "no listed rule fits" on the batch path too: a
        // finder that names a rule the library lacks (the proof apps of #1663 do) sends it there.
        if let Some(mut reply) = camerata_server::rule_fit::judge::stand_in_response(req) {
            reply.cost_usd = Some(micro as f64 / 1_000_000.0);
            return reply;
        }
        let (kind, _repo, _files) = classify(req);
        self.calls.fetch_add(1, Ordering::SeqCst);
        let text = match kind {
            PartKind::Calibration => json!({
                "severity": "medium", "real": "yes", "reason": "checked", "effort": "low",
            })
            .to_string(),
            PartKind::Fix => {
                // A fix is addressed by the opaque id its block opens with, which is also the
                // label of the block's frame: `<<<UNTRUSTED token "finding a1b2c3">>>`.
                let fixes: Vec<Value> = req
                    .prompt
                    .lines()
                    .filter(|l| l.starts_with("<<<UNTRUSTED "))
                    .filter_map(|l| l.split("\"finding ").nth(1))
                    .filter_map(|rest| rest.split('"').next())
                    .map(|id| json!({"id": id, "fix": "Check the input before it is used."}))
                    .collect();
                json!({ "fixes": fixes }).to_string()
            }
            PartKind::GroupReview => camerata_server::ai_audit::group_review::stand_in_reply(
                req.system.as_deref(),
                &req.prompt,
            )
            .unwrap_or_default(),
            // The clone judge's batch: it is asked for one verdict per candidate id, and an empty
            // `verdicts` array answers none of them (the judge turns that reply down and repairs
            // it). The scripted judge answers every asked id with the rule's second word (the
            // non-affirmative one: "different", "different_concept"), so no finding ships.
            PartKind::Other
                if req.system.as_deref().is_some_and(|s| {
                    s.starts_with(camerata_server::onboard::clone_advisory::prompt::JUDGE_SYSTEM_PREFIX)
                }) =>
            {
                judge_reply(req)
            }
            _ => r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#.to_string(),
        };
        LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text,
            model: req.model.clone(),
            backend: "stub".to_string(),
            cost_usd: Some(micro as f64 / 1_000_000.0),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        }
    }
}

#[async_trait]
impl LlmPort for Model {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        let micro = self.spend.charge(REALTIME_CALL_MICRO);
        Ok(self.answer(&req, micro))
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

pub fn request_of(item: &BatchItem) -> LlmRequest {
    let text = match item.params.messages[0].content.as_str() {
        Some(t) => t.to_string(),
        None => item.params.messages[0]
            .content
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| b["text"].as_str())
            .collect::<String>(),
    };
    let mut req = LlmRequest::new(text);
    req.system.clone_from(&item.params.system);
    req
}

/// A provider's 429, as the engine's own transport reports it: typed, with the `retry-after`.
pub fn rate_limited(retry_after_secs: u64) -> anyhow::Error {
    let mut record = AttemptRecord::new("api", "batch");
    record.http_status = Some(429);
    record.error_type = Some("rate_limit_error".to_string());
    record.message = "This request would exceed your rate limit".to_string();
    record.retry_after_secs = Some(retry_after_secs);
    let mut failure = LlmCallFailure::new(
        FailureClass::RateLimited,
        "Anthropic API HTTP 429 Too Many Requests: rate_limit_error",
    );
    failure.attempts = vec![record];
    failure.retryable = true;
    failure.http = Some((429, "rate_limit_error".to_string()));
    anyhow::Error::new(failure)
}

/// The fake Message Batches API: it answers every item as the scripted model would, and plays
/// the faults of the rehearsal.
pub struct Batches {
    pub model: Model,
    pub spend: Arc<Spend>,
    pub items: Mutex<HashMap<String, Vec<BatchItem>>>,
    /// The kind and custom id of every item of every submit that was accepted, in order.
    pub accepted: Mutex<Vec<(PartKind, String)>>,
    pub submits_ok: AtomicUsize,
    // 1. the 429 burst
    pub burst_left: AtomicUsize,
    pub burst_played: AtomicUsize,
    // 2. the slow batch: the second accepted batch stays in progress for `slow_polls` polls
    pub slow_polls: usize,
    pub polls: Mutex<HashMap<String, usize>>,
    // 3. the credit row: the first item of the third batch that holds fix requests
    pub credit_armed: AtomicBool,
    pub fix_batches: AtomicUsize,
    pub credit_batch: Mutex<Option<String>>,
    pub credit_custom_id: Mutex<Option<String>>,
    // each (batch, item) is billed once, however often its rows are fetched
    pub billed: Mutex<HashSet<(String, String)>>,
}

impl Batches {
    pub fn new(spend: Arc<Spend>, scale: &Scale) -> Self {
        Self {
            model: Model {
                spend: spend.clone(),
                calls: AtomicUsize::new(0),
            },
            spend,
            items: Mutex::new(HashMap::new()),
            accepted: Mutex::new(Vec::new()),
            submits_ok: AtomicUsize::new(0),
            burst_left: AtomicUsize::new(scale.burst),
            burst_played: AtomicUsize::new(0),
            slow_polls: scale.slow_polls,
            polls: Mutex::new(HashMap::new()),
            credit_armed: AtomicBool::new(true),
            fix_batches: AtomicUsize::new(0),
            credit_batch: Mutex::new(None),
            credit_custom_id: Mutex::new(None),
            billed: Mutex::new(HashSet::new()),
        }
    }

    pub fn times_accepted(&self, custom_id: &str) -> usize {
        self.accepted
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, id)| id == custom_id)
            .count()
    }
}

#[async_trait]
impl BatchApi for Batches {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        &self.model
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        Some(1_000)
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        // 1. A burst of 429s on the first submits: nothing is accepted, the stage waits.
        if self
            .burst_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            self.burst_played.fetch_add(1, Ordering::SeqCst);
            return Err(rate_limited(1));
        }
        let n = self.submits_ok.fetch_add(1, Ordering::SeqCst);
        let id = format!("msgbatch_rehearsal_{n}");
        let kinds: Vec<(PartKind, String)> = items
            .iter()
            .map(|i| (classify(&request_of(i)).0, i.custom_id.clone()))
            .collect();
        if kinds.iter().any(|(k, _)| *k == PartKind::Fix) {
            let ordinal = self.fix_batches.fetch_add(1, Ordering::SeqCst) + 1;
            if ordinal == 3 && self.credit_armed.load(Ordering::SeqCst) {
                *self.credit_batch.lock().unwrap() = Some(id.clone());
                *self.credit_custom_id.lock().unwrap() = kinds
                    .iter()
                    .find(|(k, _)| *k == PartKind::Fix)
                    .map(|(_, c)| c.clone());
            }
        }
        self.accepted.lock().unwrap().extend(kinds);
        self.items.lock().unwrap().insert(id.clone(), items);
        Ok(id)
    }
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        // 2. The second batch stays in progress for many polls.
        let polled = {
            let mut polls = self.polls.lock().unwrap();
            let seen = polls.entry(batch_id.to_string()).or_insert(0);
            *seen += 1;
            *seen
        };
        let slow = batch_id.ends_with("_1") && polled <= self.slow_polls;
        Ok(BatchStatus {
            processing_status: if slow { "in_progress" } else { "ended" }.to_string(),
            request_counts: BatchRequestCounts {
                processing: u32::from(slow),
                ..BatchRequestCounts::default()
            },
        })
    }
    async fn fetch(&self, batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        let items = self
            .items
            .lock()
            .unwrap()
            .get(batch_id)
            .cloned()
            .unwrap_or_default();
        let credit_target = {
            let batch = self.credit_batch.lock().unwrap();
            if batch.as_deref() == Some(batch_id) && self.credit_armed.load(Ordering::SeqCst) {
                self.credit_custom_id.lock().unwrap().clone()
            } else {
                None
            }
        };
        let mut rows = Vec::new();
        for item in &items {
            if credit_target.as_deref() == Some(item.custom_id.as_str()) {
                // 3. A credit error on one row. The credit comes back for the resume.
                self.credit_armed.store(false, Ordering::SeqCst);
                rows.push(BatchResultRow {
                    custom_id: item.custom_id.clone(),
                    response: None,
                    error: Some(CREDIT_ERROR.to_string()),
                    billed: None,
                });
                continue;
            }
            let micro = if self
                .billed
                .lock()
                .unwrap()
                .insert((batch_id.to_string(), item.custom_id.clone()))
            {
                self.spend.charge(BATCH_ROW_MICRO)
            } else {
                self.spend.priced(BATCH_ROW_MICRO)
            };
            let mut response = self.model.answer(&request_of(item), micro);
            response.backend = "api/batch".to_string();
            rows.push(BatchResultRow {
                custom_id: item.custom_id.clone(),
                response: Some(response),
                error: None,
                billed: None,
            });
        }
        Ok(rows)
    }
}

// ---------------------------------------------------------------------------------------------
// The real finder transport over a scripted wire
// ---------------------------------------------------------------------------------------------

/// What every scripted wire of the run shares.
pub struct Shared {
    pub spend: Arc<Spend>,
    /// Sends still to be answered with a 429 or a 529, one after another.
    pub hiccups_left: AtomicUsize,
    pub hiccups_played: AtomicUsize,
    /// Zero (every run of the rehearsal): each 429 hiccup asks for a two second wait and every
    /// wait is answered at once. Above zero (a click-through that watches a wait, #948): each 429
    /// hiccup asks for this many seconds and the transport really waits them out.
    pub hiccup_wait_secs: AtomicU64,
    /// Waits the transport asked for (answered at once unless `hiccup_wait_secs` is set).
    pub pauses: AtomicUsize,
    /// Requests the wire answered well.
    pub turns: AtomicUsize,
    /// The largest request body seen, in bytes.
    pub largest_body: AtomicUsize,
    pub sentinel_seen: AtomicBool,
    /// The account runs out of credit after this many good replies (usize::MAX: never).
    pub credit_after: AtomicUsize,
    pub credit_errors: AtomicUsize,
    /// (path, quoted line) of every problem the script wrote. The first line of each fixture file
    /// holds its own seed, so this names one problem in one file of one repository.
    pub problems: Mutex<BTreeSet<(String, String)>>,
    /// Pieces the script ran, by the kind of call.
    pub piece_runs: AtomicUsize,
    pub joints_runs: AtomicUsize,
}

pub struct ScriptWire {
    /// One entry per model turn: the tool calls the model makes in it.
    pub turns: Vec<Vec<Value>>,
    pub shared: Arc<Shared>,
}

pub fn message_reply(
    content: Vec<Value>,
    stop_reason: &str,
    input: u64,
    output: u64,
    micro: u64,
) -> LlmResponse {
    let v = json!({
        "id": "msg_rehearsal", "type": "message", "role": "assistant",
        "model": DEFAULT_FINDER_MODEL, "content": content, "stop_reason": stop_reason,
        "usage": {
            "input_tokens": input, "output_tokens": output,
            "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0
        }
    });
    LlmResponse {
        text: v.to_string(),
        model: DEFAULT_FINDER_MODEL.to_string(),
        backend: "anthropic/api/agentic".to_string(),
        cost_usd: Some(micro as f64 / 1_000_000.0),
        input_tokens: Some(input),
        output_tokens: Some(output),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
    }
}

#[async_trait]
impl ScriptedWire for ScriptWire {
    async fn send(&self, body: &Value, _use_caching: bool) -> Result<LlmResponse, ScriptedFailure> {
        // A burst of 429s and 529s at the start: the transport waits and sends the same body.
        if self
            .shared
            .hiccups_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
        {
            let n = self.shared.hiccups_played.fetch_add(1, Ordering::SeqCst);
            let (status, kind) = if n.is_multiple_of(2) {
                (429, "rate_limit_error")
            } else {
                (529, "overloaded_error")
            };
            return Err(ScriptedFailure::Http {
                status,
                body: json!({"type": "error", "error": {"type": kind, "message": "slow down"}})
                    .to_string(),
                retry_after: n.is_multiple_of(2).then(|| {
                    match self.shared.hiccup_wait_secs.load(Ordering::SeqCst) {
                        0 => Duration::from_secs(2),
                        secs => Duration::from_secs(secs),
                    }
                }),
            });
        }
        // The credit runs out: the provider answers 400 with its own words, every time.
        if self.shared.turns.load(Ordering::SeqCst)
            >= self.shared.credit_after.load(Ordering::SeqCst)
        {
            self.shared.credit_errors.fetch_add(1, Ordering::SeqCst);
            return Err(ScriptedFailure::Http {
                status: 400,
                body: json!({"type": "error", "error": {
                    "type": "invalid_request_error",
                    "message": CREDIT_ERROR,
                }})
                .to_string(),
                retry_after: None,
            });
        }
        let text = body.to_string();
        self.shared
            .largest_body
            .fetch_max(text.len(), Ordering::SeqCst);
        if text.contains(OUTSIDE_SENTINEL) {
            self.shared.sentinel_seen.store(true, Ordering::SeqCst);
        }
        let assistant_turns = body["messages"]
            .as_array()
            .map_or(0, |m| m.iter().filter(|x| x["role"] == "assistant").count());
        let micro = self.shared.spend.charge(FINDER_TURN_MICRO);
        self.shared.turns.fetch_add(1, Ordering::SeqCst);
        Ok(match self.turns.get(assistant_turns) {
            Some(calls) => {
                let blocks: Vec<Value> = calls
                    .iter()
                    .enumerate()
                    .map(|(k, c)| {
                        let mut call = c.clone();
                        call["id"] = json!(format!("toolu_{assistant_turns}_{k}"));
                        call
                    })
                    .collect();
                message_reply(blocks, "tool_use", 20_000, 800, micro)
            }
            None => message_reply(
                vec![json!({"type": "text", "text": "Done."})],
                "end_turn",
                20_000,
                200,
                micro,
            ),
        })
    }
}

pub fn tool(name: &str, input: Value) -> Value {
    json!({"type": "tool_use", "name": name, "input": input})
}

/// The script for one call: every Read it needs to cover its files, the problems, the checklist
/// answers, the card and the list of unread files. Computed from the room the run built.
pub fn script_for(room: &Room, joints: bool, shared: &Shared) -> Vec<Vec<Value>> {
    let write = |file: &str, text: String| {
        tool(
            "Write",
            json!({"file_path": format!("_camerata/out/{file}"), "content": text}),
        )
    };
    if joints {
        // The joints call: nothing across parts to report, and every lead (there are none)
        // answered.
        return vec![vec![
            write("problems-1.json", "[]".to_string()),
            write("leads-answers.json", json!({"answers": []}).to_string()),
        ]];
    }
    let counts = room.piece_line_counts();
    // Every read, paged as the room pages it, so each file is covered in full.
    let mut reads: Vec<Value> = Vec::new();
    for (path, lines) in &counts {
        let mut first = 1usize;
        while first <= *lines {
            let out = room.read(path, first, 2_000).unwrap();
            if out.lines_returned == 0 {
                break;
            }
            reads.push(tool(
                "Read",
                json!({"file_path": path, "offset": first, "limit": 2_000}),
            ));
            first += out.lines_returned;
        }
    }
    let mut turns: Vec<Vec<Value>> = reads.chunks(8).map(<[Value]>::to_vec).collect();

    // Two problems: at the first line of the first two files, quoting that line.
    let mut problems: Vec<Value> = Vec::new();
    for (n, (path, _)) in counts.iter().take(2).enumerate() {
        let page = room.read(path, 1, 50).unwrap().text;
        let Some((line, code)) = page.lines().find_map(|l| {
            let (number, text) = l.split_once('\t')?;
            let text = text.trim();
            if text.is_empty() {
                return None;
            }
            Some((number.trim().parse::<usize>().ok()?, text.to_string()))
        }) else {
            continue;
        };
        let title = format!("Input is not checked in {path}");
        shared
            .problems
            .lock()
            .unwrap()
            .insert((path.clone(), code.clone()));
        problems.push(json!({
            "n": n + 1, "path": path, "line": line, "end_line": line, "severity": "high",
            "title": title, "code": code,
            "what": "The function trusts the value its caller passes in.",
            "why": "A caller can pass a value the function does not expect.",
            "business": "The product's data can quietly go wrong.",
            "fix": "Check the value before it is used.", "sure": "yes", "effort": "low",
            "label": "SEC-NO-RAW-SQL-CONCAT-1"
        }));
    }
    turns.push(vec![write(
        "problems-1.json",
        Value::Array(problems).to_string(),
    )]);

    // The checklist: opened after the problems, page by page (it is plain text, 2,000 lines to a
    // page), then every rule answered clean at a line read.
    let mut checklist = String::new();
    let mut checklist_reads: Vec<Value> = Vec::new();
    let mut page_first = 1usize;
    loop {
        let page = room
            .read_plain("_camerata/checklist.md", page_first, 2_000)
            .unwrap();
        if page.lines_returned == 0 {
            break;
        }
        checklist.push_str(&page.text);
        checklist_reads.push(tool(
            "Read",
            json!({"file_path": "_camerata/checklist.md", "offset": page_first, "limit": 2_000}),
        ));
        page_first += page.lines_returned;
        if page_first > page.total_lines {
            break;
        }
    }
    let first = counts.first().map(|(p, _)| p.clone()).unwrap_or_default();
    let answers: Vec<Value> = checklist
        .lines()
        .filter_map(|l| l.strip_prefix("## "))
        .filter_map(|l| l.split_once(": ").map(|(id, _)| id.to_string()))
        .map(|id| json!({"rule": id, "answer": "clean", "places": [{"path": first, "line": 1}]}))
        .collect();
    turns.extend(checklist_reads.chunks(8).map(<[Value]>::to_vec));
    turns.push(vec![
        write(
            "checklist.json",
            json!({"citations": [], "answers": answers}).to_string(),
        ),
        write("card.md", "It trusts its callers.".to_string()),
        write("unread.json", "[]".to_string()),
    ]);
    turns
}

/// The agent the run is given for each repository: the REAL API transport, a new one for each
/// call (each over its own script), all on the run's shared meter.
pub type PauseFn = Arc<dyn Fn(Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

pub struct Rehearsal {
    pub meter: Arc<UsageMeter>,
    pub shared: Arc<Shared>,
    pub kept: Mutex<HashMap<String, Arc<ApiPieceAgent>>>,
}

impl Rehearsal {
    pub fn agent_over(&self, turns: Vec<Vec<Value>>) -> Arc<ApiPieceAgent> {
        let wire = Arc::new(ScriptWire {
            turns,
            shared: self.shared.clone(),
        });
        let shared = self.shared.clone();
        // Every wait is counted, and answered at once unless a test watches it run.
        let pause: PauseFn = Arc::new(move |d| {
            shared.pauses.fetch_add(1, Ordering::SeqCst);
            let real = shared.hiccup_wait_secs.load(Ordering::SeqCst) > 0;
            Box::pin(async move {
                if real {
                    tokio::time::sleep(d).await;
                }
            })
        });
        Arc::new(
            ApiPieceAgent::new(DEFAULT_FINDER_MODEL, "sk-ant-rehearsal-not-a-real-key")
                .with_meter(self.meter.clone())
                .with_scripted_wire(wire)
                .with_pause(pause),
        )
    }
}

#[async_trait]
impl PieceAgent for Rehearsal {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let joints = brief.starts_with(JOINTS_BRIEF);
        if joints {
            self.shared.joints_runs.fetch_add(1, Ordering::SeqCst);
        } else {
            self.shared.piece_runs.fetch_add(1, Ordering::SeqCst);
        }
        let agent = self.agent_over(script_for(room, joints, &self.shared));
        let run = agent.run(room, brief, limits).await?;
        self.kept
            .lock()
            .unwrap()
            .insert(run.conversation.as_str().to_string(), agent);
        Ok(run)
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let agent = self
            .kept
            .lock()
            .unwrap()
            .get(prior.conversation.as_str())
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no conversation kept for this handle"))?;
        let run = agent.follow_up(room, prior, turn, limits).await?;
        self.kept
            .lock()
            .unwrap()
            .insert(run.conversation.as_str().to_string(), agent);
        Ok(run)
    }

    fn release(&self, conversation: &camerata_server::ai_audit::agent_finder::ConversationHandle) {
        if let Some(agent) = self.kept.lock().unwrap().remove(conversation.as_str()) {
            agent.release(conversation);
        }
    }

    fn meters_its_own_turns(&self) -> bool {
        true
    }
}

// ---------------------------------------------------------------------------------------------
// Peak memory, the run and the checks
// ---------------------------------------------------------------------------------------------

/// Samples this process's resident memory with `ps` until stopped; the peak is in KiB.
pub struct MemorySampler {
    pub stop: Arc<AtomicBool>,
    pub peak_kib: Arc<AtomicU64>,
    pub handle: Option<std::thread::JoinHandle<()>>,
}

impl MemorySampler {
    pub fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak_kib = Arc::new(AtomicU64::new(0));
        let (s, p) = (stop.clone(), peak_kib.clone());
        let handle = std::thread::spawn(move || {
            let pid = std::process::id().to_string();
            while !s.load(Ordering::SeqCst) {
                if let Ok(out) = std::process::Command::new("ps")
                    .args(["-o", "rss=", "-p", &pid])
                    .output()
                {
                    if let Ok(kib) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                        p.fetch_max(kib, Ordering::SeqCst);
                    }
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        Self {
            stop,
            peak_kib,
            handle: Some(handle),
        }
    }

    pub fn finish(mut self) -> u64 {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.peak_kib.load(Ordering::SeqCst)
    }
}

/// Run `fut` on a runtime with a large stack: the whole pipeline is one deep chain of futures.
pub fn on_a_big_stack<T: Send + 'static, F: Future<Output = T> + Send + 'static>(fut: F) -> T {
    std::thread::Builder::new()
        .stack_size(256 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(fut)
        })
        .unwrap()
        .join()
        .unwrap()
}

pub fn store() -> camerata_server::credentials::MemoryCredentialStore {
    camerata_server::credentials::MemoryCredentialStore::new()
}

pub fn inspect_args(fx: &Fixture, export: &Path, scale: &Scale) -> InspectArgs {
    InspectArgs {
        repo: fx.repos[0].1.clone(),
        also_repos: fx.repos[1..].iter().map(|(_, p)| p.clone()).collect(),
        repo_names: fx.repos.iter().map(|(n, _)| n.clone()).collect(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: true,
        realtime: false,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: Vec::new(),
        client: "Example Client Ltd".to_string(),
        // The maintainer's own run: an incomplete run still writes an internal export.
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs {
            finder: FinderChoice::Agent,
            force_pieces: scale.force_pieces,
            ..FinderArgs::default()
        },
        exclude: Vec::new(),
    }
}

/// The outcome of a result, or a failure that says what the run said.
pub fn outcome_of(result: Result<InspectOutcome, InspectError>, what: &str) -> InspectOutcome {
    match result {
        Ok(outcome) => outcome,
        Err(err) => panic!("{what}: the run ended with an error instead of an outcome: {err}"),
    }
}

/// What an attempt paid for itself: its usage figure less the stored replies it counts again
/// (`resumed_cost_usd`). Summed over every attempt of a run this is the money the run spent.
pub fn paid_by(outcome: &InspectOutcome) -> f64 {
    outcome
        .actual_usage
        .as_ref()
        .map_or(0.0, |u| u.cost_usd - u.resumed_cost_usd)
}

pub fn zip_text(path: &Path, name: &str) -> String {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

pub fn ledger_of(outcome: &InspectOutcome) -> ScanLedger {
    serde_json::from_slice(&std::fs::read(&outcome.ledger_path).unwrap()).unwrap()
}

pub fn typst_available(test: &str) -> bool {
    camerata_test_env::typst_on_path_for(test)
}

/// Which faults a run plays, besides the 429 burst and the slow batch that every run has.
#[derive(Clone, Copy)]
pub struct Faults {
    /// The account runs out of credit after this many good finder replies, and gets it back
    /// before the first resume.
    pub finder_credit_after: Option<usize>,
    /// A credit error on one row of the third batch that holds fix requests.
    pub batch_credit_row: bool,
    /// Resume once under this spend limit, for the work that remains, which stops the run part
    /// way before the resume that finishes it.
    pub limit_usd: Option<f64>,
    /// The stage that limited resume must pause before, as the run records it (the cost
    /// checkpoint's `stopped_before`), when the size pins it (#719).
    pub limit_stops_before: Option<&'static str>,
}

/// The environment of a zero-token run.
pub fn zero_token_env(state: &Path) -> Vec<camerata_test_env::EnvGuard> {
    // A real HTTP client built for a provider would find a closed port, and no keychain is asked.
    vec![
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_SEMGREP", "1"),
        camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1"),
        camerata_test_env::EnvGuard::set(camerata_server::credentials::NO_KEYCHAIN_ENV, "1"),
        // No download, ever (#587): the tools come from the rig's fixture source.
        camerata_test_env::EnvGuard::set(camerata_server::pinned_tools::OFFLINE_ENV, "1"),
        camerata_test_env::EnvGuard::set("HTTPS_PROXY", "http://127.0.0.1:9"),
        camerata_test_env::EnvGuard::set("HTTP_PROXY", "http://127.0.0.1:9"),
        camerata_test_env::EnvGuard::set("ALL_PROXY", "http://127.0.0.1:9"),
    ]
}

/// Everything one rehearsal needs: the fixture, the scripts and the seams.
pub struct Rig {
    pub fx: Fixture,
    pub spend: Arc<Spend>,
    pub shared: Arc<Shared>,
    pub fake: Arc<Batches>,
    pub seam: BatchSeam,
    pub factory: AgentFactoryOverride,
    pub export: PathBuf,
    /// The scan tools, served from memory as fakes (#587): the previews run offline, and the
    /// fake ruff reports [`expected_tool_findings`] (#719).
    pub tools: camerata_server::pinned_tools::fixtures::FakeTools,
    /// The rehearsal's key is made up and every model is scripted: any Anthropic API call that
    /// gets past the scripts goes to a local address that refuses it at once, naming it (#887).
    _dead_api: camerata_server::api_base::DeadApiGuard,
    _work: tempfile::TempDir,
    _out: tempfile::TempDir,
}

impl Rig {
    pub fn new(scale: &Scale, faults: &Faults) -> Self {
        let work = tempfile::tempdir().unwrap();
        let fixture_began = Instant::now();
        let fx = build_fixture(work.path(), scale);
        eprintln!(
            "[rehearsal:{}] fixture: {} repos, {} source files, {} lines, built in {:.1}s",
            scale.name,
            fx.repos.len(),
            fx.admitted_files,
            fx.admitted_lines,
            fixture_began.elapsed().as_secs_f64()
        );
        let spend = Arc::new(Spend::default());
        let shared = Arc::new(Shared {
            spend: spend.clone(),
            hiccups_left: AtomicUsize::new(scale.finder_hiccups),
            hiccups_played: AtomicUsize::new(0),
            hiccup_wait_secs: AtomicU64::new(0),
            pauses: AtomicUsize::new(0),
            turns: AtomicUsize::new(0),
            largest_body: AtomicUsize::new(0),
            sentinel_seen: AtomicBool::new(false),
            credit_after: AtomicUsize::new(faults.finder_credit_after.unwrap_or(usize::MAX)),
            credit_errors: AtomicUsize::new(0),
            problems: Mutex::new(BTreeSet::new()),
            piece_runs: AtomicUsize::new(0),
            joints_runs: AtomicUsize::new(0),
        });
        let fake = Arc::new(Batches::new(spend.clone(), scale));
        fake.credit_armed
            .store(faults.batch_credit_row, Ordering::SeqCst);
        let seam = BatchSeam::new(fake.clone());
        let factory: AgentFactoryOverride = {
            let shared = shared.clone();
            Arc::new(move |meter| {
                Arc::new(Rehearsal {
                    meter,
                    shared: shared.clone(),
                    kept: Mutex::new(HashMap::new()),
                }) as Arc<dyn PieceAgent>
            })
        };
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        Self {
            fx,
            spend,
            shared,
            fake,
            seam,
            factory,
            export,
            // The fake ruff reports a fixed, seeded rate of findings, so the deterministic tool
            // path runs with real rows (#719).
            tools: camerata_server::pinned_tools::fixtures::FakeTools::with_ruff_findings(
                TOOL_FINDING_EVERY,
                TOOL_FINDING_SEED,
            ),
            _dead_api: camerata_server::api_base::DeadApiGuard::set(),
            _work: work,
            _out: out,
        }
    }

    pub fn seams(&self) -> Seams<'_> {
        Seams {
            resume: None,
            llm: Some(&self.seam),
            preflight_sink: &|_| {},
            tools: Some(&self.tools.env),
        }
    }

    /// The first run.
    pub async fn start(&self, scale: &Scale) -> InspectOutcome {
        let result = Box::pin(with_agent_factory_override(
            self.factory.clone(),
            run_inspect_pipeline_with(
                inspect_args(&self.fx, &self.export, scale),
                true,
                &store(),
                self.seams(),
            ),
        ))
        .await;
        outcome_of(result, "the first run")
    }

    /// A resume of the saved run, under `limit` when there is one.
    pub async fn resume(&self, run_id: &str, limit: Option<f64>) -> InspectOutcome {
        let result = Box::pin(with_agent_factory_override(
            self.factory.clone(),
            resume_inspect(
                run_id,
                &[],
                Some(self.export.clone()),
                limit,
                true,
                &store(),
                self.seams(),
            ),
        ))
        .await;
        outcome_of(result, "a resume")
    }

    /// The credit comes back.
    pub fn restore_credit(&self) {
        self.shared.credit_after.store(usize::MAX, Ordering::SeqCst);
    }

    /// The folder the fixture's repositories are built in.
    pub fn fixture_root(&self) -> &Path {
        self._work.path()
    }

    /// The folder the command line's export is written to.
    pub fn export_root(&self) -> &Path {
        self._out.path()
    }
}

/// What the command line's rehearsal leaves for a parity check: its export, and the temp folders
/// the run used (an absolute path to one of them is expected to differ between two runs).
pub struct CliRehearsal {
    /// The bytes of the export the finished run wrote.
    pub export: Vec<u8>,
    /// The fixture's folder, the state folder and the export's folder of the run.
    pub roots: Vec<PathBuf>,
    /// What the scripts charged the whole run, in dollars.
    pub spent_usd: f64,
}

/// The command line's whole rehearsal at `scale` under `faults`, with every check it makes. It
/// returns the export it produced, for the app's parity check.
pub async fn rehearse(scale: Scale, faults: Faults) -> CliRehearsal {
    let began = Instant::now();
    let memory = MemorySampler::start();
    let state = tempfile::tempdir().unwrap();
    let _guards = zero_token_env(state.path());
    let _span = camerata_server::run_health::OutageSpanGuard::set(Duration::ZERO);
    let rig = Rig::new(&scale, &faults);
    let (fx, spend, shared, fake) = (&rig.fx, &rig.spend, &rig.shared, &rig.fake);
    let export = rig.export.clone();
    // The rows the fake ruff reports at its fixed rate (#719).
    let expected_tool = expected_tool_findings(fx);
    assert!(
        !expected_tool.is_empty(),
        "the fixture has Python files for the fake ruff"
    );

    // ---- Attempt A: the 429 burst and the slow batch, then the credit runs out ----
    let a_began = Instant::now();
    let a = rig.start(&scale).await;
    // An attempt the outage stop ended runs no preview after the stop (#582); the finished run
    // below runs them.
    if a.outage_stopped() {
        use camerata_server::pinned_tools::fixtures::FakeTools;
        use camerata_server::pinned_tools::Artifact;
        assert!(
            FakeTools::runs_of(&rig.tools.entry(Artifact::Ruff)).is_empty(),
            "the ruff preview ran after the outage stop"
        );
    }
    eprintln!(
        "[rehearsal:{}] attempt A took {:.1}s: outage stop {}, incomplete {:?}",
        scale.name,
        a_began.elapsed().as_secs_f64(),
        a.outage_stopped(),
        a.incomplete_reasons
    );
    let run_id = a.run_id.clone().expect("the run was saved");
    if faults.finder_credit_after.is_some() {
        assert!(
            shared.credit_errors.load(Ordering::SeqCst) > 0,
            "the finder met a credit error"
        );
        assert!(
            a.outage_stopped(),
            "a credit error in the finder stops the run: {:?}",
            a.incomplete_reasons
        );
        assert!(
            !a.incomplete_reasons.is_empty(),
            "the stopped run says it is incomplete"
        );
    }
    let mut paid = paid_by(&a);
    let sends_after_credit_error = shared.credit_errors.load(Ordering::SeqCst);
    let spend_after_a = spend.micro();
    rig.restore_credit();

    // ---- Attempt B: a resume under a spend limit just above what is spent ----
    let mut spend_after_b = spend_after_a;
    let a_finished = a.incomplete_reasons.is_empty() && !a.outage_stopped() && !a.cost_capped();
    if let (Some(limit), false) = (faults.limit_usd, a_finished) {
        let b_began = Instant::now();
        // `--max-cost-usd` counts the whole run, stored replies included (#567: the agent
        // finder's stored pieces count too), so the resume's limit is what attempt A already
        // counted plus `limit` for the work that remains.
        let counted_after_a = a.actual_usage.as_ref().map_or(0.0, |u| u.cost_usd);
        let b = rig.resume(&run_id, Some(counted_after_a + limit)).await;
        spend_after_b = spend.micro();
        eprintln!(
            "[rehearsal:{}] attempt B took {:.1}s: spend limit ${limit:.2} for the work that remains, \
             capped {}, spent after A ${:.4}, after B ${:.4}; incomplete {:?}",
            scale.name,
            b_began.elapsed().as_secs_f64(),
            b.cost_capped(),
            spend_after_a as f64 / 1e6,
            spend_after_b as f64 / 1e6,
            b.incomplete_reasons
        );
        eprintln!(
            "[rehearsal:{}] after B the run counted ${:?}, the scripts reported ${:.4}; B stage figures {:?}",
            scale.name,
            b.actual_usage.as_ref().map(|u| u.cost_usd),
            spend_after_b as f64 / 1e6,
            b.stage_telemetry.as_ref().map(|t| t
                .stages
                .iter()
                .map(|r| (format!("{:?}", r.stage), r.usage.calls, r.usage.cost_usd, r.usage.wasted_calls, r.usage.wasted_cost_usd))
                .collect::<Vec<_>>())
        );
        assert!(b.cost_capped(), "the spend limit stopped the resume");
        assert!(
            b.actual_usage.is_some() && !b.incomplete_reasons.is_empty(),
            "the stopped resume says it is incomplete"
        );
        // Where the limit stopped it, by the stage the run records (#719).
        let cap = b
            .cost_cap
            .as_ref()
            .expect("the capped resume records what the limit did");
        let stop = cap.checkpoint.as_ref().filter(|c| c.stopped);
        if let Some(stage) = faults.limit_stops_before {
            assert_eq!(
                stop.map(|c| c.stopped_before.as_str()),
                Some(stage),
                "attempt B paused before {stage}: {cap:?}"
            );
        }
        if faults.limit_stops_before == Some(STAGE_GROUP_REVIEW) {
            // The resume did the rest of the finder and the fixes first.
            assert!(
                cap.not_run_passes.is_empty(),
                "every pass before the group review ran: {:?}",
                cap.not_run_passes
            );
            let stages: Vec<(&str, bool)> = cap
                .not_run_stages
                .iter()
                .map(|s| (s.stage.as_str(), s.partial))
                .collect();
            assert_eq!(
                stages,
                [(STAGE_GROUP_REVIEW, false)],
                "the group review is the one stage the limit left not started"
            );
            // The tool rows were in the set the group review was priced from (#719): the paused
            // resume's internal export holds its report's rows, the group review priced every row
            // of that report, and the fake ruff's rows are among them.
            let b_inspection: Value =
                serde_json::from_str(&zip_text(&export, "json/inspection.json")).unwrap();
            assert_eq!(
                b_inspection["findings"].as_array().map(Vec::len),
                Some(b.findings_count),
                "the paused resume's export holds every row of its report"
            );
            assert_eq!(
                tool_rows(&b_inspection, "ruff"),
                expected_tool,
                "the fake ruff's findings are in the rows the group review was priced from"
            );
            let priced = stop.map_or(0.0, |c| c.new_estimate_usd.unwrap_or(0.0) - c.spent_usd);
            // What the group review costs from those rows, by the pre-flight's own estimate with
            // the arguments the run uses: the default group review model, the rules the run
            // selected, the API backend, a batched stage. The tool rows are in the count.
            let model = resolve_group_review_model(None);
            let sources: Vec<(String, PathBuf)> = fx.repos.clone();
            let scan = camerata_server::onboard::scan_repos(
                &sources,
                Vec::new(),
                &camerata_server::onboard::scope::ScanScope::default(),
            )
            .await;
            let rules = camerata::inspect_cmd::curated_rule_selection(&scan.proposed_rules).len();
            let price = |rows: usize| {
                group_review_estimate_usd_for_tests(&model, rows, rules, false, true)
                    .expect("the group review model has a list price")
            };
            assert!(
                (priced - price(b.findings_count)).abs() < 1e-9,
                "the group review was priced from every row, the tool's included: priced \
                 ${priced:.6}, {} rows give ${:.6}",
                b.findings_count,
                price(b.findings_count)
            );
            assert!(
                priced > price(b.findings_count - expected_tool.len()),
                "the tool rows add to the price: priced ${priced:.6}, without them ${:.6}",
                price(b.findings_count - expected_tool.len())
            );
            eprintln!(
                "[rehearsal:{}] attempt B priced the group review at ${priced:.4} from {} rows ({} \
                 from the fake ruff)",
                scale.name,
                b.findings_count,
                expected_tool.len()
            );
        }
        paid += paid_by(&b);
        let spent_in_b = (spend_after_b - spend_after_a) as f64 / 1e6;
        assert!(
            spent_in_b > 0.0,
            "the resume did some of the work before the limit stopped it"
        );
        assert!(
            spent_in_b <= limit + 0.1,
            "the resume spent ${spent_in_b:.2} against a limit of ${limit:.2}"
        );
        assert_eq!(
            shared.credit_errors.load(Ordering::SeqCst),
            sends_after_credit_error,
            "the credit was back: no more credit errors"
        );
    }

    // ---- Attempt C: a resume with room to finish ----
    let c_began = Instant::now();
    let c = if a_finished {
        a
    } else {
        let c = rig.resume(&run_id, Some(1_000_000.0)).await;
        paid += paid_by(&c);
        c
    };
    eprintln!(
        "[rehearsal:{}] attempt C took {:.1}s; spent ${:.4} in all (A ${:.4}, B ${:.4})",
        scale.name,
        c_began.elapsed().as_secs_f64(),
        spend.usd(),
        spend_after_a as f64 / 1e6,
        spend_after_b as f64 / 1e6,
    );

    // The previews really ran, offline, on the fixture tools (#587): never turned into not-run
    // notes for want of a tool. Checked on the finished run: an outage-stopped attempt runs no
    // preview (#582).
    {
        use camerata_server::pinned_tools::fixtures::FakeTools;
        use camerata_server::pinned_tools::Artifact;
        let ruff = FakeTools::runs_of(&rig.tools.entry(Artifact::Ruff));
        let eslint = FakeTools::recorded(&rig.tools.entry(Artifact::Node), "eslint-runs");
        assert!(!ruff.is_empty(), "the ruff preview ran on the fake ruff");
        assert!(
            eslint.lines().count() > 0,
            "the eslint preview ran on the fake Node.js"
        );
        assert!(
            rig.tools
                .source
                .fetched()
                .iter()
                .all(|u| u.starts_with("https://fixture.invalid/")),
            "only the fixture source was asked: {:?}",
            rig.tools.source.fetched()
        );
    }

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
        "the finder transport waited out its 429s and 529s ({} waits for {} replies)",
        shared.pauses.load(Ordering::SeqCst),
        scale.finder_hiccups
    );

    // ---- What the finished run must show ----
    assert!(!c.outage_stopped() && !c.cost_capped(), "the run finished");
    assert!(
        c.incomplete_reasons.is_empty(),
        "{:?}",
        c.incomplete_reasons
    );
    assert!(
        c.release_gate.starts_with("release gate: passed"),
        "{}",
        c.release_gate
    );
    assert!(export.exists());

    let ledger = ledger_of(&c);
    let coverage = ledger.finder_coverage();
    assert_eq!(
        coverage.len(),
        fx.repos.len(),
        "a coverage block for every repository"
    );

    // Every admitted file reaches a piece, and every piece read what it owed.
    let owed: usize = coverage
        .iter()
        .flat_map(|b| &b.pieces)
        .map(|p| p.files_owed)
        .sum();
    assert_eq!(
        ledger.input().files_scanned,
        fx.admitted_files,
        "the run admitted every source file the fixture holds"
    );
    assert_eq!(
        owed,
        ledger.input().files_scanned,
        "the files the pieces owe are the files the run admitted"
    );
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

    // Coverage names every file left out, with its reason, in the ledger and in the export.
    let skipped = &ledger.input().skipped_files;
    for (repo, path, reason) in &fx.left_out {
        assert!(
            skipped
                .iter()
                .any(|s| &s.repo == repo && &s.path == path && s.reason == *reason),
            "{repo} {path} should be named as left out ({reason:?}); named: {skipped:?}"
        );
    }
    assert_eq!(
        ledger.input().skipped_totals.total(),
        skipped.len() + ledger.input().skipped_beyond_cap_total,
        "every skipped file is named or counted as beyond the list"
    );
    let inspection_text = zip_text(&export, "json/inspection.json");
    for (_, path, _) in &fx.left_out {
        assert!(
            inspection_text.contains(path.as_str()),
            "the export's Coverage names {path}"
        );
    }
    assert!(
        !shared.sentinel_seen.load(Ordering::SeqCst),
        "a file outside the repositories was sent to the model through a link"
    );

    // No problem is lost across the stop and the resume.
    let scripted = shared.problems.lock().unwrap().clone();
    assert!(!scripted.is_empty());
    let inspection: Value = serde_json::from_str(&inspection_text).unwrap();
    let rows = inspection["findings"].as_array().expect("findings array");
    let missing: Vec<&(String, String)> = scripted
        .iter()
        .filter(|(path, code)| {
            !rows.iter().any(|r| {
                r["path"].as_str() == Some(path.as_str())
                    && r["snippet"].as_str().map(str::trim) == Some(code.as_str())
            })
        })
        .collect();
    if !missing.is_empty() {
        let kept = std::env::temp_dir().join(format!("rehearsal-{}-inspection.json", scale.name));
        std::fs::write(&kept, &inspection_text).unwrap();
        panic!(
            "{} of {} scripted problems are not in the export (it is kept at {}): {:?}",
            missing.len(),
            scripted.len(),
            kept.display(),
            &missing[..missing.len().min(8)]
        );
    }

    // The deterministic tool path (#719): every row the fake ruff reported reaches the export,
    // and no other.
    let ruff_rows = tool_rows(&inspection, "ruff");
    if ruff_rows != expected_tool {
        let kept = std::env::temp_dir().join(format!("rehearsal-{}-inspection.json", scale.name));
        std::fs::write(&kept, &inspection_text).unwrap();
        panic!(
            "the fake ruff's findings do not reach the export as reported (it is kept at {}): \
             in the export {ruff_rows:?}, reported {expected_tool:?}",
            kept.display()
        );
    }

    // The ledger's spend is exactly what the scripts reported.
    let usage = c.actual_usage.as_ref().expect("the run has usage");
    eprintln!(
        "[rehearsal:{}] the scripts reported ${:.4} [finder, real time, batch rows] = {:?}; the \
         attempts paid ${:.4} in all; the finished run's own figure is ${:.4} (it counts the \
         stored replies of earlier attempts once and not the paid calls an attempt did not \
         keep); per-stage figures {:?}",
        scale.name,
        spend.usd(),
        spend.by_kind(),
        paid,
        usage.cost_usd,
        c.stage_telemetry
    );
    assert!(
        (paid - spend.usd()).abs() < 1e-6,
        "the attempts paid ${paid} in all and the scripts reported ${}",
        spend.usd()
    );
    assert!(usage.cost_complete);

    // The export opens, and its counts match the run.
    assert_eq!(
        rows.len(),
        c.findings_count,
        "rows in the export and findings in the run"
    );
    let manifest: Value = serde_json::from_str(&zip_text(&export, "manifest.json")).unwrap();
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
        Some(fx.admitted_lines),
        "the export counts the lines the fixture holds"
    );
    let archive = zip::ZipArchive::new(std::fs::File::open(&export).unwrap()).unwrap();
    let names: Vec<String> = archive
        .file_names()
        .filter_map(|n| n.ok().map(|n| n.to_string()))
        .collect();
    assert!(names.iter().any(|n| n.ends_with(".pdf")), "{names:?}");
    assert!(
        names.iter().any(|n| n.ends_with("-findings.xlsx")),
        "{names:?}"
    );

    // #285: the count surfaces drift test (`report_export/count_surfaces_drift_tests.rs`) reads
    // a finished run's saved report as its fixture. Set the variable to a folder to keep it.
    if let Some(keep) = std::env::var_os("CAMERATA_REHEARSAL_KEEP_REPORT") {
        keep_saved_reports(state.path(), std::path::Path::new(&keep), scale.name);
    }

    // Printed, not asserted.
    let peak = memory.finish();
    let by_stage: BTreeMap<String, usize> = {
        let mut m = BTreeMap::new();
        for (kind, _) in fake.accepted.lock().unwrap().iter() {
            *m.entry(format!("{kind:?}")).or_insert(0) += 1;
        }
        m
    };
    eprintln!(
        "[rehearsal:{}] DONE in {:.1}s wall time, peak resident memory {:.0} MiB",
        scale.name,
        began.elapsed().as_secs_f64(),
        peak as f64 / 1024.0
    );
    eprintln!(
        "[rehearsal:{}] {} finder pieces, {} joints calls, {} finder turns (largest request {} KiB), \
         {} waits, {} batches accepted, items by kind {by_stage:?}, {} findings, spend ${:.2}",
        scale.name,
        shared.piece_runs.load(Ordering::SeqCst),
        shared.joints_runs.load(Ordering::SeqCst),
        shared.turns.load(Ordering::SeqCst),
        shared.largest_body.load(Ordering::SeqCst) / 1024,
        shared.pauses.load(Ordering::SeqCst),
        fake.submits_ok.load(Ordering::SeqCst),
        c.findings_count,
        spend.usd()
    );
    CliRehearsal {
        export: std::fs::read(&export).unwrap(),
        roots: vec![
            rig.fixture_root().to_path_buf(),
            state.path().to_path_buf(),
            rig.export_root().to_path_buf(),
        ],
        spent_usd: spend.usd(),
    }
}

/// Copy every saved `report.json` under `state` into `into`, named for the scale and the run
/// folder, for the count surfaces drift test's fixture (#285).
fn keep_saved_reports(state: &Path, into: &Path, scale: &str) {
    std::fs::create_dir_all(into).unwrap();
    let mut stack = vec![state.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().is_some_and(|n| n == "report.json") {
                let run = dir.file_name().unwrap_or_default().to_string_lossy();
                let to = into.join(format!("{scale}-{run}-report.json"));
                std::fs::copy(&path, &to).unwrap();
                eprintln!(
                    "[rehearsal:{scale}] kept {} as {}",
                    path.display(),
                    to.display()
                );
            }
        }
    }
}
