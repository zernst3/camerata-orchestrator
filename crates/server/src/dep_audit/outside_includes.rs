//! The include lines of `requirements.txt` files, made safe for osv-scanner.
//!
//! A requirements file can include another one (`-r ../base.txt`), and osv-scanner opens what the
//! line names. The private copy it runs on holds no link, so such a line is the one way left to a
//! file of this machine that is not the client's. So osv-scanner never sees a path the client
//! wrote: before it starts, every line of the private copy that could be, or could be the start
//! of, an include is written again. It becomes `-r` and a plain relative path worked out here,
//! which climbs no higher than the repository's folder, or it becomes an empty line. The lines
//! stay, so line numbers do not move, and the checkout is never touched.
//!
//! Whether a line could start an include does not depend on how lines are joined or comments are
//! cut: an include starts with a minus and an `r`, and whatever is joined, its first character is
//! the first character of one of the lines of the file.

use std::collections::BTreeSet;
use std::path::Path;

/// The phrase every note about a line left out carries. The dependency audit's readers key off
/// it as they do for a file that could not be copied: the run happened, and it is not clean.
pub(super) const OUTSIDE_PHRASE: &str =
    "names a file outside the repository or by a path that is not plain, which is not read";

/// How the sentence opens. It does not name its repository, so a package of several adds it.
pub(super) const OPENING: &str = "A requirements file names a file outside";

/// The options that read another file, the longer spelling first. osv-scanner follows the first
/// two; a constraint file lists no package of its own, so its line is only looked at.
const INCLUDE_OPTIONS: &[(&str, bool)] = &[
    ("--requirement", true),
    ("-r", true),
    ("--constraint", false),
    ("-c", false),
];

/// A line without what may stand before its first character for any reader of the file.
fn content(line: &str) -> &str {
    line.trim_start_matches(|c: char| {
        c.is_whitespace() || c.is_control() || matches!(c, '\\' | '\u{feff}' | '"' | '\'')
    })
}

/// True when `line` is, or could be the start of, a line osv-scanner reads as an include: a minus
/// followed by an `r`, or by nothing more on this line.
fn may_start_an_include(line: &str) -> bool {
    content(line)
        .strip_prefix('-')
        .is_some_and(|rest| match rest.chars().next() {
            None => true,
            Some(c) => c == 'r' || c == '\\' || c.is_control(),
        })
}

/// The file an include line names and whether osv-scanner is to follow it, or `None` for any
/// other line.
fn included(line: &str) -> Option<(&str, bool)> {
    let line = content(line);
    let (rest, followed) = INCLUDE_OPTIONS
        .iter()
        .find_map(|(option, followed)| Some((line.strip_prefix(option)?, *followed)))?;
    let named = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=');
    // A comment starts at a `#` after a space, for pip and for osv-scanner.
    let end = named
        .char_indices()
        .find(|(at, c)| *c == '#' && named[..*at].ends_with(char::is_whitespace))
        .map_or(named.len(), |(at, _)| at);
    let named = named[..end].trim_end();
    let unquoted = ['"', '\'']
        .iter()
        .find_map(|q| named.strip_prefix(*q)?.strip_suffix(*q));
    Some((unquoted.unwrap_or(named), followed))
}

