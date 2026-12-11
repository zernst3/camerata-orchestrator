//! #801: every `--version` probe of eslint provisioning (eslint's own and npm's) is bounded. A
//! fake tool sleeps far past a short test deadline; the provisioning call stops with
//! [`ProvisionError::NoAnswer`] naming the tool, never reads the tool as provisioned, and no test
//! waits the real [`VERSION_PROBE_DEADLINE`].

use super::*;
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;
use tempfile::TempDir;

const TEST_DEADLINE: Duration = Duration::from_millis(300);
/// The deadline of every probe that should answer: generous, so a slow spawn on a loaded gate
/// machine never races it. Only the hung tool's probe runs under [`TEST_DEADLINE`].
const HEALTHY_DEADLINE: Duration = Duration::from_secs(10);
/// Far past [`TEST_DEADLINE`], far below the fakes' sleep: a probe that ignores its deadline
/// fails here instead of hanging the test.
const WATCHDOG: Duration = Duration::from_secs(20);

/// The body of an eslint that answers, and of one that never does. The healthy one is slow on
/// purpose, slower than [`TEST_DEADLINE`], as a spawn can be on a loaded gate machine: only the
/// hung tool's probe may run under the short deadline.
const ESLINT_ANSWERS: &str = "#!/bin/sh\\nsleep 1\\nexit 0\\n";
const ESLINT_HANGS: &str = "#!/bin/sh\\nexec sleep 30\\n";

/// A fake `npm`: `--version` answers (or hangs, `npm_hangs`), and an install lays down every
/// pinned package and an `eslint` launcher with the body `eslint` (a printf format).
struct FakeNpm {
    _dir: TempDir,
    program: PathBuf,
    log: PathBuf,
}

impl FakeNpm {
    fn new(npm_hangs: bool, eslint: &str) -> Self {
        let dir = TempDir::new().unwrap();
        let program = dir.path().join("fake-npm");
        let log = dir.path().join("installs.log");
        let version = if npm_hangs {
            "exec sleep 30"
        } else {
            "sleep 1; echo 10.0.0; exit 0"
        };
        let mut script = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--version\" ]; then {version}; fi\n\
             echo \"$1 $(pwd)\" >> '{log}'\n\
             rm -rf node_modules\nmkdir -p node_modules/.bin\n",
            log = log.display(),
        );
        for spec in ESLINT_NPM_PACKAGES {
            let name = npm_package_name(spec);
            let version = npm_pinned_version(spec).unwrap_or("0.0.0");
            script.push_str(&format!(
                "mkdir -p node_modules/{name}\n\
                 printf '{{\"version\":\"{version}\"}}' > node_modules/{name}/package.json\n"
            ));
        }
        script.push_str(&format!(
            "printf '{eslint}' > node_modules/.bin/eslint\nchmod +x node_modules/.bin/eslint\n"
        ));
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        Self {
            _dir: dir,
            program,
            log,
        }
    }

    fn installs(&self) -> usize {
        std::fs::read_to_string(&self.log)
            .map(|s| s.lines().count())
            .unwrap_or(0)
    }

    fn command(&self) -> NpmCommand {
        NpmCommand::program(self.program.clone())
    }
}

/// The short deadline for `hung`, the generous one for the other tool.
fn short_for(hung: &str) -> ProbeDeadlines {
    let pick = |tool: &str| {
        if tool == hung {
            TEST_DEADLINE
        } else {
            HEALTHY_DEADLINE
        }
    };
    ProbeDeadlines {
        eslint: pick("eslint"),
        npm: pick("npm"),
    }
}

/// Provision with `deadlines`, failing the test if the call outlives the watchdog.
async fn provision(
    tooling: &Path,
    npm: &FakeNpm,
    deadlines: ProbeDeadlines,
) -> Result<PathBuf, ProvisionError> {
    let started = Instant::now();
    let result = tokio::time::timeout(
        WATCHDOG,
        ensure_eslint_within(tooling, &npm.command(), deadlines),
    )
    .await
    .expect("a --version probe ignored its deadline and hung");
    assert!(started.elapsed() < WATCHDOG);
    result
}

fn assert_no_answer(err: &ProvisionError, tool: &str) {
    assert!(
        matches!(err, ProvisionError::NoAnswer { tool: t, within } if *t == tool && within == "300 ms"),
        "{err:?}"
    );
    assert_eq!(
        err.to_string(),
        format!(
            "{tool} did not answer --version within 300 ms, so the probe was stopped and {tool} \
             was not used"
        )
    );
}

/// The probe of an already provisioned eslint (the first thing provisioning does) hangs: a stop
/// naming eslint, not "not provisioned" (which would reinstall) and never "provisioned".
#[tokio::test]
async fn a_hung_eslint_in_a_provisioned_workspace_is_a_stop() {
    let tooling = TempDir::new().unwrap();
    let npm = FakeNpm::new(false, ESLINT_ANSWERS);
    // The healthy setup runs through the real deadlines, as production does.
    tokio::time::timeout(WATCHDOG, ensure_eslint_with(tooling.path(), &npm.command()))
        .await
        .expect("a healthy provision answered")
        .expect("the first provision works");
    assert_eq!(npm.installs(), 1);
    let bin = eslint_bin(&eslint_workspace_dir(tooling.path()));
    std::fs::write(&bin, "#!/bin/sh\nexec sleep 30\n").unwrap();
    // The hung stand-in is recorded as the install, so the whole-tree check (#709) passes and the
    // probe is what this test exercises.
    let workspace = eslint_workspace_dir(tooling.path()).canonicalize().unwrap();
    crate::pinned_tools::tree::write_tree_manifest(&workspace).unwrap();

    let err = provision(tooling.path(), &npm, short_for("eslint"))
        .await
        .expect_err("a hung eslint is never provisioned");
    assert_no_answer(&err, "eslint");
    assert_eq!(npm.installs(), 1, "the stop does not reinstall");
}

/// The 2026-12-06 hang: the freshly installed eslint does not answer its post-install probe.
/// A stop naming eslint; nothing is published.
#[tokio::test]
async fn a_hung_eslint_after_install_is_a_stop_and_nothing_is_published() {
    let tooling = TempDir::new().unwrap();
    let npm = FakeNpm::new(false, ESLINT_HANGS);
    let err = provision(tooling.path(), &npm, short_for("eslint"))
        .await
        .expect_err("a hung eslint is never provisioned");
    assert_no_answer(&err, "eslint");
    assert_eq!(npm.installs(), 1);
    assert!(
        std::fs::symlink_metadata(eslint_workspace_dir(tooling.path())).is_err(),
        "no generation was published"
    );
}

/// The pinned npm does not answer `--version`: a stop naming npm, before any install.
#[tokio::test]
async fn a_hung_npm_is_a_stop_before_any_install() {
    let tooling = TempDir::new().unwrap();
    let npm = FakeNpm::new(true, ESLINT_ANSWERS);
    let err = provision(tooling.path(), &npm, short_for("npm"))
        .await
        .expect_err("a hung npm installs nothing");
    assert_no_answer(&err, "npm");
    assert_eq!(npm.installs(), 0);
}
