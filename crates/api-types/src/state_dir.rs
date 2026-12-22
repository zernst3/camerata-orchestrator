//! Where Camerata keeps its own per-user bookkeeping, and the test seam that moves it.
//!
//! The ONE implementation of that location. The CLI's scan cache and ledgers, the run store and
//! the agent finder's rooms live under [`dir`]; the per-call system prompt files live under
//! [`cache_dir`]. `camerata-server` re-exports it from `scan_cache::state_dir`.
//!
//! # Where it is
//!
//! [`dir`] is the platform's per-user application data folder plus `camerata/`:
//! `~/Library/Application Support/camerata` on macOS, `$XDG_DATA_HOME/camerata` or
//! `~/.local/share/camerata` elsewhere. Saved runs are days of paid model work, so they must not
//! sit in a cache folder the system may empty (macOS clears `~/Library/Caches` under disk
//! pressure, issue 342). On a default install this is the same folder as the cockpit's own data
//! root (`camerata-server`'s `app_dirs::camerata_dir`); none of the names below collide with its
//! stores.
//!
//! [`cache_dir`] is the platform cache folder plus `camerata/` (`~/Library/Caches/camerata` on
//! macOS, `$XDG_CACHE_HOME/camerata` or `~/.cache/camerata` elsewhere), where every earlier
//! version kept everything. Only files that are truly disposable stay there.
//!
//! # The override
//!
//! `CAMERATA_STATE_DIR`, when set and non-blank, replaces the platform base of BOTH folders;
//! `camerata/` is still appended. Nothing is ever migrated while it is set. It is read ONLY when
//! set, so a normal install is unchanged by it.
//!
//! # The move from the cache folder
//!
//! The first time a process resolves [`dir`] on the default location, the saved state of an
//! earlier version is moved out of the cache folder ([`migrate`]), merged by run id into what
//! the app data folder already holds. The decision is made once per process and kept, so every
//! caller in the process agrees on one folder. When the move cannot be made, the cache folder
//! stays in use (or the app data folder, when it already has runs) with one log line saying why,
//! and the move is tried again on the next start. The move creates lock files in both folders.
//!
//! # Tests
//!
//! A test never resolves the real folders of the machine it runs on. Whenever either default
//! folder is outside the temp dir:
//!
//! * a cargo test binary (`target/<profile>/deps/...`, the test's own process or a copy of it the
//!   test re-runs) gets a folder under the temp dir instead. Nothing is moved then.
//! * a Camerata binary a test started (it inherits nextest's `NEXTEST_RUN_ID`, or carries
//!   [`TEST_SPAWN_ENV`], which `camerata_test_env::offline_command` sets on every command it
//!   makes) refuses: it prints one line naming the variable to set and both real folders, and
//!   exits with [`TEST_SPAWN_REFUSAL_EXIT`] before it reads, moves or writes anything there. The
//!   test that started it fails, instead of passing on a temp folder nobody asked for (#632).
//!
//! Cargo sets `CARGO_TARGET_TMPDIR` only while it compiles an integration test, so under plain
//! `cargo test` a binary spawned with a bare `Command::new` inherits no such variable; there the
//! guard is the source scan in `crates/cli/tests/spawned_binary_gets_a_temp_state_dir.rs`, which
//! requires `CAMERATA_STATE_DIR` on every spawn of a built binary in a workspace test.
//!
//! The overrides have a tripwire of their own (#1134). `CAMERATA_STATE_DIR` skips the guard above,
//! so a test that pointed it INTO this machine's real state folders ([`real_state_folders`]: the
//! app data folder and the cache folder, from `HOME` and the XDG variables) would still write a
//! run there. While the process is a test, [`dir`], [`cache_dir`] and [`search_dirs`] refuse such
//! an override ([`real_folder_hit`]): a cargo test binary panics, so only the test that got there
//! fails, and a binary a test started prints one line and exits with [`TEST_SPAWN_REFUSAL_EXIT`].
//! `CAMERATA_DATA_DIR` is checked the same way against the real app data folder
//! ([`real_app_data_folder`]; see `data_dir`). Every run the run store creates, resumes or lists
//! asks [`dir`] first, so a test cannot start a run in a real folder through the state override.
//!
//! The rule compares places, not spellings ([`place`]): `..` is folded; a relative path is taken
//! from the working folder; a link is followed on the nearest existing ancestor; letter case is
//! ignored on macOS. A path is refused when any of its forms is inside any form of a real
//! folder. It does NOT detect a hard link, a bind mount, a volume that ignores case other than
//! the macOS default or a link made after the check. A real folder inside the temp dir is not
//! refused, as in the default guard: it is a made-up home a test built. A process that is not
//! a test is never refused: the rule is handed [`under_test`] and answers none for a process that
//! is not one.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

