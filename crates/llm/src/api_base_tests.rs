//! The test rig's dead API address (#887): while a [`DeadApiGuard`] is held, an Anthropic API call
//! fails at once with a plain sentence naming the call, and nothing leaves the machine.

use super::*;
use crate::llm::{Backend, Llm, LlmRequest};

/// The host and port of `url`, scheme dropped.
fn authority(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split('/').next().unwrap_or(rest)
}

#[test]
#[serial_test::serial(dead_api, process_env)]
fn without_a_guard_every_url_is_on_the_production_host() {
    let _online = camerata_test_env::EnvGuard::remove("CAMERATA_OFFLINE");
    assert_eq!(
        anthropic_url("/v1/models"),
        format!("{ANTHROPIC_API_BASE}/v1/models")
    );
}

#[test]
#[serial_test::serial(dead_api, process_env)]
fn a_guard_points_every_url_at_a_local_address_until_it_is_dropped() {
    let _online = camerata_test_env::EnvGuard::remove("CAMERATA_OFFLINE");
    {
        let _dead = DeadApiGuard::set();
        let url = anthropic_url("/v1/messages/batches");
        assert!(
            authority(&url).starts_with("127.0.0.1:"),
            "a held guard must point the client at a local address, got {url}"
        );
        assert!(url.ends_with("/v1/messages/batches"), "{url}");
        // Two holders (two rigs in one process) share the address; the first drop keeps it.
        let second = DeadApiGuard::set();
        drop(second);
        assert!(authority(&anthropic_url("/x")).starts_with("127.0.0.1:"));
    }
    assert_eq!(
        anthropic_url("/v1/models"),
        format!("{ANTHROPIC_API_BASE}/v1/models"),
        "the last drop restores the production host"
    );
}

/// The whole point: a model call made while the guard is held (a refusal that regressed) fails in
/// well under a second, with a message naming the call, instead of waiting on the network.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(dead_api)]
async fn a_model_call_under_the_guard_fails_at_once_naming_the_call() {
    let _dead = DeadApiGuard::set();
    assert!(
        authority(&anthropic_url("/v1/messages")).starts_with("127.0.0.1:"),
        "the guard must point the client at a local address before any call is tried"
    );
    let llm = Llm::for_backend(Backend::Api, Some("sk-ant-test-value".to_string()));
    let started = std::time::Instant::now();
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        llm.complete(LlmRequest::new("hello").with_model("claude-sonnet-5-5")),
    )
    .await
    .expect("the call must fail at once, not wait on a dead connection");
    let elapsed = started.elapsed();
    let err = format!(
        "{:#}",
        outcome.expect_err("no model answers on the dead address")
    );
    assert!(err.contains("POST /v1/messages"), "names the call: {err}");
    assert!(err.contains("test rig"), "says why: {err}");
    assert!(
        elapsed < std::time::Duration::from_secs(2),
        "failed after {elapsed:?}: {err}"
    );
}

/// A Camerata binary a test starts runs offline (`camerata_test_env::offline_command`); in a test
/// build that alone points it at the dead address, with no guard in its own process.
#[test]
#[serial_test::serial(dead_api, process_env)]
fn a_test_build_started_offline_uses_the_dead_address() {
    let _offline = camerata_test_env::EnvGuard::set(camerata_test_env::OFFLINE_ENV, "1");
    let url = anthropic_url("/v1/messages");
    assert!(authority(&url).starts_with("127.0.0.1:"), "{url}");
}
