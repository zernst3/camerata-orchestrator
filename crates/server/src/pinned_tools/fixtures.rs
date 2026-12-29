//! Fake pinned tools for tests: no test downloads anything (#587).
//!
//! [`FakeTools`] builds, for one platform, a fake archive of every artifact (each tool a small
//! `/bin/sh` script), pins over those archives' REAL SHA-256 values, and a [`FakeSource`] that
//! serves them from memory. A [`ToolEnv`] over a temporary tooling folder then provisions
//! through the very code the product runs: download, checksum check, unpack, marker, and for
//! semgrep and eslint the venv and npm steps (the fake Python and the fake Node answer them).
//!
//! Every fake program appends the `PATH` it was started with to its `runs` record, so a test can
//! prove which `PATH` a tool saw and that it ran at all. A fake records outside every install
//! tree ([`RECORD`]): the whole-tree check (#709) refuses a tool whose install gained a file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::fetch::{sha256_hex, ArtifactSource};
use super::pins::{self, ArchiveKind, Artifact, ArtifactPins, PlatformPin};
use super::platform::Platform;
use super::ToolEnv;

/// Serves files from memory, records every URL asked for, and can be made to fail.
#[derive(Default)]
pub struct FakeSource {
    served: Mutex<HashMap<String, Vec<u8>>>,
    fetched: Mutex<Vec<String>>,
    fail_all: Mutex<Option<String>>,
    delay: Mutex<Option<std::time::Duration>>,
    held: Mutex<Option<String>>,
}

impl FakeSource {
    /// Serve `bytes` at `url`.
    pub fn serve(&self, url: &str, bytes: Vec<u8>) {
        self.served
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url.to_string(), bytes);
    }

    /// Make every later fetch fail with `why` (a network outage).
    pub fn fail_everything(&self, why: &str) {
        *self.fail_all.lock().unwrap_or_else(|e| e.into_inner()) = Some(why.to_string());
    }

    /// Make every later fetch take `delay` (a slow network).
    pub fn delay_every_fetch(&self, delay: std::time::Duration) {
        *self.delay.lock().unwrap_or_else(|e| e.into_inner()) = Some(delay);
    }

    /// Keep every fetch of a URL that contains `part` waiting until [`Self::let_go`].
    pub fn hold(&self, part: &str) {
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = Some(part.to_string());
    }

    /// Let the fetches held by [`Self::hold`] go on.
    pub fn let_go(&self) {
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn holds(&self, url: &str) -> bool {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.as_deref().is_some_and(|part| url.contains(part))
    }

    /// Every URL fetched so far, in order.
    pub fn fetched(&self) -> Vec<String> {
        self.fetched
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[async_trait::async_trait]
impl ArtifactSource for FakeSource {
    async fn fetch(&self, url: &str) -> Result<Vec<u8>, String> {
        self.fetched
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(url.to_string());
        let delay = *self.delay.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(delay) = delay {
            tokio::time::sleep(delay).await;
        }
        while self.holds(url) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        if let Some(why) = self
            .fail_all
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(why);
        }
        self.served
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(url)
            .cloned()
            .ok_or_else(|| format!("the fixture serves nothing at {url}"))
    }
}

/// A gzip tar archive of `(path, content)` files, every one mode 0755.
pub fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::fast(),
    ));
    for (path, content) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(&mut header, path, *content)
            .expect("append to an in-memory archive");
    }
    builder
        .into_inner()
        .and_then(|gz| gz.finish())
        .expect("finish an in-memory archive")
}

/// An xz tar archive of `(path, content)` files, every one mode 0755 (Typst's release format).
pub fn tar_xz(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (path, content) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(content.len() as u64);
        header.set_mode(0o755);
        header.set_cksum();
        builder
            .append_data(&mut header, path, *content)
            .expect("append to an in-memory archive");
    }
    let tar_bytes = builder.into_inner().expect("finish an in-memory archive");
    let mut xz = Vec::new();
    lzma_rs::xz_compress(&mut std::io::BufReader::new(tar_bytes.as_slice()), &mut xz)
        .expect("xz an in-memory archive");
    xz
}

