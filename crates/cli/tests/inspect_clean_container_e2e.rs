#![allow(clippy::unwrap_used)]
//! A clean machine completes an inspection, PDF included (#587).
//!
//! The REAL `camerata inspect` binary runs over a small Python and JavaScript repository with a
//! `PATH` that holds only:
//! - the operating system's basic utilities (`sh`, `cat`, `mkdir` and the like), linked one by
//!   one into a folder of their own, so no `python3`, `node`, `git`, `typst` or `ruff` is
//!   reachable through it;
//! - a stand-in `claude` (a shell script; the model CLI is the machine's own, see
//!   `pinned_tools::Component::ClaudeCli`), which answers every request with no findings;
//! - a folder of "the user's own" `python3`, `node`, `npm`, `typst`, `ruff`, `semgrep`, `eslint`
//!   and `osv-scanner`, each of which records it ran and fails. None may run, and none may change.
//!
//! Every scan tool and runtime comes from the tooling folder, seeded by the fixture source under
//! the REAL pins (`seed_fakes_under_the_real_pins`), and the binary runs offline, so a missing
//! tool would be a refusal, never a download. The PDF is rendered by the pinned Typst in that
//! folder: the official release archive installed through its real pin and checksum when
//! `CAMERATA_TEST_TYPST_ARCHIVE` names it, else a copy of the test machine's Typst.
//!
//! With `CAMERATA_CLEAN_CONTAINER=1` (the "Clean container inspection" CI job, which runs this
//! test inside a bare `ubuntu` image) the test first proves the machine has no `python3`, `node`,
//! `git`, `typst` or `ruff` anywhere, and requires the release archive.

use std::collections::BTreeMap;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use camerata_server::pinned_tools::fixtures::{self, FakeTools};
use camerata_server::pinned_tools::{pins, Artifact};

/// The programs a clean machine does not have.
const ABSENT_ON_A_CLEAN_MACHINE: [&str; 5] = ["python3", "node", "git", "typst", "ruff"];

/// The user's own tools, on `PATH` after everything else.
const USERS_OWN_TOOLS: [&str; 8] = [
    "python3",
    "node",
    "npm",
    "typst",
    "ruff",
    "semgrep",
    "eslint",
    "osv-scanner",
];

/// The basic utilities the stand-in scripts and the operating system's tools use.
const BASICS: [&str; 22] = [
    "sh", "cat", "env", "uname", "mkdir", "cp", "mv", "rm", "chmod", "dirname", "basename",
    "printf", "echo", "sleep", "touch", "ls", "head", "tail", "sed", "grep", "tr", "wc",
];

/// The system folders a basic utility (or a forbidden program) could be in.
const SYSTEM_DIRS: [&str; 6] = [
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/local/sbin",
    "/usr/sbin",
    "/sbin",
];

/// The stand-in model: `--version` answers; the group reviewer gets one sub-group holding every
/// member its prompt lists; every other call gets no findings. A shell script, because a clean
/// machine has no Python.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
if [ "$1" = "--version" ]; then echo "2.1.321 (Claude Code)"; exit 0; fi
sys=""; prev=""; prompt=""
for a in "$@"; do
  if [ "$prev" = "--system-prompt-file" ]; then sys="$a"; fi
  prev="$a"
done
for a in "$@"; do if [ "$a" = "-p" ]; then prompt=$(cat); fi; done
echo "call" >> "$FAKE_LOG"
if [ -n "$sys" ] && grep -q "first reader of this rule group" "$sys"; then
  members=$(printf '%s\n' "$prompt" | grep -oE '^[0-9]+: ' | tr -d ': ' | tr '\n' ',' | sed 's/,$//')
  result="{\"summary\":\"The sites share one cause.\",\"subgroups\":[{\"label\":\"All\",\"cause\":\"one shared cause\",\"summary\":\"One cause.\",\"members\":[$members]}],\"outliers\":[],\"escalations\":[],\"disagreements\":[]}"
else
  result='{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}'
fi
escaped=$(printf '%s' "$result" | sed 's/"/\\"/g')
printf '{"type":"result","is_error":false,"result":"%s","total_cost_usd":0.01,"usage":{"input_tokens":1000,"output_tokens":100}}\n' "$escaped"
"#;

fn write_script(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn find_in_system(name: &str) -> Option<PathBuf> {
    SYSTEM_DIRS
        .iter()
        .map(|d| Path::new(d).join(name))
        .find(|p| p.exists())
}

/// A folder holding a link to each basic utility the machine has.
fn basics_dir(root: &Path) -> PathBuf {
    let dir = root.join("basics");
    std::fs::create_dir_all(&dir).unwrap();
    for name in BASICS {
        if let Some(found) = find_in_system(name) {
            std::os::unix::fs::symlink(found, dir.join(name)).unwrap();
        }
    }
    assert!(dir.join("sh").exists(), "the machine has a /bin/sh");
    dir
}

fn stage_repo(dest: &Path) {
    std::fs::create_dir_all(dest).unwrap();
    std::fs::write(
        dest.join("app.py"),
        "import os\n\ndef handler(request):\n    q = \"SELECT * FROM t WHERE id = \" + request.args.get('id')\n    return os.system(q)\n",
    )
    .unwrap();
    std::fs::write(dest.join("requirements.txt"), "flask==2.0.0\n").unwrap();
    std::fs::write(
        dest.join("index.js"),
        "export function render(el, html) {\n  el.innerHTML = html;\n}\n",
    )
    .unwrap();
    std::fs::write(
        dest.join("package.json"),
        "{\n  \"name\": \"acme-shop\",\n  \"version\": \"1.0.0\",\n  \"type\": \"module\"\n}\n",
    )
    .unwrap();
}

/// Each tool's bytes, by path, so the test can prove none changed.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| {
            let bytes = std::fs::read(&p).unwrap();
            (p, bytes)
        })
        .collect()
}

