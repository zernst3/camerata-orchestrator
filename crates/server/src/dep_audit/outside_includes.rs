//! `requirements.txt` files that name another file outside the repository.
//!
//! A requirements file can include another one (`-r ../base.txt`), and osv-scanner opens what the
//! line names. The private copy it runs on holds no link, so such a line is the one way left to a
//! file of this machine that is not the client's. Before osv-scanner starts, every include that
//! leaves the repository is blanked in the private copy. The line stays, so line numbers do not
//! move, and the checkout is never touched.

use std::collections::BTreeSet;
use std::path::Path;

/// The phrase every note about a blanked include carries. The dependency audit's readers key off
/// it as they do for a file that could not be copied: the run happened, and it is not clean.
pub(super) const OUTSIDE_PHRASE: &str = "names a file outside the repository, which is not read";

/// How the sentence opens. It does not name its repository, so a package of several adds it.
pub(super) const OPENING: &str = "A requirements file names a file outside";

const INCLUDE_OPTIONS: &[&str] = &["--requirement", "--constraint", "-r", "-c"];

/// What an include line names, or `None` for any other line.
fn included(line: &str) -> Option<&str> {
    let line = line.trim_start();
    let rest = INCLUDE_OPTIONS.iter().find_map(|o| line.strip_prefix(o))?;
    let named = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    let named = named.trim_start_matches(['"', '\'']);
    let named = named
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '#'))
        .next()
        .unwrap_or_default();
    (!named.is_empty()).then_some(named)
}

/// `named`, seen from the folder of the repo-relative file `from`, as a repo-relative path, or
/// `None` when it leaves the repository. An absolute path is one inside the folder to osv-scanner
/// but not to pip, so it counts as leaving.
fn inside(from: &str, named: &str) -> Option<String> {
    let named = named.replace('\\', "/");
    if named.starts_with('/') || named.starts_with('~') || named.contains(":/") {
        return None;
    }
    let mut at: Vec<&str> = from.split('/').collect();
    at.pop();
    for part in named.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                at.pop()?;
            }
            name => at.push(name),
        }
    }
    Some(at.join("/"))
}

/// `text` with every include that leaves the repository blanked, whether one was, and the
/// included files that stay inside. `from` is the file's repo-relative path.
fn without_outside_includes(from: &str, text: &str) -> (String, bool, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut stay = Vec::new();
    let mut blanked = false;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut at = 0;
    while at < lines.len() {
        // A backslash at the end carries the line on, so the option and its file can be apart.
        let first = at;
        let mut joined = String::new();
        loop {
            let line = lines[at].trim_end_matches(['\r', '\n']);
            at += 1;
            match line.strip_suffix('\\') {
                Some(start) if at < lines.len() => {
                    joined.push_str(start);
                    joined.push(' ');
                }
                _ => {
                    joined.push_str(line);
                    break;
                }
            }
        }
        let outside = match included(&joined) {
            Some(named) => match inside(from, named) {
                Some(path) => {
                    stay.push(path);
                    false
                }
                None => true,
            },
            None => false,
        };
        blanked |= outside;
        for line in &lines[first..at] {
            if outside {
                out.push_str(if line.ends_with('\n') { "\n" } else { "" });
            } else {
                out.push_str(line);
            }
        }
    }
    (out, blanked, stay)
}

/// Blank every include that leaves the repository in the private copy at `mirror`, starting from
/// the files of `given` that osv-scanner reads as requirements and following the includes that
/// stay inside. The repo-relative files changed, sorted.
pub(super) fn blank_in(mirror: &Path, given: &[String]) -> std::io::Result<Vec<String>> {
    let mut next: Vec<String> = given
        .iter()
        .filter(|p| {
            let name = p.rsplit('/').next().unwrap_or(p).to_ascii_lowercase();
            name.contains("requirements") && name.ends_with(".txt")
        })
        .cloned()
        .collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut changed: BTreeSet<String> = BTreeSet::new();
    while let Some(rel) = next.pop() {
        if !seen.insert(rel.clone()) || !crate::scan_mirror::is_regular_file_inside(mirror, &rel) {
            continue;
        }
        let path = mirror.join(&rel);
        let bytes = std::fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        let (text, blanked, stay) = without_outside_includes(&rel, &text);
        if blanked {
            std::fs::write(&path, text)?;
            changed.insert(rel);
        }
        next.extend(stay);
    }
    Ok(changed.into_iter().collect())
}

