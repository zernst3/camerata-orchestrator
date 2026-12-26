//! The built scene is what its source gives, and the scene's own arithmetic holds.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::*;

// The parts of the scene that need no browser, compiled here so their own tests run with the app's:
// the scene itself is outside the workspace.
#[allow(dead_code)]
#[path = "../../../bombe-scene/src/budget.rs"]
mod budget;
#[allow(dead_code)]
#[path = "../../../bombe-scene/src/colors.rs"]
mod colors;
#[allow(dead_code)]
#[path = "../../../bombe-scene/src/motion.rs"]
mod motion;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// The digest `scripts/build-bombe-scene.sh digest` prints: that of the lines
/// "<digest>  <path>" of every source, sorted by path.
fn source_digest() -> String {
    let scene = "crates/ui/bombe-scene";
    let mut paths = vec![
        "scripts/build-bombe-scene.sh".to_string(),
        format!("{scene}/Cargo.toml"),
        format!("{scene}/Cargo.lock"),
    ];
    for file in std::fs::read_dir(root().join(scene).join("src")).expect("the scene's sources") {
        let name = file.expect("a file").file_name();
        let name = name.to_str().expect("a plain name");
        assert!(name.ends_with(".rs"), "{name} is not covered by the digest");
        paths.push(format!("{scene}/src/{name}"));
    }
    paths.sort();
    let lines: String = paths
        .iter()
        .map(|p| {
            let bytes = std::fs::read(root().join(p)).expect(p);
            format!("{}  {p}\n", sha(&bytes))
        })
        .collect();
    sha(lines.as_bytes())
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|part| part == needle.as_bytes())
}

/// Building the app never builds the scene, so only this notices a source that was changed alone.
#[test]
fn the_built_scene_matches_its_source() {
    let source = source_digest();
    let built = include_str!("../../../assets/bombe/built.txt");
    let expected = format!(
        "source {source}\nscene.wasm {}\nscene.js {}\n",
        sha(WASM),
        sha(GLUE.as_bytes())
    );
    assert_eq!(
        built, expected,
        "the 3D scene's source or its built files changed: run scripts/build-bombe-scene.sh"
    );
    assert!(
        contains(WASM, &source),
        "scene.wasm was built from another source: run scripts/build-bombe-scene.sh"
    );
}

#[test]
fn the_built_scene_names_no_folder_of_the_machine_that_built_it() {
    for place in [concat!("/Us", "ers/"), "/home/", "/root/", "/tmp/"] {
        assert!(!contains(WASM, place), "scene.wasm names {place}");
        assert!(!contains(GLUE.as_bytes(), place), "scene.js names {place}");
    }
}

/// The app grows by these files; more than this is a decision, not an accident.
#[test]
fn the_built_scene_stays_small() {
    let kib = (WASM.len() + GLUE.len()) / 1024;
    assert!(kib <= 512, "{kib} KiB");
}

