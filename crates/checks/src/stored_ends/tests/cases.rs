//! Many ways to keep something in cookies or in the browser, in the text files of `cases`, each
//! with all that is counted. The results were judged one by one; they are no copy of what the code
//! happened to say. What is known to be wrong stands under "Wrong today", with what is true.

use super::{counted, uses};
use crate::ends_shared::{assert_apps, assert_rows};

/// `-` for nothing.
fn listed(files: &[(&str, &str)]) -> String {
    let all = uses(files);
    match all.is_empty() {
        true => "-".to_string(),
        false => all.join(", "),
    }
}

#[test]
fn the_browser_keeps_it() {
    assert_rows(include_str!("cases/browser.txt"), |code| {
        listed(&[("src/a.ts", code)])
    });
}

#[test]
fn a_cookie_keeps_it() {
    assert_rows(include_str!("cases/cookies.txt"), |code| {
        listed(&[("src/a.ts", code)])
    });
}

#[test]
fn a_cookie_in_python_keeps_it() {
    assert_rows(include_str!("cases/python.txt"), |code| {
        let code = code.replace(" / ", "\n").replace('␣', "    ");
        listed(&[("app/a.py", &code)])
    });
}

#[test]
fn packages_that_keep_keys_by_themselves() {
    assert_rows(include_str!("cases/packages.txt"), |row| {
        listed(&[row.split_once(": ").expect("`path: code`")])
    });
}

#[test]
fn files_that_are_looked_at() {
    assert_rows(include_str!("cases/files.txt"), |path| {
        let code = match (path.contains(".py"), path.ends_with(".html")) {
            (true, _) => "response.set_cookie(\"a\", \"1\")",
            (_, true) => "<script>localStorage.setItem(\"a\", \"1\");</script>",
            _ if path.ends_with(".vue") || path.ends_with(".svelte") => {
                "<script>\nlocalStorage.setItem(\"a\", \"1\");\n</script>"
            }
            _ => "localStorage.setItem(\"a\", \"1\");",
        };
        listed(&[(path, code)])
    });
}

#[test]
fn small_apps() {
    let text = include_str!("cases/apps.txt");
    let text = text.replace("<CR>\n", "\r\n");
    let text = text.replace("<LONG>", &"x".repeat(30_000));
    assert_apps(&text, |files| counted(files).lines().join("\n"));
}