/// `named`, seen from the folder of the repo-relative file `from`, as a repo-relative path. `None`
/// when it leaves the repository, or when a character in it could make another reader see
/// another path. An absolute path is one inside the folder to osv-scanner but not to pip, so it
/// counts as leaving.
fn inside(from: &str, named: &str) -> Option<String> {
    let odd = |c: char| {
        c.is_control()
            || (c.is_whitespace() && c != ' ')
            || matches!(
                c,
                '\\' | '#' | '"' | '\'' | '$' | ':' | ';' | '\u{feff}' | '\u{fffd}'
            )
    };
    if named.trim() != named || named.starts_with(['/', '~', '-']) || named.contains(odd) {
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
    let path = at.join("/");
    (!path.is_empty() && path.trim() == path).then_some(path)
}

/// The way from the folder of `from` to `to`, both repo-relative: as few steps up as it takes,
/// then down. It never climbs higher than the repository's folder.
fn way(from: &str, to: &str) -> String {
    let mut folder: Vec<&str> = from.split('/').collect();
    folder.pop();
    let to: Vec<&str> = to.split('/').collect();
    let shared = folder.iter().zip(&to).take_while(|(a, b)| a == b).count();
    // The last part of `to` is the file itself, never a folder both share.
    let shared = shared.min(to.len() - 1);
    let mut parts = vec![".."; folder.len() - shared];
    parts.extend(&to[shared..]);
    parts.join("/")
}

/// What the include lines of one file become.
struct Rewritten {
    text: String,
    /// A line named a file that is not read.
    left_out: bool,
    /// The files the kept lines include, repo-relative.
    included: Vec<String>,
}

/// `text` with every include written again (see the module text). `from` is the file's
/// repo-relative path.
fn rewrite(from: &str, text: &str) -> Rewritten {
    let mut out = String::with_capacity(text.len());
    let mut included_files = Vec::new();
    let mut left_out = false;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let ending = |line: &str| {
        let kept = line.trim_end_matches(['\r', '\n']).len();
        line[kept..].to_string()
    };
    let mut at = 0;
    while at < lines.len() {
        let first = at;
        let line = lines[first].trim_end_matches(['\r', '\n']);
        at += 1;
        if included(line).is_none() && !may_start_an_include(line) {
            out.push_str(lines[first]);
            continue;
        }
        // A backslash at the end carries the line on, so the option and its file can be apart.
        let mut joined = line.to_string();
        while at < lines.len() && joined.ends_with('\\') {
            joined.pop();
            let next = lines[at].trim_end_matches(['\r', '\n']);
            // The rest of the include can itself be the start of one.
            if may_start_an_include(next) {
                break;
            }
            joined.push_str(next);
            at += 1;
        }
        let kept = match included(&joined) {
            // Neither pip nor osv-scanner reads a file for a line of this kind.
            None => None,
            Some((named, followed)) => match inside(from, named) {
                Some(path) if followed => {
                    let way = way(from, &path);
                    included_files.push(path);
                    Some(format!("-r {way}"))
                }
                Some(_) if !may_start_an_include(line) => {
                    lines[first..at].iter().for_each(|l| out.push_str(l));
                    continue;
                }
                Some(_) => None,
                None => {
                    left_out = true;
                    None
                }
            },
        };
        out.push_str(&kept.unwrap_or_default());
        lines[first..at]
            .iter()
            .for_each(|l| out.push_str(&ending(l)));
    }
    Rewritten {
        text: out,
        left_out,
        included: included_files,
    }
}

/// Write again every include line in the private copy at `mirror`, starting from the files of
/// `given` that osv-scanner reads as requirements and going on to every file they include, so
/// osv-scanner opens no file whose lines were not looked at. The repo-relative files with a line
/// that was left out, sorted.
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
    let mut left_out: BTreeSet<String> = BTreeSet::new();
    while let Some(rel) = next.pop() {
        if !seen.insert(rel.clone()) || !crate::scan_mirror::is_regular_file_inside(mirror, &rel) {
            continue;
        }
        let path = mirror.join(&rel);
        let bytes = std::fs::read(&path)?;
        let text = String::from_utf8_lossy(&bytes);
        let made = rewrite(&rel, &text);
        if made.text != text {
            std::fs::write(&path, made.text)?;
        }
        if made.left_out {
            left_out.insert(rel);
        }
        next.extend(made.included);
    }
    Ok(left_out.into_iter().collect())
}

