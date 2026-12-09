//! The output cap, and the real process seam over `sh` (no container needed).

use super::*;
use crate::container_runner::policy::{engine_version_of, INSTALL_SENTENCE};
#[cfg(unix)]
use std::path::Path;

#[test]
fn the_tail_buffer_keeps_the_last_bytes_and_says_it_cut() {
    let mut buf = TailBuffer::new(5);
    buf.push(b"abc");
    assert!(!buf.truncated());
    buf.push(b"defgh");
    assert!(buf.truncated());
    assert_eq!(buf.into_text(), "defgh");
}

#[test]
fn the_tail_buffer_takes_a_chunk_larger_than_the_cap() {
    let mut buf = TailBuffer::new(3);
    buf.push(b"0123456789");
    assert!(buf.truncated());
    assert_eq!(buf.into_text(), "789");
}

#[test]
fn a_cut_through_a_multibyte_character_stays_valid_text() {
    let mut buf = TailBuffer::new(4);
    buf.push("ab\u{00e9}\u{00e9}".as_bytes()); // a b é é = 6 bytes, cut to the last 4
    let text = buf.into_text();
    assert!(text.ends_with("\u{00e9}\u{00e9}"), "{text}");
}

#[test]
fn a_cut_inside_a_character_drops_its_leftover_bytes() {
    let mut buf = TailBuffer::new(3);
    buf.push("ab\u{00e9}\u{00e9}".as_bytes()); // the last 3 bytes: the tail of one é, then é
    assert_eq!(buf.into_text(), "\u{00e9}");
}

#[test]
fn one_empty_stream_adds_no_blank_line() {
    assert_eq!(combine(String::new(), false, "e".into(), false, 10).0, "e");
    assert_eq!(combine("o".into(), false, String::new(), false, 10).0, "o");
}

#[test]
fn output_exactly_at_the_cap_is_not_cut() {
    let (text, truncated) = combine("abcde".into(), false, String::new(), false, 5);
    assert_eq!(text, "abcde");
    assert!(!truncated);
}

#[test]
fn the_combined_cut_lands_on_a_character_boundary() {
    let (text, truncated) = combine(String::new(), false, "\u{00e9}\u{00e9}".into(), false, 3);
    assert!(truncated);
    assert_eq!(text, "\u{00e9}");
}

#[tokio::test]
async fn a_container_command_with_arguments_is_blocked_with_the_settings_sentence() {
    let settings = ContainerRunnerSettings {
        container_command: "docker --context other".to_string(),
        ..Default::default()
    };
    let ready = probe_container_tool(&settings).await;
    assert!(
        ready.blocked_reason().unwrap().contains("holds a space"),
        "{ready:?}"
    );
}

#[test]
fn combined_output_is_held_to_the_cap() {
    let (text, truncated) = combine("out".to_string(), false, "err".to_string(), false, 5);
    assert!(truncated);
    assert_eq!(text.len(), 5);
    assert!(text.ends_with("err"), "{text}");
    let (text, truncated) = combine("o".to_string(), false, "e".to_string(), false, 100);
    assert!(!truncated);
    assert_eq!(text, "o\ne");
}

#[test]
fn a_container_that_was_never_created_counts_as_removed() {
    assert!(names_no_such_container(
        "Error response from daemon: No such container: c1"
    ));
    assert!(names_no_such_container(
        "Error: no container with name or ID \"c1\" found: no such container"
    ));
    assert!(!names_no_such_container(
        "Cannot connect to the Docker daemon"
    ));
}

#[cfg(unix)]
#[tokio::test]
async fn removing_a_container_the_engine_never_created_is_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let tool = fake_tool(
        dir.path(),
        r#"echo "Error: No such container: $3" >&2; exit 1"#,
    );
    let gone = fake_tool_named(
        dir.path(),
        "fake-down",
        r#"echo "Cannot connect" >&2; exit 1"#,
    );
    let inv = |program: String| CliInvocation {
        program,
        args: vec![],
        env: path_only(),
        output_cap: 100,
        live: LiveTail::new(100),
    };
    assert_eq!(
        remove_with_retry(&inv(tool), "c1", Duration::from_millis(10)).await,
        Ok(())
    );
    assert_eq!(
        SystemContainerCli.remove(&inv(gone), "c1").await,
        Err("Cannot connect".to_string())
    );
}

