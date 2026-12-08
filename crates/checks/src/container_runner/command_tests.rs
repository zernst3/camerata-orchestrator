//! The `run` argument builder: no host environment ever, network only for install.

use super::*;
use std::ffi::OsString;
use std::path::PathBuf;

fn spec(phase: Phase) -> RunSpec<'static> {
    RunSpec {
        phase,
        image: "node:22-bookworm",
        command: "npm ci && npm test",
        copy_dir: Path::new("/tmp/camerata-container-check-1"),
        container_name: "camerata-check-1-install",
    }
}

fn args(phase: Phase) -> Vec<String> {
    run_args(&spec(phase), &ContainerRunnerSettings::default()).unwrap()
}

/// The value after `flag`, for a flag given as two arguments.
fn value_of<'a>(args: &'a [String], flag: &str) -> Vec<&'a str> {
    args.windows(2)
        .filter(|w| w[0] == flag)
        .map(|w| w[1].as_str())
        .collect()
}

#[test]
fn no_phase_ever_passes_host_environment() {
    for phase in Phase::ALL {
        let args = args(phase);
        assert_eq!(forbidden_arg(&args), None, "{phase:?}: {args:?}");
        for arg in &args {
            assert!(
                !(arg == "-e"
                    || arg.starts_with("--env")
                    || arg == "--privileged"
                    || arg.starts_with("--volumes-from")),
                "{phase:?} passes `{arg}`: {args:?}"
            );
        }
    }
}

#[test]
fn the_test_and_build_phases_have_no_network() {
    for phase in [Phase::Build, Phase::Test] {
        let args = args(phase);
        assert_eq!(value_of(&args, "--network"), vec!["none"], "{phase:?}");
        assert_eq!(value_of(&args, "--pull"), vec!["never"], "{phase:?}");
    }
}

#[test]
fn only_install_has_network() {
    let args = args(Phase::Install);
    assert_eq!(value_of(&args, "--network"), vec!["bridge"]);
    assert_eq!(value_of(&args, "--pull"), vec!["missing"]);
    let with_network: Vec<Phase> = Phase::ALL
        .into_iter()
        .filter(|p| p.network() == Network::Bridge)
        .collect();
    assert_eq!(with_network, vec![Phase::Install]);
}

#[test]
fn the_container_sees_only_the_copy_and_runs_the_command_in_a_shell() {
    let args = args(Phase::Test);
    assert_eq!(args[0], "run");
    assert!(args.contains(&"--rm".to_string()));
    assert_eq!(
        value_of(&args, "--mount"),
        vec!["type=bind,source=/tmp/camerata-container-check-1,target=/workspace"]
    );
    assert_eq!(value_of(&args, "--workdir"), vec!["/workspace"]);
    assert_eq!(value_of(&args, "--name"), vec!["camerata-check-1-install"]);
    assert_eq!(value_of(&args, "--entrypoint"), vec!["sh"]);
    // The image, then the shell arguments, close the list. The script first checks the copy is
    // visible, then runs the job's command on its own line.
    let n = args.len();
    assert_eq!(&args[n - 3..n - 1], &["node:22-bookworm", "-c"]);
    assert_eq!(args[n - 1], shell_script("npm ci && npm test"));
    assert!(
        args[n - 1].ends_with("\nnpm ci && npm test"),
        "{}",
        args[n - 1]
    );
    assert!(args[n - 1].contains(COPY_MARKER), "{}", args[n - 1]);
}

#[test]
fn the_memory_and_cpu_caps_come_from_settings() {
    let settings = ContainerRunnerSettings {
        memory_cap_mib: 2048,
        cpu_cap: 3,
        ..ContainerRunnerSettings::default()
    };
    let args = run_args(&spec(Phase::Test), &settings).unwrap();
    assert_eq!(value_of(&args, "--memory"), vec!["2048m"]);
    assert_eq!(value_of(&args, "--memory-swap"), vec!["2048m"]);
    assert_eq!(value_of(&args, "--cpus"), vec!["3"]);
    assert_eq!(value_of(&args, "--security-opt"), vec!["no-new-privileges"]);
}

