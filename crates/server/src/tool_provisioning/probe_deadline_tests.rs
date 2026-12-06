//! #801: every `--version` probe of eslint provisioning (eslint's own and npm's) is bounded. A
//! fake tool sleeps far past a short test deadline; the provisioning call stops with
//! [`ProvisionError::NoAnswer`] naming the tool, never reads the tool as provisioned, and no test
//! waits the real [`VERSION_PROBE_DEADLINE`].

use super::*;
use std::os::unix::fs::PermissionsExt;
use std::time::Instant;
use tempfile::TempDir;

const TEST_DEADLINE: Duration = Duration::from_millis(300);
/// Far past [`TEST_DEADLINE`], far below the fakes' sleep: a probe that ignores its deadline
/// fails here instead of hanging the test.
const WATCHDOG: Duration = Duration::from_secs(20);

/// The body of an eslint that answers, and of one that never does.
const ESLINT_ANSWERS: &str = "#!/bin/sh\\nexit 0\\n";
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
            "echo 10.0.0; exit 0"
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

/// Provision under the test deadline, failing the test if the call outlives the watchdog.
async fn provision(tooling: &Path, npm: &FakeNpm) -> Result<PathBuf, ProvisionError> {
    let started = Instant::now();
    let result = tokio::time::timeout(
        WATCHDOG,
        ensure_eslint_within(tooling, &npm.command(), TEST_DEADLINE),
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
    provision(tooling.path(), &npm)
        .await
        .expect("the first provision works");
    assert_eq!(npm.installs(), 1);
    let bin = eslint_bin(&eslint_workspace_dir(tooling.path()));
    std::fs::write(&bin, "#!/bin/sh\nexec sleep 30\n").unwrap();

    let err = provision(tooling.path(), &npm)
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
    let err = provision(tooling.path(), &npm)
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
    let err = provision(tooling.path(), &npm)
        .await
        .expect_err("a hung npm installs nothing");
    assert_no_answer(&err, "npm");
    assert_eq!(npm.installs(), 0);
}