#[cfg(unix)]
fn sh(script: &str, env: Vec<(OsString, OsString)>, cap: usize) -> CliInvocation {
    CliInvocation {
        program: "sh".to_string(),
        args: vec!["-c".to_string(), script.to_string()],
        env,
        output_cap: cap,
        live: LiveTail::new(cap),
    }
}

#[cfg(unix)]
fn path_only() -> Vec<(OsString, OsString)> {
    std::env::vars_os().filter(|(k, _)| k == "PATH").collect()
}

#[cfg(unix)]
#[tokio::test]
async fn the_real_seam_returns_the_exit_code_and_both_streams() {
    let out = SystemContainerCli
        .run(&sh(
            "echo to-out; echo to-err >&2; exit 3",
            path_only(),
            4096,
        ))
        .await
        .unwrap();
    assert_eq!(out.exit_code, Some(3));
    assert!(
        out.output.contains("to-out") && out.output.contains("to-err"),
        "{}",
        out.output
    );
    assert!(!out.truncated);
}

#[cfg(unix)]
#[tokio::test]
async fn the_real_seam_starts_the_command_with_only_the_given_environment() {
    // The test process has CARGO_* variables; the child must see none of them.
    assert!(std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("CARGO")));
    let out = SystemContainerCli
        .run(&sh("env", path_only(), 64 * 1024))
        .await
        .unwrap();
    assert_eq!(out.exit_code, Some(0));
    assert!(!out.output.contains("CARGO"), "{}", out.output);
    assert!(out.output.contains("PATH="), "{}", out.output);
}

#[cfg(unix)]
#[tokio::test]
async fn the_real_seam_caps_a_flood_of_output() {
    let out = SystemContainerCli
        .run(&sh(
            "i=0; while [ $i -lt 2000 ]; do echo line-$i; i=$((i+1)); done",
            path_only(),
            100,
        ))
        .await
        .unwrap();
    assert!(out.truncated);
    assert!(out.output.len() <= 100, "{}", out.output.len());
    assert!(out.output.contains("line-1999"), "{}", out.output);
}

#[cfg(unix)]
#[tokio::test]
async fn the_real_seam_reports_a_program_that_cannot_start() {
    let inv = CliInvocation {
        program: "camerata-no-such-container-tool".to_string(),
        args: vec![],
        env: path_only(),
        output_cap: 100,
        live: LiveTail::new(100),
    };
    assert!(SystemContainerCli.run(&inv).await.is_err());
    assert!(SystemContainerCli.remove(&inv, "x").await.is_err());
}

#[cfg(unix)]
fn fake_tool(dir: &Path, script: &str) -> String {
    fake_tool_named(dir, "fake-docker", script)
}

#[cfg(unix)]
fn fake_tool_named(dir: &Path, name: &str, script: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

#[cfg(unix)]
#[tokio::test]
async fn the_probe_finds_a_running_tool() {
    let dir = tempfile::tempdir().unwrap();
    let tool = fake_tool(
        dir.path(),
        r#"case "$1" in --version) echo "Docker version 27.3.1, build x";; info) echo 27.3.1;; esac"#,
    );
    let settings = ContainerRunnerSettings {
        container_command: tool.clone(),
        ..Default::default()
    };
    let ready = probe_container_tool(&settings).await;
    assert_eq!(
        ready,
        ContainerToolReadiness::Found {
            command: tool,
            version: "Docker version 27.3.1, build x".to_string(),
            engine_version: "27.3.1".to_string(),
        }
    );
}

#[cfg(unix)]
#[tokio::test]
async fn the_probe_blocks_a_tool_whose_engine_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let tool = fake_tool(
        dir.path(),
        r#"case "$1" in --version) echo "podman version 5";; info) echo down >&2; exit 125;; esac"#,
    );
    let settings = ContainerRunnerSettings {
        container_command: tool,
        ..Default::default()
    };
    let ready = probe_container_tool(&settings).await;
    assert!(
        ready
            .blocked_reason()
            .unwrap()
            .contains("engine is not running"),
        "{ready:?}"
    );
}

#[tokio::test]
async fn the_probe_blocks_a_missing_tool_with_the_install_sentence() {
    let settings = ContainerRunnerSettings {
        container_command: "camerata-no-such-container-tool".to_string(),
        ..Default::default()
    };
    let ready = probe_container_tool(&settings).await;
    assert_eq!(ready.blocked_reason(), Some(INSTALL_SENTENCE));
}