/// The text of [`RECORD`] as a literal, so the fakes below can be `concat!`ed constants.
macro_rules! record_fn {
    () => {
        r#"rec() { r=$(printf %s "$0" | sed s#/pinned/#/fake-records/#); mkdir -p "${r%/*}"; printf %s.%s "$r" "$1"; }"#
    };
}

/// The shell function every fake records with: `"$(rec runs)"` is the path of the `runs` record
/// of the program `$0`, which is `$0.runs` with the `pinned` folder of its path read as
/// `fake-records`, so a record never lands inside an install tree (#709). Written with no quote
/// character, so a fake can carry it inside a single-quoted string. [`FakeTools::runs_of`] and
/// [`FakeTools::recorded`] read the same place.
pub const RECORD: &str = record_fn!();

/// Where a fake at `program` keeps its `what` record: see [`RECORD`].
pub fn record_path(program: &Path, what: &str) -> PathBuf {
    let text = program
        .to_string_lossy()
        .replacen("/pinned/", "/fake-records/", 1);
    PathBuf::from(format!("{text}.{what}"))
}

/// The fake Typst: answers `--version`; `compile IN OUT ...` writes a one-line stand-in for a PDF
/// at OUT. It cannot render the report: a test that reads the PDF's text needs a real Typst (see
/// [`seed_fakes_under_the_real_pins`]).
pub const FAKE_TYPST: &str = concat!(
    "#!/bin/sh\n",
    record_fn!(),
    r#"
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "typst 0.15.0 (fake)"; exit 0; fi
if [ "$1" = "compile" ]; then printf '%%PDF-1.7\n%% fake typst\n' > "$3"; exit 0; fi
echo "fake typst: unexpected $*" >&2
exit 2
"#
);

/// The fake ruff: answers `--version`; for `check`, reports one finding of the first selected
/// code in `app.py` of the folder it runs in.
pub const FAKE_RUFF: &str = concat!(
    "#!/bin/sh\n",
    record_fn!(),
    r#"
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "ruff 0.17.5"; exit 0; fi
sel=""; prev=""
for a in "$@"; do if [ "$prev" = "--select" ]; then sel="$a"; fi; prev="$a"; done
code="${sel%%,*}"
printf '[{"code":"%s","filename":"%s/app.py","location":{"row":1,"column":1},"message":"fake ruff finding"}]\n' "$code" "$PWD"
"#
);

/// A fake ruff that reports a fixed, seeded rate of findings (#719): of the `.py` files under the
/// folder it runs in (`.git` left out), in byte order of their paths, the one at index `seed`
/// and every `every`th after it get one finding each, of the first selected code at line 1.
/// Deterministic: the same tree gives the same findings on every run and every machine.
pub fn ruff_with_findings(every: usize, seed: usize) -> String {
    assert!(every > 0, "a finding rate of one in zero files");
    r#"#!/bin/sh
{RECORD}
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "ruff 0.17.5"; exit 0; fi
sel=""; prev=""
for a in "$@"; do if [ "$prev" = "--select" ]; then sel="$a"; fi; prev="$a"; done
code="${sel%%,*}"
find . -path ./.git -prune -o -type f -name '*.py' -print | sed 's|^\./||' | LC_ALL=C sort | \
awk -v every=@EVERY@ -v seed=@SEED@ -v code="$code" -v dir="$PWD" '
BEGIN { printf "["; n = 0 }
(NR - 1) % every == seed % every {
  if (n++) printf ",";
  printf "{\"code\":\"%s\",\"filename\":\"%s/%s\",\"location\":{\"row\":1,\"column\":1},\"message\":\"fake ruff finding\"}", code, dir, $0
}
END { print "]" }'
"#
    .replace("{RECORD}", RECORD)
    .replace("@EVERY@", &every.to_string())
    .replace("@SEED@", &seed.to_string())
}

/// The fake osv-scanner: answers `--version`; a scan reports no vulnerabilities.
pub const FAKE_OSV: &str = concat!(
    "#!/bin/sh\n",
    record_fn!(),
    r#"
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "osv-scanner version: 1.9.2"; exit 0; fi
echo '{"results":[]}'
"#
);