mod migrate;
mod place;

pub use migrate::{migrate, removal_leftovers, removal_name, MigrationOutcome, MoveMethod};

/// Variables a test harness may set for every process it starts, inherited by any binary a test
/// spawns: nextest's run id, and cargo's temp folder for integration tests (present only under a
/// runner that passes it on at run time; plain `cargo test` does not).
const HARNESS_ENV: [&str; 2] = ["NEXTEST_RUN_ID", "CARGO_TARGET_TMPDIR"];

/// Environment variable that replaces the platform base directory. See the module docs.
pub const STATE_DIR_ENV: &str = "CAMERATA_STATE_DIR";

/// Set (to any value) on a Camerata binary a test starts, by the shared spawn helper
/// `camerata_test_env::offline_command` (#632). With it and no [`STATE_DIR_ENV`], the binary
/// refuses the real state folders. Nothing else reads it, and a normal install never sets it.
pub const TEST_SPAWN_ENV: &str = "CAMERATA_TEST_SPAWN";

/// The exit code of a binary a test started that refused this machine's real state folders.
pub const TEST_SPAWN_REFUSAL_EXIT: i32 = 86;

/// Which platform convention a default follows. A parameter rather than a `cfg` so every branch
/// is tested on every machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    /// Linux and every other Unix: the XDG base directory convention.
    Other,
}

impl Platform {
    /// The platform this build runs on.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Other
        }
    }
}

/// The process environment the resolution reads, captured once so the resolution is pure.
#[derive(Debug, Clone, Default)]
pub struct StateEnv {
    pub state_override: Option<OsString>,
    pub home: Option<OsString>,
    pub xdg_data_home: Option<OsString>,
    pub xdg_cache_home: Option<OsString>,
}

impl StateEnv {
    /// The variables as this process sees them now.
    pub fn from_process() -> Self {
        Self {
            state_override: std::env::var_os(STATE_DIR_ENV),
            home: std::env::var_os("HOME"),
            xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
            xdg_cache_home: std::env::var_os("XDG_CACHE_HOME"),
        }
    }
}

/// What the environment resolves to before any migration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// `CAMERATA_STATE_DIR` names the folder. Nothing is migrated.
    Override(PathBuf),
    /// The default: the app data folder, with the cache folder an earlier version used.
    Default { new: PathBuf, old: PathBuf },
}

/// The pure decision behind [`dir`].
pub fn resolve(platform: Platform, env: &StateEnv) -> Resolved {
    if let Some(base) = non_blank(env.state_override.as_deref()) {
        return Resolved::Override(PathBuf::from(base).join("camerata"));
    }
    Resolved::Default {
        new: default_dir_for(
            platform,
            None,
            env.home.as_deref(),
            env.xdg_data_home.as_deref(),
        ),
        old: cache_dir_for(
            platform,
            None,
            env.home.as_deref(),
            env.xdg_cache_home.as_deref(),
        ),
    }
}

/// The per-user directory where Camerata keeps its own bookkeeping: saved runs, the CLI's scan
/// cache and ledgers. See the module docs for the location and the one time move.
///
/// A missing `HOME` degrades to the temp dir (a working, if non-persistent, folder) rather than
/// failing the inspection.
pub fn dir() -> PathBuf {
    match resolve(Platform::current(), &StateEnv::from_process()) {
        Resolved::Override(dir) => not_a_real_folder(dir),
        Resolved::Default { new, old } => migrate::settled(&new, &old),
    }
}

/// Every folder that may hold run state on this machine, the one in use ([`dir`]) first: on the
/// default location also the other default folder and the move's staging folder, so source
/// deletion finds what an interrupted or refused move left there. Under the override, only the
/// override.
pub fn search_dirs() -> Vec<PathBuf> {
    match resolve(Platform::current(), &StateEnv::from_process()) {
        Resolved::Override(dir) => vec![not_a_real_folder(dir)],
        Resolved::Default { new, old } if under_test_outside_temp(&new, &old) => {
            vec![migrate::settled(&new, &old)]
        }
        Resolved::Default { new, old } => {
            search_dirs_for(&migrate::settled(&new, &old), &new, &old)
        }
    }
}

