//! A call that waits for its child is quiet, a child whose end the code does not show is held, and
//! a time limit that ends only the waiting is a defect.

use super::*;

fn grades(path: &str, content: &str) -> Vec<ViolationGrade> {
    let files = vec![(path.to_string(), content.to_string())];
    ResourceLifecycleChecker
        .check(&RepoView {
            spec: "test/repo",
            files: &files,
            highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
        })
        .into_iter()
        .map(|v| v.grade)
        .collect()
}

#[test]
fn a_call_that_waits_for_its_child_is_quiet() {
    for body in [
        "let out = Command::new(\"git\").arg(\"status\").output().await?;",
        "let mut cmd = Command::new(\"git\");\n    let s = cmd.status().await;",
        "let ok = Command::new(\"git\").status().await.is_ok();",
    ] {
        let code = format!("async fn run() {{\n    {body}\n}}\n");
        assert!(grades("src/git.rs", &code).is_empty(), "{body}");
    }
}

#[test]
fn the_blocking_command_is_quiet() {
    let code = "use std::process::{Command, Stdio};\nfn run() {\n    let _ = Command::new(\"ls\").output();\n}\n";
    assert!(grades("src/ls.rs", code).is_empty());
}

#[test]
fn code_that_ends_with_its_work_is_quiet() {
    let code = "async fn run() {\n    let _ = Command::new(\"ls\").spawn();\n}\n";
    for path in [
        "build.rs",
        "crates/a/build.rs",
        "tests/cli.rs",
        "examples/demo.rs",
        "scripts/seed.rs",
    ] {
        assert!(grades(path, code).is_empty(), "{path}");
    }
    let inline = format!("#[cfg(test)]\nmod tests {{\n{code}}}\n");
    assert!(grades("src/a.rs", &inline).is_empty());
}

#[test]
fn a_child_whose_end_the_code_does_not_show_is_held() {
    for body in [
        "let child = Command::new(\"worker\").spawn()?;",
        "let work = Command::new(\"worker\").output();\n    run_all(work).await;",
    ] {
        let code = format!("async fn run() {{\n    {body}\n}}\n");
        assert_eq!(
            grades("src/a.rs", &code),
            [ViolationGrade::Review],
            "{body}"
        );
    }
}

#[test]
fn a_time_limit_that_ends_only_the_waiting_is_a_defect() {
    for body in [
        "let r = timeout(LIMIT, Command::new(\"convert\").arg(f).output()).await;",
        "let r = tokio::time::timeout(LIMIT, async { Command::new(\"convert\").status().await }).await;",
        "let mut cmd = Command::new(\"convert\");\n    let r = tokio::time::timeout(LIMIT, cmd.output()).await;",
        "let r = timeout(LIMIT, Command::new(\"convert\").kill_on_drop(false).output()).await;",
    ] {
        let code = format!("use tokio::process::Command;\nasync fn run() {{\n    {body}\n}}\n");
        assert_eq!(grades("src/a.rs", &code), [ViolationGrade::Defect], "{body}");
    }
    let ended = "async fn run() {\n    let r = timeout(LIMIT, Command::new(\"convert\").kill_on_drop(true).output()).await;\n}\n";
    assert!(grades("src/a.rs", ended).is_empty());
}