/// What stands before the list of files in [`sentence`].
pub(crate) const OUTSIDE_LIST_LEAD: &str = "so the packages listed there were not checked: ";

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
        "A requirements file {OUTSIDE_PHRASE}, {OUTSIDE_LIST_LEAD}{list}."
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

    /// osv-scanner's own reading of a requirements file (v1.9.2, `ParseRequirementsTxt`), as far
    /// as it opens other files: a line goes on after an odd number of backslashes, a comment is
    /// cut at `(^|\s+)#.*$`, `-r ` is the one option followed, the whole rest is the path and the
    /// path is cleaned as text. The paths it opens, relative to the repository's folder.
    fn opened_by_osv_scanner(from: &str, text: &str) -> Vec<String> {
        static COMMENT: std::sync::LazyLock<regex::Regex> =
            std::sync::LazyLock::new(|| regex::Regex::new(r"(^|\s+)#.*$").unwrap());
        let mut opened = Vec::new();
        let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
        while let Some(line) = lines.next() {
            let mut line = line.to_string();
            while (line.len() - line.trim_end_matches('\\').len()) % 2 == 1 {
                line.pop();
                match lines.next() {
                    Some(more) => line.push_str(more),
                    None => break,
                }
            }
            let line = COMMENT.replace(&line, "").trim().to_string();
            let Some(named) = line.strip_prefix("-r ") else {
                continue;
            };
            let mut at: Vec<&str> = from.split('/').collect();
            at.pop();
            for part in named.split('/') {
                match part {
                    "" | "." => {}
                    ".." if at.last().is_some_and(|l| *l != "..") => {
                        at.pop();
                    }
                    part => at.push(part),
                }
            }
            opened.push(at.join("/"));
        }
        opened
    }

    /// Each of these made osv-scanner open the file beside the repository. The model above has to
    /// say so for the line as it was written, so it cannot pass by seeing no include at all.
    #[test]
    fn no_way_of_writing_an_include_leads_osv_scanner_outside() {
        for text in [
            "-r x y/../../outside.txt\n",
            "-r sub\\\n/../../outside.txt\n",
            "flask==3.0.0 \\\\\n-r ../outside.txt\n",
            "-r sub#/../../outside.txt\n",
            "-r a\"/../../outside.txt\n",
            "-\\\nr ../outside.txt\n",
            "\\\n-r ../outside.txt\n",
            "\u{a0}-r ../outside.txt\n",
            "-r a.txt \\\n-r ../outside.txt\n",
            "-r a.txt\\\n/../../outside.txt",
        ] {
            let before = opened_by_osv_scanner("requirements.txt", text);
            assert!(
                before.iter().any(|p| p.starts_with("..")) || text.contains("a.txt \\"),
                "the case shows nothing: {text:?} {before:?}"
            );
            let mirror = tempfile::tempdir().unwrap();
            write(mirror.path(), "requirements.txt", text);
            blank_in(mirror.path(), &all(&["requirements.txt"])).unwrap();
            let after = read(mirror.path(), "requirements.txt");
            let opened = opened_by_osv_scanner("requirements.txt", &after);
            assert!(
                opened.iter().all(|p| !p.starts_with("..")),
                "{text:?} became {after:?}, which opens {opened:?}"
            );
            assert_eq!(text.matches('\n').count(), after.matches('\n').count());
        }
    }

    #[test]
    fn a_file_with_a_space_in_its_name_is_followed_and_its_own_includes_are_checked() {
        let mirror = tempfile::tempdir().unwrap();
        write(mirror.path(), "requirements.txt", "-r my list.txt\n");
        write(
            mirror.path(),
            "my list.txt",
            "flask==3.0.0\n-r ../outside.txt\n",
        );
        let named = blank_in(mirror.path(), &all(&["requirements.txt"])).unwrap();
        assert_eq!(named, ["my list.txt"]);
        assert_eq!(read(mirror.path(), "requirements.txt"), "-r my list.txt\n");
        assert_eq!(read(mirror.path(), "my list.txt"), "flask==3.0.0\n\n");
    }

    /// Every text of up to four pieces out of the characters that matter: whatever the line says,
    /// osv-scanner opens nothing outside and nothing whose own lines were not looked at.
    #[test]
    fn no_combination_of_pieces_leads_osv_scanner_outside() {
        const PIECES: &[&str] = &[
            "-", "r", " ", "\\", "\n", "\r", "#", "\"", "../", "/", "x", "-r ",
        ];
        let mut texts = vec![String::new()];
        let (mut looked_at, mut led_outside) = (0_usize, 0_usize);
        for _ in 0..4 {
            texts = texts
                .iter()
                .flat_map(|t| PIECES.iter().map(move |p| format!("{t}{p}")))
                .collect();
            for start in ["", "-r ", "-r x", "  -", "flask==3.0.0 \\"] {
                for text in &texts {
                    let text = format!("{start}{text}../o");
                    let from = "app/requirements.txt";
                    let outside = |p: &String| p == ".." || p.starts_with("../");
                    looked_at += 1;
                    if opened_by_osv_scanner(from, &text).iter().any(outside) {
                        led_outside += 1;
                    }
                    let made = rewrite(from, &text);
                    for path in opened_by_osv_scanner(from, &made.text) {
                        assert!(
                            !outside(&path) && made.included.contains(&path),
                            "{text:?} became {:?}, which opens {path}",
                            made.text
                        );
                    }
                }
            }
        }
        assert!(looked_at > 100_000 && led_outside > 100, "{led_outside}");
    }

    /// A real size: thousands of files and lines, looked at once each.
    #[test]
    fn thousands_of_includes_are_looked_at_in_one_pass() {
        let mirror = tempfile::tempdir().unwrap();
        let files: Vec<String> = (0..2_000)
            .map(|n| format!("svc{n}/requirements.txt"))
            .collect();
        for (n, file) in files.iter().enumerate() {
            let next = (n + 1) % files.len();
            write(
                mirror.path(),
                file,
                &format!("flask==3.0.0\n-r ../svc{next}/requirements.txt\n-r ../../o.txt\n"),
            );
        }
        let named = blank_in(mirror.path(), &files).unwrap();
        assert_eq!(named.len(), files.len());
        assert_eq!(
            read(mirror.path(), "svc7/requirements.txt"),
            "flask==3.0.0\n-r ../svc8/requirements.txt\n\n"
        );
        assert!(sentence(&named).unwrap().ends_with("and 1990 more."));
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