#[cfg(unix)]
#[tokio::test]
async fn a_container_created_late_is_removed_on_the_second_try() {
    // First answer: not there yet (the killed command line's create request was still in
    // flight). Second answer: removed.
    let dir = tempfile::tempdir().unwrap();
    let count = dir.path().join("count");
    let tool = fake_tool(
        dir.path(),
        &format!(
            r#"echo x >> {c}; if [ "$(wc -l < {c})" -lt 2 ]; then echo "Error: No such container: $3" >&2; exit 1; fi"#,
            c = count.display()
        ),
    );
    let inv = CliInvocation {
        program: tool,
        args: vec![],
        env: path_only(),
        output_cap: 100,
        live: LiveTail::new(100),
    };
    assert_eq!(
        remove_with_retry(&inv, "c1", Duration::from_millis(10)).await,
        Ok(())
    );
    assert_eq!(std::fs::read_to_string(&count).unwrap().lines().count(), 2);
}

#[cfg(unix)]
#[tokio::test]
async fn the_real_seam_fills_the_live_tail_while_the_command_runs() {
    let inv = sh(
        "echo first-line; echo to-err >&2; exec sleep 30",
        path_only(),
        4096,
    );
    let live = inv.live.clone();
    let run = SystemContainerCli.run(&inv);
    tokio::pin!(run);
    let seen = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            tokio::select! {
                _ = &mut run => panic!("the command must still be running"),
                _ = tokio::time::sleep(Duration::from_millis(10)) => {}
            }
            let text = live.text();
            if text.contains("first-line") && text.contains("to-err") {
                return text;
            }
        }
    })
    .await
    .expect("the live tail must fill before the command ends");
    assert!(seen.contains("first-line"), "{seen}");
}

#[test]
fn the_live_tail_keeps_the_last_bytes() {
    let live = LiveTail::new(5);
    live.push(b"abc");
    live.clone().push(b"defg");
    assert_eq!(live.text(), "cdefg");
}

// ---- round 3: a command that is not an engine is refused before any check ----

#[cfg(unix)]
#[tokio::test]
async fn echo_and_true_as_the_container_command_are_refused_by_the_real_probe() {
    for program in ["echo", "true"] {
        let settings = ContainerRunnerSettings {
            container_command: program.to_string(),
            ..Default::default()
        };
        let ready = probe_container_tool(&settings).await;
        let reason = ready
            .blocked_reason()
            .unwrap_or_else(|| panic!("`{program}` must not be ready: {ready:?}"));
        assert!(
            reason.contains("not a container engine"),
            "{program}: {reason}"
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn podman_answers_the_second_question_when_the_first_is_not_its_own() {
    // Podman has no `{{.ServerVersion}}` in `info`: the first question fails, `version` answers.
    let dir = tempfile::tempdir().unwrap();
    let tool = fake_tool(
        dir.path(),
        r#"case "$1" in --version) echo "podman version 5.2.0";; info) echo "can't evaluate field ServerVersion" >&2; exit 125;; version) echo 5.2.0;; esac"#,
    );
    let settings = ContainerRunnerSettings {
        container_command: tool.clone(),
        ..Default::default()
    };
    assert_eq!(
        probe_container_tool(&settings).await,
        ContainerToolReadiness::Found {
            command: tool,
            version: "podman version 5.2.0".to_string(),
            engine_version: "5.2.0".to_string(),
        }
    );
}

#[cfg(unix)]
#[tokio::test]
async fn the_engine_questions_pass_the_format_that_only_an_engine_answers() {
    let dir = tempfile::tempdir().unwrap();
    let seen = dir.path().join("seen");
    let tool = fake_tool(
        dir.path(),
        &format!(r#"echo "$@" >> {}; echo 27.3.1"#, seen.display()),
    );
    let answer = ask_engine(&SystemContainerCli, &tool, &path_only()).await;
    assert!(engine_version_of(match &answer {
        ProbeAnswer::Exited { output, .. } => output,
        other => panic!("{other:?}"),
    })
    .is_some());
    assert_eq!(
        std::fs::read_to_string(&seen).unwrap().trim(),
        "info --format {{.ServerVersion}}"
    );
}