/// The script that lets the first screen go first knows it by these two marks of the app.
#[test]
fn the_first_screen_is_known_by_marks_the_app_still_has() {
    let read = |path: &str| std::fs::read_to_string(root().join(path)).expect(path);
    for (mark, file) in [
        (r#"class: "app-root""#, "crates/ui/src/main.rs"),
        (
            r#"class: "pg-empty", "Loading"#,
            "crates/ui/src/cockpit/projects_home.rs",
        ),
    ] {
        assert!(read(file).contains(mark), "{file} has no {mark}");
    }
    for name in [".app-root", ".pg-empty", "'Loading'"] {
        assert!(FIRST_SCREEN_SCRIPT.contains(name), "{name}");
    }
}

/// The crates compiled into the scene are the lock file's, and the notices name them as they are.
#[test]
fn the_notices_name_the_crates_of_the_scene_at_their_locked_versions() {
    let read = |path: &str| std::fs::read_to_string(root().join(path)).expect(path);
    let lock = read("crates/ui/bombe-scene/Cargo.lock");
    let notices = read("docs/THIRD_PARTY_NOTICES.md");
    let section = notices
        .split("## The Bombe background")
        .nth(1)
        .expect("the notices' section on the scene");
    // Used while compiling only, or not on this target: nothing of them is in the file.
    let mut not_in_the_file = lock_only(section, &lock);
    not_in_the_file.dedup();
    assert_eq!(
        not_in_the_file,
        [
            "autocfg",
            "bumpalo",
            "crunchy",
            "open-enum-derive",
            "proc-macro2",
            "quote",
            "rustversion",
            "syn",
            "thiserror-impl",
            "version_check",
            "wasm-bindgen-macro",
            "wasm-bindgen-macro-support",
            "zerocopy-derive",
        ],
        "name the new crates in docs/THIRD_PARTY_NOTICES.md"
    );
}

/// The packages of `lock` that `section` does not name at the locked version.
fn lock_only(section: &str, lock: &str) -> Vec<String> {
    lock.split("[[package]]")
        .skip(1)
        .filter_map(|package| {
            let field = |name: &str| {
                package
                    .lines()
                    .find_map(|l| l.strip_prefix(&format!("{name} = \""))?.strip_suffix('"'))
            };
            let (name, version) = (field("name")?, field("version")?);
            let named = section.contains(&format!("`{name}` {version}"));
            (!named && name != "camerata-bombe-scene").then(|| name.to_string())
        })
        .collect()
}

#[test]
fn the_app_and_the_scene_agree_on_the_defaults() {
    let (app, scene) = (SceneColors::TODAY, colors::Colors::default());
    assert_eq!(
        (app.cabinet, app.drum_face, app.light, app.shadow_strength),
        (
            scene.cabinet,
            scene.drum_face,
            scene.light,
            scene.shadow_strength
        )
    );
    let (app, scene) = (FrameBudget::DEFAULT, budget::FrameBudget::default());
    assert_eq!(f64::from(app.max_fps), scene.max_fps);
    assert_eq!(
        f64::from(app.effects_off_above_ms),
        scene.effects_off_above_ms
    );
    // And every choice Settings offers reaches the scene as it is.
    for fps in FrameBudget::MAX_FPS_CHOICES.map(f64::from) {
        for ms in FrameBudget::EFFECTS_CHOICES.map(f64::from) {
            let taken = budget::FrameBudget::from_saved(fps, ms);
            assert_eq!((taken.max_fps, taken.effects_off_above_ms), (fps, ms));
        }
    }
}

#[test]
fn the_settings_go_over_in_the_order_the_scene_takes_them() {
    let settings = SceneSettings {
        running: true,
        drift: false,
        budget: FrameBudget {
            max_fps: 24,
            effects_off_above_ms: 60,
        },
        colors: SceneColors {
            cabinet: 1,
            drum_face: 2,
            light: 3,
            shadow_strength: 0.5,
        },
    };
    assert_eq!(settings.as_js(), "[true, false, 24, 60, 1, 2, 3, 0.5]");
    let lib = std::fs::read_to_string(root().join("crates/ui/bombe-scene/src/lib.rs"))
        .expect("the scene's lib.rs");
    let start = lib.split("pub fn start(").nth(1).expect("start");
    let takes: Vec<&str> = start
        .split(')')
        .next()
        .expect("its arguments")
        .lines()
        .filter_map(|line| line.trim().split_once(':'))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        takes,
        [
            "canvas",
            "report",
            "frames",
            "running",
            "drift",
            "max_fps",
            "effects_off_above_ms",
            "cabinet",
            "drum_face",
            "light",
            "shadow_strength"
        ]
    );
}

#[test]
fn the_page_is_told_everything_the_scene_can_do() {
    for name in [
        "start",
        "on_frame",
        "apply",
        "stop",
        "hold_picture",
        "probe",
    ] {
        assert!(
            GLUE.contains(&format!("exports.{name} = {name};"))
                || GLUE.contains(&format!("function {name}(")),
            "scene.js has no {name}"
        );
    }
}