/// The fake semgrep a fake `pip install` writes into the venv. Its record says that it read every
/// file.
const FAKE_SEMGREP: &str = concat!(
    "#!/bin/sh\n",
    record_fn!(),
    r#"
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "1.185.0"; exit 0; fi
for a in "$@"; do case "$a" in --json-output=*) record="${a#--json-output=}";; esac; done
if [ -n "$record" ]; then {
  printf "{\"paths\":{\"scanned\":["
  find . -type f | while read -r f; do printf "%s\"%s\"" "$sep" "${f#./}"; sep=,; done
  printf "]},\"errors\":[],\"time\":{\"fixpoint_timeouts\":[]}}"
} > "$record"; fi
echo "{\"version\":\"2.1.0\",\"runs\":[{\"results\":[]}]}"
"#
);

/// The fake CPython: `-m venv DIR` makes a venv whose python is this script; that python's
/// `-m pip install` writes the fake semgrep beside it.
fn fake_python() -> String {
    format!(
        r#"#!/bin/sh
{RECORD}
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "Python 3.12.16"; exit 0; fi
if [ "$1" = "-m" ] && [ "$2" = "venv" ]; then
  mkdir -p "$3/bin" && cp "$0" "$3/bin/python" && exit 0
fi
if [ "$1" = "-m" ] && [ "$2" = "pip" ]; then
  env > "$(rec pip-env)"
  echo "$*" > "$(rec pip-args)"
  d=$(dirname "$0")
  SEMGREP_BODY='{FAKE_SEMGREP}'
  printf '%s' "$SEMGREP_BODY" > "$d/semgrep" && chmod +x "$d/semgrep" && exit 0
fi
echo "fake python: unexpected $*" >&2
exit 2
"#
    )
}

/// The fake Node.js: runs npm's script (`--version`, and `ci`/`install`, which lay down every
/// pinned eslint package) and eslint's script (`--version`, and a lint that reports one clean
/// file).
fn fake_node() -> String {
    let mut install = String::from(
        "    rm -rf node_modules\n    mkdir -p node_modules/.bin node_modules/eslint/bin\n",
    );
    for spec in crate::tool_provisioning::ESLINT_NPM_PACKAGES {
        let name = crate::tool_provisioning::npm_package_name(spec);
        let version = crate::tool_provisioning::npm_pinned_version(spec).unwrap_or("0.0.0");
        install.push_str(&format!(
            "    mkdir -p node_modules/{name}\n    printf '{{\"version\":\"{version}\"}}' > node_modules/{name}/package.json\n"
        ));
    }
    install.push_str(
        "    printf '#!/bin/sh\\nexit 0\\n' > node_modules/.bin/eslint\n    chmod +x node_modules/.bin/eslint\n    printf '// fake eslint\\n' > node_modules/eslint/bin/eslint.js\n",
    );
    format!(
        r#"#!/bin/sh
{RECORD}
echo "$PATH" >> "$(rec runs)"
if [ "$1" = "--version" ]; then echo "v24.22.3"; exit 0; fi
script="$1"; shift
case "$script" in
  *npm-cli.js)
    if [ "$1" = "--version" ]; then echo "11.0.0"; exit 0; fi
    env > "$(rec npm-env)"
    echo "$*" > "$(rec npm-args)"
{install}    exit 0
    ;;
  *eslint.js)
    if [ "$1" = "--version" ]; then echo "v9.39.5"; exit 0; fi
    echo "$PWD" >> "$(rec eslint-runs)"
    printf '[{{"filePath":"%s/app.js","messages":[]}}]\n' "$PWD"
    exit 0
    ;;
esac
echo "fake node: unexpected $script" >&2
exit 2
"#
    )
}