fn seed(tooling: &Path, typst_archive: Option<Vec<u8>>) {
    let tooling = tooling.to_path_buf();
    std::thread::spawn(move || {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            fixtures::seed_fakes_under_the_real_pins(&tooling).await;
            if let Some(archive) = typst_archive {
                fixtures::seed_real_typst_from_archive(&tooling, archive).await;
            }
        });
    })
    .join()
    .unwrap();
}

#[test]
fn a_clean_machine_completes_an_inspection_pdf_included_with_only_the_tooling_folder() {
    let clean_container = std::env::var_os("CAMERATA_CLEAN_CONTAINER").is_some_and(|v| v == "1");
    if clean_container {
        for name in ABSENT_ON_A_CLEAN_MACHINE {
            assert_eq!(
                find_in_system(name),
                None,
                "the clean container has no {name}"
            );
        }
    }
    let archive = std::env::var_os("CAMERATA_TEST_TYPST_ARCHIVE")
        .map(|p| std::fs::read(&p).unwrap_or_else(|e| panic!("read the Typst archive: {e}")));
    if clean_container {
        assert!(
            archive.is_some(),
            "the clean container test needs CAMERATA_TEST_TYPST_ARCHIVE (the official release file)"
        );
    }
    if archive.is_none()
        && fixtures::typst_of_the_test_machine().is_none()
        && !camerata_test_env::typst_on_path_for("a_clean_machine_completes_an_inspection")
    {
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let repo = root.path().join("acme-shop");
    stage_repo(&repo);
    let tooling = root.path().join("tooling");
    seed(&tooling, archive);

    let fake_bin = root.path().join("model");
    write_script(&fake_bin.join("claude"), FAKE_CLAUDE);
    let users = root.path().join("users-own");
    let users_log = root.path().join("users-own.log");
    for name in USERS_OWN_TOOLS {
        write_script(
            &users.join(name),
            &format!(
                "#!/bin/sh\necho '{name}' >> '{}'\nexit 1\n",
                users_log.display()
            ),
        );
    }
    let users_before = snapshot(&users);
    let basics = basics_dir(root.path());
    let path = std::env::join_paths([&fake_bin, &basics, &users]).unwrap();
    let home = root.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let export = root.path().join("inspection.zip");
    let log = root.path().join("model.log");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_camerata"))
        .args([
            "inspect",
            "--internal",
            "--backend",
            "cli",
            "--realtime",
            "--full",
            "--finder",
            "engine",
        ])
        .args(["--client", "Example Client Ltd", "--repo-name", "acme/shop"])
        .args(["--efficiency", "warm_schedule=off"])
        .arg("--repo")
        .arg(&repo)
        .arg("--export")
        .arg(&export)
        .env_clear()
        .env("PATH", &path)
        .env("HOME", &home)
        .env("CAMERATA_STATE_DIR", root.path().join("state"))
        .env("CAMERATA_DATA_DIR", root.path().join("data"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_TOOLING_DIR", &tooling)
        .env("FAKE_LOG", &log)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");

    // Every tool the run needed was ready in the tooling folder before the first model call.
    for line in [
        format!("ruff {} (for ruff): ready", pins::RUFF_VERSION),
        format!("typst {} (for the PDF report): ready", pins::TYPST_VERSION),
    ] {
        assert!(stdout.contains(&line), "{line}\n{stdout}");
    }
    assert!(
        stdout.contains(&format!("tooling folder: {}", tooling.display())),
        "{stdout}"
    );
    // The provisioned ruff ran, with Camerata's child PATH and never this one.
    let platform = camerata_server::pinned_tools::Platform::current().unwrap();
    let ruff = camerata_server::pinned_tools::fetch::entry_point(
        &tooling,
        pins::pins(Artifact::Ruff),
        platform,
    )
    .unwrap();
    let ruff_runs = FakeTools::runs_of(&ruff);
    assert!(!ruff_runs.is_empty(), "the provisioned ruff ran");
    for seen in &ruff_runs {
        for ours in [&fake_bin, &basics, &users] {
            assert!(
                !seen.contains(ours.to_str().unwrap()),
                "ruff saw this run's PATH: {seen}"
            );
        }
    }

    // The export holds a PDF the pinned Typst rendered.
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&export).unwrap()).unwrap();
    let mut pdf_name = None;
    let mut pdf = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).unwrap();
        let name = entry.name().unwrap().to_string();
        if name.ends_with(".pdf") {
            pdf_name = Some(name);
            entry.read_to_end(&mut pdf).unwrap();
            break;
        }
    }
    let pdf_name = pdf_name.unwrap_or_else(|| panic!("the export holds a PDF"));
    assert!(pdf.starts_with(b"%PDF-"), "{pdf_name} is a PDF");
    assert!(pdf.len() > 10_000, "{pdf_name} is a rendered report");

    // The user's own tools never ran and are unchanged.
    let ran = std::fs::read_to_string(&users_log).unwrap_or_default();
    assert!(ran.is_empty(), "the user's own tools ran: {ran}");
    assert_eq!(
        snapshot(&users),
        users_before,
        "the user's own tools changed"
    );
}
