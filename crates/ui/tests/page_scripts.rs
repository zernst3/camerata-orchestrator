//! What the scripts the app runs in its page must not do.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `dioxus.recv()` of the liveview build looks for its message 50 ms after it is asked, in a loop
/// that does not end until there is one. A message that is later than that finds a page that is
/// frozen for good, and with it the click-through that waits for the page. What a script needs is
/// written into it.
#[test]
fn no_script_waits_for_a_message_from_the_app() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 100, "the sources are read: {}", files.len());
    let mut found = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("a source file");
        for (at, line) in text.lines().enumerate() {
            if line.contains("dioxus.recv(") && !line.trim_start().starts_with("//") {
                let name = file.strip_prefix(&src).expect("a file of src").display();
                found.push(format!("{name}:{}", at + 1));
            }
        }
    }
    assert_eq!(found, Vec::<String>::new());
}