/// The pure rule behind [`search_dirs`]: `in_use` first, then the new and old default folders
/// and the staging folder, each once.
pub fn search_dirs_for(in_use: &Path, new: &Path, old: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for dir in [
        in_use.to_path_buf(),
        new.to_path_buf(),
        old.to_path_buf(),
        new.join(migrate::STAGING),
    ] {
        if !out.contains(&dir) {
            out.push(dir);
        }
    }
    out
}

/// A saved run whose id is in both default folders with different contents. The move touches
/// neither copy; the app shows it as needing attention.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunInBoth {
    pub run_id: String,
    /// The copy in the app data folder, then the copy in the cache folder.
    pub locations: Vec<PathBuf>,
}

/// The runs in both default folders of this machine. Empty under the override and in a test.
pub fn runs_in_both() -> Vec<RunInBoth> {
    match resolve(Platform::current(), &StateEnv::from_process()) {
        Resolved::Default { new, old } if !under_test_outside_temp(&new, &old) => {
            runs_in_both_in(&new, &old)
        }
        _ => Vec::new(),
    }
}

/// The pure rule behind [`runs_in_both`]: every run folder name under both `new/runs` and
/// `old/runs`, sorted. The old folder's names are a set, so two folders of thousands of runs each
/// are compared in one pass, not each name against every other (#1557).
pub fn runs_in_both_in(new: &Path, old: &Path) -> Vec<RunInBoth> {
    let ids = |root: &Path| -> std::collections::HashSet<String> {
        std::fs::read_dir(root.join(migrate::RUNS))
            .map(|read| {
                read.flatten()
                    .filter(|e| e.path().is_dir())
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default()
    };
    let in_old = ids(old);
    let mut both: Vec<String> = ids(new)
        .into_iter()
        .filter(|id| in_old.contains(id))
        .collect();
    both.sort();
    both.into_iter()
        .map(|run_id| RunInBoth {
            locations: vec![
                new.join(migrate::RUNS).join(&run_id),
                old.join(migrate::RUNS).join(&run_id),
            ],
            run_id,
        })
        .collect()
}

/// How many saved runs the move brought into this machine's app data folder in the last
/// `window_secs` seconds (from its log). Zero under the override and in a test.
pub fn runs_moved_within(window_secs: u64) -> usize {
    match resolve(Platform::current(), &StateEnv::from_process()) {
        Resolved::Default { new, old } if !under_test_outside_temp(&new, &old) => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            runs_moved_since(&new, now.saturating_sub(window_secs))
        }
        _ => 0,
    }
}

/// The pure rule behind [`runs_moved_within`]: the runs of `new`'s move log whose last line is
/// `moved`, at or after `since` (unix seconds). Each run counts once: a run put back by a failed
/// step (`returned`) and moved again, or recorded again by a later start, is one run.
pub fn runs_moved_since(new: &Path, since: u64) -> usize {
    let Ok(log) = std::fs::read_to_string(new.join(migrate::MOVE_LOG)) else {
        return 0;
    };
    let mut last: std::collections::BTreeMap<&str, (bool, u64)> = Default::default();
    for line in log.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(at), Some(what), Some(entry)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(at), Some(run)) = (at.parse::<u64>(), migrate::run_id_of(entry)) else {
            continue;
        };
        match what {
            "moved" => last.insert(run, (true, at)),
            "returned" => last.insert(run, (false, at)),
            _ => None,
        };
    }
    last.values()
        .filter(|(moved, at)| *moved && *at >= since)
        .count()
}

/// The per-user folder for files that are truly disposable (the per-call system prompt files):
/// the platform cache folder, or the override when it is set. Nothing here is ever migrated, and
/// a system that empties it loses nothing a run needs.
pub fn cache_dir() -> PathBuf {
    match resolve(Platform::current(), &StateEnv::from_process()) {
        Resolved::Override(dir) => not_a_real_folder(dir),
        Resolved::Default { new, old } if under_test_outside_temp(&new, &old) => test_state_dir(),
        Resolved::Default { old, .. } => old,
    }
}

/// The pure default behind [`dir`] for this platform, without the move.
pub fn dir_from(
    state_override: Option<&OsStr>,
    home: Option<&OsStr>,
    xdg_data_home: Option<&OsStr>,
) -> PathBuf {
    default_dir_for(Platform::current(), state_override, home, xdg_data_home)
}

