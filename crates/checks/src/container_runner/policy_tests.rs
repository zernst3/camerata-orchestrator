//! The run policy for check runners and the container tool readiness row, both pure.

use super::*;
use std::time::Duration;

fn answered(success: bool, output: &str) -> ProbeAnswer {
    ProbeAnswer::Exited {
        success,
        output: output.to_string(),
    }
}

fn ready() -> ContainerToolReadiness {
    container_tool_ready(
        "docker",
        &ContainerToolProbe {
            version: answered(true, "Docker version 27.3.1, build ce12230\n"),
            engine: Some(answered(true, "27.3.1\n")),
        },
    )
}

fn missing() -> ContainerToolReadiness {
    container_tool_ready(
        "docker",
        &ContainerToolProbe {
            version: ProbeAnswer::CouldNotStart,
            engine: None,
        },
    )
}

// ---- a client policy never selects the host runner ----

#[test]
fn a_client_run_never_gets_the_host_runner() {
    for requested in [
        None,
        Some(CheckRunnerKind::Host),
        Some(CheckRunnerKind::Container),
    ] {
        for tool in [ready(), missing()] {
            let chosen = select_check_runner(Engagement::Client, requested, &tool);
            assert_ne!(
                chosen,
                Ok(CheckRunnerKind::Host),
                "requested {requested:?} with {tool:?}"
            );
        }
    }
}

#[test]
fn a_client_run_asking_for_the_host_is_refused_with_the_plain_sentence() {
    let refusal =
        select_check_runner(Engagement::Client, Some(CheckRunnerKind::Host), &ready()).unwrap_err();
    assert_eq!(refusal, RunnerRefusal::HostOnClient);
    assert_eq!(refusal.sentence(), "Client tests run only in a container.");
}

#[test]
fn an_unknown_engagement_is_treated_as_a_client() {
    assert_eq!(
        select_check_runner(Engagement::Unknown, Some(CheckRunnerKind::Host), &ready()),
        Err(RunnerRefusal::HostOnClient)
    );
    assert_eq!(
        select_check_runner(Engagement::Unknown, None, &ready()),
        Ok(CheckRunnerKind::Container)
    );
}

#[test]
fn a_client_run_gets_the_container_when_the_tool_is_ready() {
    assert_eq!(
        select_check_runner(Engagement::Client, None, &ready()),
        Ok(CheckRunnerKind::Container)
    );
}

#[test]
fn a_client_run_with_no_container_tool_is_refused_not_moved_to_the_host() {
    let refusal = select_check_runner(Engagement::Client, None, &missing()).unwrap_err();
    match &refusal {
        RunnerRefusal::ContainerNotReady(reason) => {
            assert!(reason.contains("No container tool found"), "{reason}")
        }
        other => panic!("expected ContainerNotReady, got {other:?}"),
    }
    assert!(refusal
        .sentence()
        .contains("install OrbStack, Colima or Docker Desktop"));
}

#[test]
fn an_internal_run_keeps_the_host_runner_by_default() {
    assert_eq!(
        select_check_runner(Engagement::Internal, None, &missing()),
        Ok(CheckRunnerKind::Host)
    );
    assert_eq!(
        select_check_runner(
            Engagement::Internal,
            Some(CheckRunnerKind::Container),
            &ready()
        ),
        Ok(CheckRunnerKind::Container)
    );
    assert!(matches!(
        select_check_runner(
            Engagement::Internal,
            Some(CheckRunnerKind::Container),
            &missing()
        ),
        Err(RunnerRefusal::ContainerNotReady(_))
    ));
}

// ---- container_tool_ready: the Readiness row, decided before any model call ----

#[test]
fn a_found_and_running_tool_is_ready_with_its_name_and_version() {
    match ready() {
        ContainerToolReadiness::Found {
            command,
            version,
            engine_version,
        } => {
            assert_eq!(command, "docker");
            assert_eq!(version, "Docker version 27.3.1, build ce12230");
            assert_eq!(engine_version, "27.3.1");
        }
        other => panic!("expected Found, got {other:?}"),
    }
    assert!(ready().is_ready());
}

#[test]
fn a_missing_tool_is_blocked_with_the_install_sentence() {
    let tool = missing();
    assert!(!tool.is_ready());
    assert_eq!(
        tool.blocked_reason(),
        Some(
            "No container tool found: install OrbStack, Colima or Docker Desktop, or set the \
             container command in Settings."
        )
    );
}