/// A leaked copy of `real`'s pin for `platform`, pointing at a fixture URL and pinned to the
/// checksum of `bytes`.
fn fake_pins(
    real: &'static ArtifactPins,
    platform: Platform,
    bytes: &[u8],
) -> &'static ArtifactPins {
    let real_pin = real
        .for_platform(platform)
        .expect("the real pins cover every platform the fixture builds for");
    let pin: &'static [PlatformPin] = Box::leak(Box::new([PlatformPin {
        platform,
        url: Box::leak(
            format!("https://fixture.invalid/{}", real.install_dir_name()).into_boxed_str(),
        ),
        sha256: Box::leak(sha256_hex(bytes).into_boxed_str()),
        files: real_pin.files,
    }]));
    Box::leak(Box::new(ArtifactPins { pins: pin, ..*real }))
}

/// The fake archive of `artifact` laid out as `pin`'s files.
fn fake_archive(artifact: Artifact, pin: &PlatformPin, kind: ArchiveKind) -> Vec<u8> {
    fake_archive_with(artifact, pin, kind, &[])
}

/// [`fake_archive`] with `extra` files packed beside the fake's own (an archive cannot hold them
/// when the release is a bare binary, osv-scanner's).
fn fake_archive_with(
    artifact: Artifact,
    pin: &PlatformPin,
    kind: ArchiveKind,
    extra: &[(&str, &[u8])],
) -> Vec<u8> {
    let entry = pin.files[0];
    let python = fake_python();
    let node = fake_node();
    let mut files: Vec<(&str, &[u8])> = match (artifact, kind) {
        (Artifact::OsvScanner, _) | (_, ArchiveKind::Binary) => {
            assert!(extra.is_empty(), "a bare binary holds no other file");
            return FAKE_OSV.as_bytes().to_vec();
        }
        (Artifact::Ruff, _) => vec![(entry, FAKE_RUFF.as_bytes())],
        (Artifact::Python, _) => vec![(entry, python.as_bytes())],
        (Artifact::Node, _) => vec![
            (entry, node.as_bytes()),
            (pin.files[1], b"// fake npm-cli.js\n"),
        ],
        (Artifact::Typst, _) => vec![(entry, FAKE_TYPST.as_bytes())],
    };
    files.extend_from_slice(extra);
    match kind {
        ArchiveKind::TarXz => tar_xz(&files),
        _ => tar_gz(&files),
    }
}

/// A temporary tooling folder, fake archives of every artifact served from memory, and a
/// [`ToolEnv`] over both with pins that match the fakes.
pub struct FakeTools {
    pub env: ToolEnv,
    pub source: Arc<FakeSource>,
    pub platform: Platform,
    archives: HashMap<Artifact, (String, Vec<u8>)>,
    _dir: tempfile::TempDir,
}

impl FakeTools {
    /// Fakes for the platform this test runs on (Linux x86_64 when it has none).
    pub fn new() -> Self {
        Self::for_platform(Platform::current().unwrap_or(Platform::LinuxX64))
    }

    pub fn for_platform(platform: Platform) -> Self {
        Self::with_archives(platform, &[])
    }

    /// Fakes whose ruff reports nothing: every preview still RUNS (the ledger records it as run),
    /// for a test such as the rehearsal whose expected findings must not change.
    pub fn quiet() -> Self {
        Self::with_tool_script(
            Artifact::Ruff,
            &format!("#!/bin/sh\n{RECORD}\necho \"$PATH\" >> \"$(rec runs)\"\nif [ \"$1\" = \"--version\" ]; then echo \"ruff 0.17.5\"; exit 0; fi\necho '[]'\n"),
        )
    }

    /// Fakes whose ruff reports a fixed, seeded rate of findings ([`ruff_with_findings`]): the
    /// deterministic tool path runs with real rows, the same ones on every run (#719).
    pub fn with_ruff_findings(every: usize, seed: usize) -> Self {
        Self::with_tool_script(Artifact::Ruff, &ruff_with_findings(every, seed))
    }

    /// Fakes whose semgrep reports `sarif` (one JSON text) for every folder it is run on. The
    /// fake Python that writes it holds it between single quotes.
    pub fn with_semgrep_sarif(sarif: &str) -> Self {
        Self::with_semgrep_sarif_where(".", sarif)
    }