/// The app data folder for `platform`: the override, else
/// `~/Library/Application Support` (macOS) or an absolute `$XDG_DATA_HOME` or
/// `~/.local/share` (elsewhere), else the temp dir; `camerata/` appended.
pub fn default_dir_for(
    platform: Platform,
    state_override: Option<&OsStr>,
    home: Option<&OsStr>,
    xdg_data_home: Option<&OsStr>,
) -> PathBuf {
    let base = non_blank(state_override).map(PathBuf::from);
    let base = match platform {
        Platform::MacOs => base
            .or_else(|| home.map(|h| PathBuf::from(h).join("Library").join("Application Support"))),
        // The XDG spec: a relative value is invalid and is ignored.
        Platform::Other => base
            .or_else(|| {
                non_blank(xdg_data_home)
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            })
            .or_else(|| home.map(|h| PathBuf::from(h).join(".local").join("share"))),
    };
    base.unwrap_or_else(std::env::temp_dir).join("camerata")
}

/// The cache folder for `platform`, exactly as every earlier version resolved its whole state
/// folder (the move reads from here, so this must not drift): the override, else
/// `~/Library/Caches` (macOS) or `$XDG_CACHE_HOME` or `~/.cache` (elsewhere), else the temp
/// dir; `camerata/` appended.
pub fn cache_dir_for(
    platform: Platform,
    state_override: Option<&OsStr>,
    home: Option<&OsStr>,
    xdg_cache_home: Option<&OsStr>,
) -> PathBuf {
    let base = non_blank(state_override).map(PathBuf::from);
    let base = match platform {
        Platform::MacOs => base.or_else(|| home.map(|h| PathBuf::from(h).join("Library/Caches"))),
        Platform::Other => base
            .or_else(|| non_blank(xdg_cache_home).map(PathBuf::from))
            .or_else(|| home.map(|h| PathBuf::from(h).join(".cache"))),
    };
    base.unwrap_or_else(std::env::temp_dir).join("camerata")
}

fn non_blank(v: Option<&OsStr>) -> Option<&OsStr> {
    v.filter(|v| !v.to_string_lossy().trim().is_empty())
}

/// True when this process is a test binary and a default folder is outside the temp dir, so it
/// must use [`test_state_dir`] instead. A binary a test started never returns from here in that
/// case: it refuses (see the module docs).
fn under_test_outside_temp(new: &Path, old: &Path) -> bool {
    let test_binary = std::env::current_exe()
        .ok()
        .is_some_and(|exe| is_cargo_test_binary(&exe));
    match test_guard(
        test_binary,
        started_by_test(),
        new,
        old,
        &std::env::temp_dir(),
    ) {
        TestGuard::Off => false,
        TestGuard::Redirect => true,
        TestGuard::Refuse => {
            eprintln!("{}", refusal(new, old));
            std::process::exit(TEST_SPAWN_REFUSAL_EXIT)
        }
    }
}

/// True when this process carries a mark that a test started it: nextest's `NEXTEST_RUN_ID`,
/// cargo's `CARGO_TARGET_TMPDIR` from a runner that passes it on or [`TEST_SPAWN_ENV`] from the
/// shared spawn helper. The data folder guard (`data_dir`) reads the same marks.
pub(crate) fn started_by_test() -> bool {
    HARNESS_ENV
        .iter()
        .chain(std::iter::once(&TEST_SPAWN_ENV))
        .any(|v| std::env::var_os(v).is_some())
}

/// What the test guard does with a default location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestGuard {
    /// Not under a test, or both default folders are inside the temp dir: resolve as usual.
    Off,
    /// A cargo test binary: use the test folder under the temp dir.
    Redirect,
    /// A binary a test started: refuse and exit.
    Refuse,
}

/// The pure rule behind the test guard. A test binary is redirected and a binary a test started
/// refuses, unless both folders are inside `temp`.
fn test_guard(
    test_binary: bool,
    started_by_test: bool,
    new: &Path,
    old: &Path,
    temp: &Path,
) -> TestGuard {
    if !(test_binary || started_by_test) || (old.starts_with(temp) && new.starts_with(temp)) {
        TestGuard::Off
    } else if test_binary {
        TestGuard::Redirect
    } else {
        TestGuard::Refuse
    }
}

/// The override tripwire (#1134) for the state folder: `dir` as the override resolved it.
fn not_a_real_folder(dir: PathBuf) -> PathBuf {
    let real = real_state_folders(Platform::current(), &StateEnv::from_process());
    refuse_override_in_real_folder(STATE_DIR_ENV, "state folder", &dir, &real);
    dir
}