#[test]
fn an_installed_tool_whose_engine_is_stopped_is_blocked() {
    let tool = container_tool_ready(
        "podman",
        &ContainerToolProbe {
            version: answered(true, "podman version 5.2.0"),
            engine: Some(answered(false, "Cannot connect to Podman")),
        },
    );
    let reason = tool.blocked_reason().unwrap();
    assert!(
        reason.contains("`podman` is installed but its engine is not running"),
        "{reason}"
    );
}

#[test]
fn an_unchecked_engine_is_not_ready() {
    let tool = container_tool_ready(
        "docker",
        &ContainerToolProbe {
            version: answered(true, "Docker version 27.3.1"),
            engine: None,
        },
    );
    assert!(!tool.is_ready(), "{tool:?}");
}

#[test]
fn a_tool_that_does_not_answer_is_blocked_never_ready() {
    let tool = container_tool_ready(
        "nerdctl",
        &ContainerToolProbe {
            version: ProbeAnswer::NoAnswer {
                after: Duration::from_secs(60),
            },
            engine: None,
        },
    );
    let reason = tool.blocked_reason().unwrap();
    assert!(
        reason.contains("`nerdctl` did not answer within 60 s"),
        "{reason}"
    );
    let engine_hung = container_tool_ready(
        "docker",
        &ContainerToolProbe {
            version: answered(true, "Docker version 27.3.1"),
            engine: Some(ProbeAnswer::NoAnswer {
                after: Duration::from_secs(60),
            }),
        },
    );
    assert!(!engine_hung.is_ready());
}

#[test]
fn a_failing_version_command_is_blocked_with_its_first_line() {
    let tool = container_tool_ready(
        "docker",
        &ContainerToolProbe {
            version: answered(false, "\nexec format error\nmore"),
            engine: None,
        },
    );
    let reason = tool.blocked_reason().unwrap();
    assert!(reason.contains("exec format error"), "{reason}");
    assert!(!reason.contains("more"), "{reason}");
}

#[test]
fn an_empty_container_command_is_blocked() {
    let tool = container_tool_ready(
        " ",
        &ContainerToolProbe {
            version: answered(true, "x"),
            engine: Some(answered(true, "27.3.1")),
        },
    );
    assert_eq!(
        tool.blocked_reason(),
        Some("The container command in Settings is empty.")
    );
}

// ---- round 3: only an engine's answer makes a tool ready ----

#[test]
fn a_command_that_exits_zero_without_a_version_is_not_an_engine() {
    // `true` prints nothing; `echo` prints its own arguments. Neither is an engine.
    for output in [
        "",
        "\n",
        "info --format {{.ServerVersion}}\n",
        "ok",
        "Server: ...",
    ] {
        let tool = container_tool_ready(
            "echo",
            &ContainerToolProbe {
                version: answered(true, "--version"),
                engine: Some(answered(true, output)),
            },
        );
        let reason = tool
            .blocked_reason()
            .unwrap_or_else(|| panic!("{output:?} must not be ready: {tool:?}"));
        assert!(reason.contains("not a container engine"), "{reason}");
    }
}

#[test]
fn the_engine_version_is_read_from_the_first_line_only_when_it_is_a_version() {
    assert_eq!(engine_version_of("27.3.1\n").as_deref(), Some("27.3.1"));
    assert_eq!(engine_version_of("\n v5.2.0 \n").as_deref(), Some("v5.2.0"));
    assert_eq!(
        engine_version_of("1.7.20-ce+rc1\nmore").as_deref(),
        Some("1.7.20-ce+rc1")
    );
    for not_a_version in [
        "",
        "27",
        "docker",
        "Server 27.3.1",
        "info --format 1.2",
        "<no value>",
    ] {
        assert_eq!(engine_version_of(not_a_version), None, "{not_a_version:?}");
    }
}

#[test]
fn a_stopped_engine_and_a_missing_one_read_as_such_in_the_engine_answer() {
    let stopped = engine_answer("docker", &answered(false, "Cannot connect")).unwrap_err();
    assert!(stopped.contains("its engine is not running"), "{stopped}");
    let gone = engine_answer("docker", &ProbeAnswer::CouldNotStart).unwrap_err();
    assert!(gone.contains("its engine is not running"), "{gone}");
    let hung = engine_answer(
        "docker",
        &ProbeAnswer::NoAnswer {
            after: Duration::from_secs(60),
        },
    )
    .unwrap_err();
    assert!(hung.contains("did not answer within 60 s"), "{hung}");
    assert_eq!(
        engine_answer("docker", &answered(true, "27.3.1")),
        Ok("27.3.1".to_string())
    );
}