    /// [`Self::with_semgrep_sarif`] for the folders that hold `path`. In every other one semgrep
    /// finds nothing.
    pub fn with_semgrep_sarif_where(path: &str, sarif: &str) -> Self {
        assert!(!sarif.contains(['\'', '\n', '$', '`', '\\']), "{sarif}");
        const NOTHING: &str = r#"echo "{\"version\":\"2.1.0\",\"runs\":[{\"results\":[]}]}""#;
        let python = fake_python();
        assert!(python.contains(NOTHING));
        let sarif = sarif.replace('"', "\\\"");
        Self::with_tool_script(
            Artifact::Python,
            &python.replace(
                NOTHING,
                &format!("if [ -e {path} ]; then echo \"{sarif}\"; else {NOTHING}; fi"),
            ),
        )
    }

    /// Fakes whose semgrep finds nothing and leaves a record in which no file named `unread` was
    /// read and the functions of `given_up` (a JSON list) were not followed to the end.
    pub fn with_semgrep_record(unread: &str, given_up: &str) -> Self {
        assert!(
            !given_up.contains(['\'', '\n', '$', '`', '\\', '%']),
            "{given_up}"
        );
        const READ: &str = "find . -type f |";
        const GIVEN_UP: &str = r#"\"fixpoint_timeouts\":[]"#;
        let python = fake_python();
        assert!(python.contains(READ) && python.contains(GIVEN_UP));
        let given_up = given_up.replace('"', "\\\"");
        Self::with_tool_script(
            Artifact::Python,
            &python
                .replace(READ, &format!("find . -type f ! -name \"{unread}\" |"))
                .replace(GIVEN_UP, &format!("\\\"fixpoint_timeouts\\\":{given_up}")),
        )
    }

    /// Fakes whose semgrep finds nothing and leaves a record with `errors` (a JSON list).
    pub fn with_semgrep_errors(errors: &str) -> Self {
        assert!(
            !errors.contains(['\'', '\n', '$', '`', '\\', '%']),
            "{errors}"
        );
        const ERRORS: &str = r#"\"errors\":[]"#;
        let python = fake_python();
        assert!(python.contains(ERRORS));
        let errors = errors.replace('"', "\\\"");
        Self::with_tool_script(
            Artifact::Python,
            &python.replace(ERRORS, &format!("\\\"errors\\\":{errors}")),
        )
    }

    /// Fakes whose semgrep is never done where `case` (a pattern of the shell) fits its arguments.
    /// Its record names only files under 64 KB as read.
    pub fn with_semgrep_never_done(case: &str) -> Self {
        assert!(!case.contains(['\'', '$', '`', '\\']), "{case}");
        const ANSWER: &str = "for a in \"$@\"; do case";
        const READ: &str = "find . -type f |";
        let python = fake_python();
        assert!(python.contains(ANSWER) && python.contains(READ));
        let wait = format!("case \"$*\" in {case}) sleep 600;; esac\n{ANSWER}");
        Self::with_tool_script(
            Artifact::Python,
            &python
                .replace(ANSWER, &wait)
                .replace(READ, "find . -type f -size -65k |"),
        )
    }

    /// Fakes whose semgrep is the real `program`: every step around it is the product's own.
    pub fn with_semgrep_program(program: &std::path::Path) -> Self {
        const ANSWER: &str = "for a in \"$@\"; do case";
        let program = program.to_str().expect("UTF-8");
        assert!(!program.contains(['\'', '"', '$', '`', '\\']), "{program}");
        let python = fake_python();
        assert!(python.contains(ANSWER));
        Self::with_tool_script(
            Artifact::Python,
            &python.replace(ANSWER, &format!("exec \"{program}\" \"$@\"\n{ANSWER}")),
        )
    }

    /// Fakes where osv-scanner is `script` (a test that needs it to report something).
    pub fn with_osv_script(script: &str) -> Self {
        Self::with_tool_script(Artifact::OsvScanner, script)
    }

    /// Fakes where the single-program tool `artifact` (ruff, osv-scanner or CPython) is `script`,
    /// packed the way its release is (a bare binary for osv-scanner, else a tar archive).
    pub fn with_tool_script(artifact: Artifact, script: &str) -> Self {
        Self::with_tool_scripts(&[(artifact, script)])
    }