/// This machine's real app data folder (`<data dir>/camerata`), whatever `CAMERATA_DATA_DIR` says.
pub fn real_app_data_folder() -> PathBuf {
    let [data, _cache] = real_state_folders(Platform::current(), &StateEnv::from_process());
    data
}

/// The override tripwire (#1134), shared by the state folder and the app data folder: when this
/// process is a test and `folder` (what the override `var` resolved to) is inside one of `real`,
/// a cargo test binary panics and a binary a test started prints one line and exits. The rule
/// gets [`under_test`] itself: this function never decides on its own that the process is not a
/// test.
pub(crate) fn refuse_override_in_real_folder(
    var: &str,
    what: &str,
    folder: &Path,
    real: &[PathBuf],
) {
    let cwd = std::env::current_dir().unwrap_or_default();
    let hit = real_folder_hit(
        under_test(),
        folder,
        real,
        &std::env::temp_dir(),
        &cwd,
        Platform::current(),
    );
    if let Some(hit) = hit {
        let line = real_folder_refusal(var, what, folder, &hit);
        if is_this_a_cargo_test_binary() {
            // In process: only the test that got here fails.
            panic!("{line}");
        }
        eprintln!("{line}");
        std::process::exit(TEST_SPAWN_REFUSAL_EXIT)
    }
}

/// True when this process is a test: a cargo test binary, or a binary a test started.
pub fn under_test() -> bool {
    is_this_a_cargo_test_binary() || started_by_test()
}

/// Whether this process is a cargo test binary, asked once.
fn is_this_a_cargo_test_binary() -> bool {
    static IS_TEST_BINARY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS_TEST_BINARY.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .is_some_and(|exe| is_cargo_test_binary(&exe))
    })
}

/// The one line the tripwire prints (or panics with): the variable, where it points, the real
/// folder that is in and the fix.
fn real_folder_refusal(var: &str, what: &str, dir: &Path, real: &Path) -> String {
    format!(
        "[camerata] Refused: {var} puts the {what} at {}, inside this machine's real {what} {}, \
         and this is a test. A test never reads or writes a real {what}: set {var} to a temp \
         folder.",
        dir.display(),
        real.display()
    )
}

/// This machine's real state folders: the app data folder and the cache folder an earlier version
/// used, from `HOME` and the XDG variables, whatever the override says.
pub fn real_state_folders(platform: Platform, env: &StateEnv) -> [PathBuf; 2] {
    [
        default_dir_for(
            platform,
            None,
            env.home.as_deref(),
            env.xdg_data_home.as_deref(),
        ),
        cache_dir_for(
            platform,
            None,
            env.home.as_deref(),
            env.xdg_cache_home.as_deref(),
        ),
    ]
}

/// The pure rule behind the override tripwire (#1134): the real folder `root` is inside, when this
/// is a test. A real folder that is itself inside `temp` is a made-up home a test built (the same
/// exemption the default guard makes), so it is not real here. Places are compared, not
/// spellings: see [`place`]. `cwd` anchors a relative `root`; `platform` says whether letter case
/// matters.
pub fn real_folder_hit(
    under_test: bool,
    root: &Path,
    real: &[PathBuf],
    temp: &Path,
    cwd: &Path,
    platform: Platform,
) -> Option<PathBuf> {
    if !under_test {
        return None;
    }
    let root_place = place::Place::of(root, cwd);
    let temp_place = place::Place::of(temp, cwd);
    real.iter()
        .filter(|folder| !place::Place::of(folder, cwd).is_inside(&temp_place, platform))
        .find(|folder| root_place.is_inside(&place::Place::of(folder, cwd), platform))
        .cloned()
}

/// The one line a binary a test started prints before it exits with [`TEST_SPAWN_REFUSAL_EXIT`].
fn refusal(new: &Path, old: &Path) -> String {
    format!(
        "[camerata] Refused: a test started this Camerata binary without {STATE_DIR_ENV}, so it \
         would read, move or write this machine's real state folders ({} and {}). Set \
         {STATE_DIR_ENV} to a temp folder on the command that starts it.",
        new.display(),
        old.display()
    )
}

/// The folder a test process uses in place of the real default folders.
fn test_state_dir() -> PathBuf {
    std::env::temp_dir()
        .join("camerata-test-state")
        .join("camerata")
}

/// True when `exe` is a cargo test binary (`target/<profile>/deps/<name>-<hash>`).
pub(crate) fn is_cargo_test_binary(exe: &Path) -> bool {
    exe.parent()
        .and_then(Path::file_name)
        .is_some_and(|dir| dir == "deps")
}

#[cfg(test)]
mod tests;