/// The sentence that names the files with a blanked include; `None` when there is none.
pub(super) fn sentence(files: &[String]) -> Option<String> {
    const NAMED: usize = 10;
    if files.is_empty() {
        return None;
    }
    let mut list = files
        .iter()
        .take(NAMED)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if files.len() > NAMED {
        list.push_str(&format!(" and {} more", files.len() - NAMED));
    }
    Some(format!(
        "A requirements file {OUTSIDE_PHRASE}, so the packages listed there were not checked: \
         {list}."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(root: &Path, rel: &str) -> String {
        std::fs::read_to_string(root.join(rel)).unwrap()
    }

    fn all(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_string()).collect()
    }

    #[test]
    fn an_include_that_leaves_the_repository_is_blanked_and_the_lines_keep_their_place() {
        for line in [
            "-r ../../other/requirements.txt",
            "  -r ../secret.txt",
            "-r../secret.txt",
            "--requirement ../secret.txt",
            "--requirement=../secret.txt",
            "-c ../secret.txt",
            "--constraint \"../secret.txt\"",
            "-r ./sub/../../secret.txt",
            "-r ..\\secret.txt",
            "-r /etc/secret.txt",
            "-r ~/secret.txt",
            "-r file:///etc/secret.txt",
            "-r ../secret.txt # base",
        ] {
            let mirror = tempfile::tempdir().unwrap();
            write(
                mirror.path(),
                "requirements.txt",
                &format!("django==4.2.7\n{line}\nflask==3.0.0\n"),
            );
            let changed = blank_in(mirror.path(), &all(&["requirements.txt"])).unwrap();
            assert_eq!(changed, ["requirements.txt"], "{line}");
            assert_eq!(
                read(mirror.path(), "requirements.txt"),
                "django==4.2.7\n\nflask==3.0.0\n",
                "{line}"
            );
        }
    }

    #[test]
    fn an_include_split_over_two_lines_is_blanked_whole() {
        let mirror = tempfile::tempdir().unwrap();
        write(
            mirror.path(),
            "requirements.txt",
            "-r \\\n  ../secret.txt\nflask==3.0.0\n",
        );
        blank_in(mirror.path(), &all(&["requirements.txt"])).unwrap();
        assert_eq!(
            read(mirror.path(), "requirements.txt"),
            "\n\nflask==3.0.0\n"
        );
    }

    #[test]
    fn a_file_with_no_include_that_leaves_is_not_touched() {
        let mirror = tempfile::tempdir().unwrap();
        let text = "-r ../base.txt\r\n-r dev/more.txt\ndjango==4.2.7 \\\n    --hash=sha256:aa\n--no-binary :all:\n-e .\n";
        write(mirror.path(), "app/requirements.txt", text);
        write(mirror.path(), "base.txt", "flask==3.0.0\n");
        let changed = blank_in(mirror.path(), &all(&["app/requirements.txt"])).unwrap();
        assert!(changed.is_empty(), "{changed:?}");
        assert_eq!(read(mirror.path(), "app/requirements.txt"), text);
    }

    /// An included file may have any name, so it is reached through the line that names it.
    #[test]
    fn an_included_file_is_checked_too_and_a_circle_ends() {
        let mirror = tempfile::tempdir().unwrap();
        write(mirror.path(), "requirements.txt", "-r notes/list.md\n");
        write(
            mirror.path(),
            "notes/list.md",
            "-r ../requirements.txt\n-r ../../secret.txt\n",
        );
        let changed = blank_in(mirror.path(), &all(&["requirements.txt"])).unwrap();
        assert_eq!(changed, ["notes/list.md"]);
        assert_eq!(
            read(mirror.path(), "notes/list.md"),
            "-r ../requirements.txt\n\n"
        );
    }

    #[test]
    fn the_sentence_names_the_files_and_nothing_outside() {
        assert!(sentence(&[]).is_none());
        let text = sentence(&all(&["app/requirements.txt"])).unwrap();
        assert!(
            text.contains("app/requirements.txt")
                && text.contains(OUTSIDE_PHRASE)
                && text.starts_with(OPENING),
            "{text}"
        );
    }
}