    /// [`Self::with_tool_script`] for several tools at once.
    pub fn with_tool_scripts(scripts: &[(Artifact, &str)]) -> Self {
        let platform = Platform::current().unwrap_or(Platform::LinuxX64);
        let archive = |artifact: Artifact, script: &str| {
            let real = pins::pins(artifact);
            let entry = real
                .for_platform(platform)
                .expect("the real pins cover every platform")
                .files[0];
            match real.kind {
                ArchiveKind::TarGz => tar_gz(&[(entry, script.as_bytes())]),
                ArchiveKind::TarXz => tar_xz(&[(entry, script.as_bytes())]),
                ArchiveKind::Binary => script.as_bytes().to_vec(),
            }
        };
        let archives: Vec<(Artifact, Vec<u8>)> = scripts
            .iter()
            .map(|(artifact, script)| (*artifact, archive(*artifact, script)))
            .collect();
        Self::with_archives(platform, &archives)
    }

    /// Fakes whose `artifact` archive also holds `extra` files under its install folder (a
    /// standard library module beside the fake CPython, a data file beside the fake ruff), so a
    /// test can change a file the pin does not list (#709).
    pub fn with_extra_files(artifact: Artifact, extra: &[(&str, &[u8])]) -> Self {
        let platform = Platform::current().unwrap_or(Platform::LinuxX64);
        let real = pins::pins(artifact);
        let pin = real
            .for_platform(platform)
            .expect("the real pins cover every platform");
        let bytes = fake_archive_with(artifact, pin, real.kind, extra);
        Self::with_archives(platform, &[(artifact, bytes)])
    }

    /// Fakes for `platform`, with `overrides` as the exact bytes served (and pinned) for those
    /// artifacts.
    pub fn with_archives(platform: Platform, overrides: &[(Artifact, Vec<u8>)]) -> Self {
        let dir = tempfile::TempDir::new().expect("a temporary tooling folder");
        let source = Arc::new(FakeSource::default());
        let mut table: HashMap<Artifact, &'static ArtifactPins> = HashMap::new();
        let mut archives = HashMap::new();
        for artifact in pins::ALL_ARTIFACTS {
            let real = pins::pins(artifact);
            let real_pin = real
                .for_platform(platform)
                .expect("the real pins cover every platform");
            let bytes = overrides
                .iter()
                .find(|(a, _)| *a == artifact)
                .map(|(_, b)| b.clone())
                .unwrap_or_else(|| fake_archive(artifact, real_pin, real.kind));
            let fake = fake_pins(real, platform, &bytes);
            let url = fake.pins[0].url.to_string();
            source.serve(&url, bytes.clone());
            archives.insert(artifact, (url, bytes));
            table.insert(artifact, fake);
        }
        let env = ToolEnv::new(dir.path().join("tooling"), Some(platform), source.clone())
            .with_pins(move |a| table[&a]);
        Self {
            env,
            source,
            platform,
            archives,
            _dir: dir,
        }
    }

    /// Serve different bytes than the pin's for `artifact`: its download now fails the checksum.
    pub fn tamper(&self, artifact: Artifact) {
        let (url, bytes) = &self.archives[&artifact];
        let mut tampered = bytes.clone();
        tampered.extend_from_slice(b"\n# tampered\n");
        self.source.serve(url, tampered);
    }

    /// Serve the first half of `artifact`'s file: a download cut short. It fails the checksum.
    pub fn truncate(&self, artifact: Artifact) {
        let (url, bytes) = &self.archives[&artifact];
        self.source.serve(url, bytes[..bytes.len() / 2].to_vec());
    }

    /// The tooling folder.
    pub fn tooling(&self) -> &Path {
        &self.env.tooling
    }

    /// The installed entry point of `artifact` (whether or not it is installed yet).
    pub fn entry(&self, artifact: Artifact) -> PathBuf {
        super::fetch::entry_point(&self.env.tooling, self.env.pins(artifact), self.platform)
            .expect("the fake pins name an entry point")
    }