#[test]
fn a_copy_path_the_mount_cannot_carry_is_refused() {
    for bad in ["/tmp/a,b", "/tmp/a:b", "relative/dir"] {
        let mut s = spec(Phase::Test);
        let path = PathBuf::from(bad);
        s.copy_dir = &path;
        let err = run_args(&s, &ContainerRunnerSettings::default()).unwrap_err();
        assert!(err.contains("Could not run"), "{bad}: {err}");
    }
}

#[test]
fn an_empty_image_or_command_is_refused() {
    let mut s = spec(Phase::Test);
    s.image = " ";
    assert!(run_args(&s, &ContainerRunnerSettings::default()).is_err());
    let mut s = spec(Phase::Test);
    s.command = "";
    assert!(run_args(&s, &ContainerRunnerSettings::default()).is_err());
}

#[test]
fn an_image_that_looks_like_a_flag_is_refused() {
    let mut s = spec(Phase::Test);
    s.image = "--privileged";
    assert!(run_args(&s, &ContainerRunnerSettings::default()).is_err());
}

#[test]
fn the_guard_catches_every_way_of_passing_environment() {
    for bad in [
        "-e",
        "-eSECRET=1",
        "--env",
        "--env=A=1",
        "--env-file",
        "--env-file=/home/example/.env",
        "--env-host",
        "--env-merge=A=1",
        "--privileged",
        "--network=host",
        "--volumes-from",
    ] {
        let args = vec!["run".to_string(), bad.to_string(), "img".to_string()];
        assert_eq!(forbidden_arg(&args), Some(bad), "{bad}");
    }
    let host_net = vec![
        "run".to_string(),
        "--network".to_string(),
        "host".to_string(),
    ];
    assert_eq!(forbidden_arg(&host_net), Some("host"));
    let short_net = vec!["run".to_string(), "--net".to_string(), "host".to_string()];
    assert_eq!(forbidden_arg(&short_net), Some("host"));
}

#[test]
fn the_guard_reads_only_the_options_before_the_image() {
    // `-e` after the image is the client's own shell command, not a container option.
    let args = args(Phase::Test);
    let mut with_shell_e = args.clone();
    with_shell_e.push("-e".to_string());
    assert_eq!(forbidden_arg(&with_shell_e), None);
}

#[test]
fn the_cli_gets_only_the_variables_it_needs_to_reach_its_engine() {
    let host: Vec<(OsString, OsString)> = [
        ("PATH", "/usr/bin"),
        ("HOME", "/home/example"),
        ("DOCKER_HOST", "unix:///var/run/docker.sock"),
        ("DOCKER_CONTEXT", "orbstack"),
        ("ANTHROPIC_API_KEY", "not-for-the-container"),
        ("GITHUB_TOKEN", "not-for-the-container"),
        ("AWS_SECRET_ACCESS_KEY", "not-for-the-container"),
        ("CAMERATA_FEATURE_X", "1"),
    ]
    .into_iter()
    .map(|(k, v)| (OsString::from(k), OsString::from(v)))
    .collect();
    let kept: Vec<String> = cli_env(host)
        .into_iter()
        .map(|(k, _)| k.to_string_lossy().into_owned())
        .collect();
    assert_eq!(kept, vec!["PATH", "HOME", "DOCKER_HOST", "DOCKER_CONTEXT"]);
}

#[test]
fn each_phase_has_its_own_timeout_and_rule() {
    let settings = ContainerRunnerSettings {
        install_timeout: std::time::Duration::from_secs(7),
        test_timeout: std::time::Duration::from_secs(9),
        ..ContainerRunnerSettings::default()
    };
    assert_eq!(Phase::Install.timeout(&settings).as_secs(), 7);
    assert_eq!(Phase::Build.timeout(&settings).as_secs(), 9);
    assert_eq!(Phase::Test.timeout(&settings).as_secs(), 9);
    assert_eq!(Phase::Install.rule().0, "LAYER2-CONTAINER-INSTALL-1");
    assert_eq!(Phase::Build.rule().0, "LAYER2-CONTAINER-BUILD-1");
    assert_eq!(Phase::Test.rule().0, "LAYER2-CONTAINER-TEST-1");
}
