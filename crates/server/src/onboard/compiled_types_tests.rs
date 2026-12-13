//! #996 item 1: compiled code and packaged builds are code, so they were kept out of the binary
//! group whose label ends "(not code)" (#861). They are their own Not read group with a label of
//! their own, never under File type not recognized and never under the binary group.

use super::files::{
    is_admissible_text, is_binary_type, is_compiled_type, is_noise_path, is_not_inspected_type,
    not_read_type_line, split_unrecognized, COMPILED_TYPES,
};

const COMPILED: &str = "Compiled code and packaged builds (not source code)";
const BINARY: &str = "Images, fonts and other binary files (not code)";

/// Every compiled or packaged type the review named, each type line under the new group.
const COMPILED_TYPES_NAMED: [&str; 11] = [
    ".exe", ".dll", ".so", ".dylib", ".class", ".pyc", ".wasm", ".bin", ".jar", ".war", ".ear",
];

#[test]
fn each_compiled_or_packaged_type_line_names_its_own_group() {
    for code in COMPILED_TYPES_NAMED {
        assert_eq!(
            not_read_type_line(code, 1),
            format!("{COMPILED} ({code}, 1 file)")
        );
        assert_eq!(
            not_read_type_line(code, 3),
            format!("{COMPILED} ({code}, 3 files)")
        );
    }
    // The other groups keep their lines.
    assert_eq!(
        not_read_type_line(".png", 1),
        format!("{BINARY} (.png, 1 file)")
    );
    assert_eq!(
        not_read_type_line(".zzz", 1),
        "File type not recognized (.zzz, 1 file)"
    );
}

/// The walk still never opens them: they are in `unrecognized` and are split off from the types
/// nobody has listed, matched without case.
#[test]
fn the_walk_names_compiled_files_apart_from_the_types_nobody_has_listed() {
    let dir = tempfile::tempdir().unwrap();
    for rel in [
        "src/a.ts",
        "lib/App.DLL",
        "java/Main.class",
        "logo.png",
        "notes.zzz",
    ] {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "export const a = 1;\n").unwrap();
    }
    let extracted =
        super::files::read_local_repo_files(dir.path(), &super::scope::RepoScope::none()).unwrap();
    let read: Vec<&str> = extracted.files.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(read, ["src/a.ts"]);
    let split = split_unrecognized(&extracted.unrecognized);
    assert_eq!(split.binary, ["logo.png"]);
    assert_eq!(split.compiled, ["java/Main.class", "lib/App.DLL"]);
    assert_eq!(split.unrecognized, ["notes.zzz"]);
}

/// The list is exactly the types the review named, and none is read, listed, pruned as noise or
/// in the binary group: the group is consulted only for a file the walk would otherwise call not
/// recognized.
#[test]
fn no_compiled_type_is_admitted_listed_noise_or_binary() {
    assert_eq!(COMPILED_TYPES, COMPILED_TYPES_NAMED);
    for entry in COMPILED_TYPES {
        let ext = entry.strip_prefix('.').expect("an extension with a dot");
        let path = format!("lib/sample.{ext}");
        assert!(is_compiled_type(&path), "{path}");
        assert!(!is_binary_type(&path), "{path} is in the binary group");
        assert!(!is_admissible_text(&path), "{path} is admitted");
        assert!(!is_not_inspected_type(&path), "{path} is a listed type");
        assert!(!is_noise_path(&path, &[]), "{path} is noise");
    }
    assert!(!is_compiled_type("LICENSE"));
    assert!(!is_compiled_type("dll"));
}