    /// What the fake recorded beside `program` under `suffix` (`npm-env`, `npm-args`,
    /// `pip-env`, `pip-args`), or an empty string.
    pub fn recorded(program: &Path, suffix: &str) -> String {
        std::fs::read_to_string(record_path(program, suffix)).unwrap_or_default()
    }

    /// Every `PATH` the program at `program` was started with, one per run.
    pub fn runs_of(program: &Path) -> Vec<String> {
        std::fs::read_to_string(record_path(program, "runs"))
            .map(|s| s.lines().map(str::to_string).collect())
            .unwrap_or_default()
    }
}

impl Default for FakeTools {
    fn default() -> Self {
        Self::new()
    }
}

/// The `typst` on this test machine's `PATH`, when it has one. Test fixture code only: the
/// product never looks for a `typst` on `PATH`.
pub fn typst_of_the_test_machine() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("typst"))
        .find(|candidate| candidate.is_file())
}

/// Seed `tooling` with fake tools that read as installed under the REAL pins, so a `camerata`
/// binary started by a test with `CAMERATA_TOOLING_DIR=<tooling>` and `CAMERATA_OFFLINE=1`
/// finds every tool ready and downloads nothing. Each downloaded artifact is written as its fake
/// at the real pin's paths with the real pin's marker; eslint and semgrep are then installed by
/// the fake Node.js and the fake CPython, exactly as the product installs them. Nothing is
/// fetched (the source serves nothing).
///
/// Typst is the one exception: a fake cannot render a PDF, and the binaries these tests start
/// write real ones. When the test machine has a `typst` ([`typst_of_the_test_machine`]) a copy
/// of it is seeded as the pinned Typst; otherwise the fake is, and a test that reads the PDF
/// gates on the test machine's Typst as it did before #587.
pub async fn seed_fakes_under_the_real_pins(tooling: &Path) {
    let platform = Platform::current().unwrap_or(Platform::LinuxX64);
    for artifact in pins::ALL_ARTIFACTS {
        let real = pins::pins(artifact);
        let pin = real
            .for_platform(platform)
            .expect("the real pins cover every platform");
        let dir = super::fetch::install_dir(tooling, real);
        let bytes = fake_archive(artifact, pin, real.kind);
        std::fs::create_dir_all(&dir).expect("the install folder");
        match real.kind {
            ArchiveKind::TarXz => {
                use std::os::unix::fs::PermissionsExt;
                let entry = dir.join(pin.files[0]);
                std::fs::create_dir_all(entry.parent().expect("the entry has a folder"))
                    .expect("the entry folder");
                match typst_of_the_test_machine() {
                    Some(real_typst) => {
                        std::fs::copy(&real_typst, &entry).expect("copy the machine's typst");
                    }
                    None => std::fs::write(&entry, FAKE_TYPST).expect("write the fake"),
                }
                std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o755))
                    .expect("make the typst executable");
            }
            ArchiveKind::TarGz => {
                let gz = flate2::read::GzDecoder::new(bytes.as_slice());
                let mut archive = tar::Archive::new(gz);
                archive.set_preserve_permissions(true);
                archive.unpack(&dir).expect("unpack the fake");
            }
            ArchiveKind::Binary => {
                use std::os::unix::fs::PermissionsExt;
                let entry = dir.join(pin.files[0]);
                std::fs::write(&entry, &bytes).expect("write the fake");
                std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o755))
                    .expect("make the fake executable");
            }
        }
        super::tree::write_tree_manifest(&dir).expect("the tree record");
        std::fs::write(
            dir.join(super::fetch::INSTALL_MARKER),
            super::fetch::marker_text(real, pin),
        )
        .expect("the marker");
    }
    let source = Arc::new(FakeSource::default());
    let env = ToolEnv::new(tooling, Some(platform), source.clone());
    let all = super::RequiredTools {
        scan_tools: [
            crate::scan_tools::ScanTool::Ruff,
            crate::scan_tools::ScanTool::Eslint,
            crate::scan_tools::ScanTool::Semgrep,
        ]
        .into_iter()
        .collect(),
        dep_audit: true,
        report_pdf: true,
    };
    super::provision_tool_set(&env, &all, true)
        .await
        .unwrap_or_else(|refusal| panic!("seeding the fake tools: {refusal}"));
    assert!(source.fetched().is_empty(), "seeding downloads nothing");
}

