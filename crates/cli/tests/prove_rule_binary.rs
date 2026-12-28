//! `camerata prove-rule` as the operator starts it: the real binary. The refusals and their exit
//! code, and the Claude Code backend with a stand-in `claude` that reviews nothing. Such an
//! inspection is not judged, and the saved runs that keep its sessions are never taken for
//! inspections. No network and no spend.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::process::Output;

const RULE: &str = "SEC-NO-OPEN-REDIRECT-1";

/// It answers the version question and ends every call at once, having read and written nothing.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "2.1.321 (Claude Code)"; exit 0; fi
cat > /dev/null
echo '{"type":"result","subtype":"success","is_error":false,"result":"done","total_cost_usd":0.01,"usage":{"input_tokens":10,"output_tokens":5}}'
"#;

struct World {
    root: tempfile::TempDir,
}

impl World {
    fn new() -> Self {
        use std::os::unix::fs::PermissionsExt;
        let w = Self {
            root: tempfile::tempdir().unwrap(),
        };
        for dir in ["bin", "state", "data", "home"] {
            std::fs::create_dir_all(w.at(dir)).unwrap();
        }
        let claude = w.at("bin").join("claude");
        std::fs::write(&claude, FAKE_CLAUDE).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        w
    }
    fn at(&self, dir: &str) -> PathBuf {
        self.root.path().join(dir)
    }
    fn camerata(&self, args: &[&str]) -> Output {
        let path = format!(
            "{}:{}",
            self.at("bin").display(),
            std::env::var("PATH").unwrap_or_default()
        );
        camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
            .current_dir(self.root.path())
            .args(args)
            .env("PATH", path)
            .env("CAMERATA_STATE_DIR", self.at("state"))
            .env("CAMERATA_DATA_DIR", self.at("data"))
            .env("HOME", self.at("home"))
            .env("HTTPS_PROXY", "http://127.0.0.1:9")
            .env_remove("ANTHROPIC_API_KEY")
            .output()
            .expect("the binary runs")
    }
    /// The records of the saved runs.
    fn saved(&self) -> Vec<serde_json::Value> {
        std::fs::read_dir(self.at("state").join("camerata").join("runs"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| std::fs::read(e.path().join("run.json")).ok())
            .map(|bytes| serde_json::from_slice(&bytes).unwrap())
            .collect()
    }
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn refusals_exit_2_and_save_nothing() {
    let w = World::new();
    let on_cli = ["prove-rule", "--backend", "cli"];
    let refused = |more: &[&str], says: &str| {
        let out = w.camerata(&[&on_cli[..], more].concat());
        let said = text(&out);
        assert_eq!(out.status.code(), Some(2), "{said}");
        assert!(said.contains(says), "{says}: {said}");
        said
    };
    refused(&["ACME-NOT-A-RULE-1", "--internal"], "is not a rule");
    let said = refused(&[RULE, "--internal"], "--max-cost-usd");
    assert!(said.contains("Estimated cost"), "printed first: {said}");
    refused(
        &[RULE, "--internal", "--max-cost-usd", "0.01"],
        "more than --max-cost-usd",
    );
    // Without --internal it is a client engagement, which this machine (no key) cannot serve.
    let out = w.camerata(&["prove-rule", RULE, "--max-cost-usd", "50"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(w.saved().is_empty());
    // `inspect` has no such flag.
    let out = w.camerata(&["inspect", "--rule", RULE]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out).contains("unexpected argument"), "{}", text(&out));
}

#[test]
fn on_claude_code_its_saved_runs_are_never_inspections() {
    let w = World::new();
    let out = w.camerata(&[
        "prove-rule",
        RULE,
        "--backend",
        "cli",
        "--internal",
        "--max-cost-usd",
        "50",
    ]);
    let said = text(&out);
    assert_eq!(out.status.code(), Some(2), "{said}");
    assert!(said.contains("NOT JUDGED"), "{said}");

    let saved = w.saved();
    assert_eq!(
        saved.len(),
        6,
        "three cases, each with one run for `fault` and one for `right`"
    );
    assert!(
        saved.iter().all(|r| r["origin"] == "rule_proof"),
        "{saved:?}"
    );
    let id = saved[0]["run_id"].as_str().unwrap();
    let listed = text(&w.camerata(&["run", "outside"]));
    assert!(
        listed.contains(id) && listed.contains("prove-rule command"),
        "{listed}"
    );
    let out = w.camerata(&["run", "import", "--run", id]);
    assert!(!out.status.success(), "never imported: {}", text(&out));
    let ids: Vec<&str> = saved
        .iter()
        .map(|r| r["run_id"].as_str().unwrap())
        .collect();
    let out = w.camerata(&["run", "compare", ids[0], ids[1]]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out).contains("prove-rule command"), "{}", text(&out));

    // The result is kept and proves nothing.
    let out = w.camerata(&["prove-rule", "--status", RULE]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out).contains("no judged repetition"),
        "{}",
        text(&out)
    );
}