/// Replace the Typst in a seeded `tooling` folder with the REAL Typst release, installed through
/// the REAL pin: `archive` (the official release file, which the caller fetched) is served by a
/// fixture source at the pin's own URL, and the install checks it against the pin's SHA-256 like
/// any first run. Returns the installed binary. The clean-container proof uses it, so its PDF is
/// rendered by the pinned Typst and nothing else.
pub async fn seed_real_typst_from_archive(tooling: &Path, archive: Vec<u8>) -> PathBuf {
    let real = pins::pins(Artifact::Typst);
    let platform = Platform::current().expect("the real Typst is pinned for this machine");
    let pin = real
        .for_platform(platform)
        .expect("the real pins cover every platform");
    let _ = std::fs::remove_dir_all(super::fetch::install_dir(tooling, real));
    let source = Arc::new(FakeSource::default());
    source.serve(pin.url, archive);
    let env = ToolEnv::new(tooling, Some(platform), source.clone());
    let typst = env
        .ensure(Artifact::Typst)
        .await
        .unwrap_or_else(|e| panic!("the real Typst archive did not install under its pin: {e}"));
    assert_eq!(
        source.fetched(),
        vec![pin.url.to_string()],
        "fetched at the pin's URL"
    );
    typst
}

/// Replace the program `artifact` installs in a seeded `tooling` folder with `body` (a test's own
/// stand-in), and record its new hash and tree so the install still verifies. Only a test does
/// this on purpose; in the product a changed entry file is reinstalled and any other changed file
/// refuses the tool (#709).
pub fn replace_installed_program(tooling: &Path, artifact: Artifact, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let real = pins::pins(artifact);
    let platform = Platform::current().unwrap_or(Platform::LinuxX64);
    let pin = real
        .for_platform(platform)
        .expect("the real pins cover every platform");
    let dir = super::fetch::install_dir(tooling, real);
    let entry = dir.join(pin.files[0]);
    let _ = std::fs::remove_file(&entry);
    std::fs::write(&entry, body).expect("write the stand-in");
    std::fs::set_permissions(&entry, std::fs::Permissions::from_mode(0o755))
        .expect("make the stand-in executable");
    super::tree::write_tree_manifest(&dir).expect("the tree record");
    entry
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seeded fake ruff picks its files by the documented rule, so a test can compute the
    /// findings it will report from the tree alone (#719).
    #[test]
    fn the_seeded_fake_ruff_reports_the_files_its_rate_picks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for file in [
            "src/b/z.py",
            "src/a.py",
            "a/m.py",
            "top.py",
            ".git/hook.py",
            "notes.txt",
        ] {
            let at = root.join(file);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, "x = 1\n").unwrap();
        }
        let script = root.join("ruff.sh");
        std::fs::write(&script, ruff_with_findings(2, 1)).unwrap();
        let out = std::process::Command::new("/bin/sh")
            .arg(&script)
            .args(["check", "--select", "S101,S102", "."])
            .current_dir(root)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        let rows: Vec<serde_json::Value> = serde_json::from_slice(&out.stdout).unwrap();
        // In byte order: a/m.py, src/a.py, src/b/z.py, top.py; index 1 and every 2nd after it.
        let picked: Vec<(String, String)> = rows
            .iter()
            .map(|r| {
                let path = r["filename"].as_str().unwrap();
                let rel = path.rsplit_once(&*root.to_string_lossy()).unwrap().1;
                (r["code"].as_str().unwrap().to_string(), rel.to_string())
            })
            .collect();
        assert_eq!(
            picked,
            [
                ("S101".to_string(), "/src/a.py".to_string()),
                ("S101".to_string(), "/top.py".to_string()),
            ]
        );
        // A tree with no Python file: an empty list, which ruff's parser reads as no findings.
        let empty = tempfile::tempdir().unwrap();
        let out = std::process::Command::new("/bin/sh")
            .arg(&script)
            .args(["check", "--select", "S101", "."])
            .current_dir(empty.path())
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "[]");
    }
}
