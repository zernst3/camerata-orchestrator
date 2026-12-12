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
#[serial_test::serial(process_env)]
fn without_a_guard_every_url_is_on_the_production_host() {
    let _online = camerata_test_env::EnvGuard::remove("CAMERATA_OFFLINE");
    assert_eq!(
        anthropic_url("/v1/models"),
        format!("{ANTHROPIC_API_BASE}/v1/models")
    );
}

#[test]
#[serial_test::serial(process_env)]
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

/// The whole point: a model call made while the guard is held (a refusal that regressed) fails at
/// once, with a message naming the call, instead of waiting on the network. "At once" is a count,
/// not a clock (#1021): the dead address refused exactly one request, so the call was answered on
/// its first attempt and never retried. The 60 s timeout only stops a hang.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_model_call_under_the_guard_fails_at_once_naming_the_call() {
    let _dead = DeadApiGuard::set();
    assert!(
        authority(&anthropic_url("/v1/messages")).starts_with("127.0.0.1:"),
        "the guard must point the client at a local address before any call is tried"
    );
    let llm = Llm::for_backend(Backend::Api, Some("sk-ant-test-value".to_string()));
    let before = refused_calls().len();
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        llm.complete(LlmRequest::new("hello").with_model("claude-sonnet-5-5")),
    )
    .await
    .expect("the call must fail at once, not wait on a dead connection");
    let refused = refused_since(before);
    let err = format!(
        "{:#}",
        outcome.expect_err("no model answers on the dead address")
    );
    assert_eq!(
        refused,
        vec!["Anthropic API POST /v1/messages".to_string()],
        "the dead address answered the one request, with no retry: {err}"
    );
    assert!(err.contains("POST /v1/messages"), "names the call: {err}");
    assert!(err.contains("test rig"), "says why: {err}");
}

/// A Camerata binary a test starts runs offline (`camerata_test_env::offline_command`); in a test
/// build that alone points it at the dead address, with no guard in its own process.
#[test]
#[serial_test::serial(process_env)]
fn a_test_build_started_offline_uses_the_dead_address() {
    let _offline = camerata_test_env::EnvGuard::set(camerata_test_env::OFFLINE_ENV, "1");
    let url = anthropic_url("/v1/messages");
    assert!(authority(&url).starts_with("127.0.0.1:"), "{url}");
}

/// What the dead address refused from `before` on (an index into [`refused_calls`]).
fn refused_since(before: usize) -> Vec<String> {
    refused_calls().into_iter().skip(before).collect()
}

/// #914: a made-up OpenRouter key's chat call goes to the dead address too. Without the guard
/// covering OpenRouter, this call tried the real host with the test key.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn a_made_up_openrouter_keys_call_fails_at_once_against_the_dead_address_and_is_counted() {
    use crate::llm::LlmPort;
    use crate::model_registry::{ModelRegistry, ProviderEndpointInfo};

    let _online = camerata_test_env::EnvGuard::remove("CAMERATA_OFFLINE");
    let _dead = DeadApiGuard::set();
    let model = "acme/example-model";
    // A provider that passes safe mode, so the request is built and sent: the only call made is
    // the chat call itself.
    let registry = ModelRegistry::new();
    registry.seed_provider_endpoints(
        model,
        vec![ProviderEndpointInfo {
            provider_slug: "acme-host".to_string(),
            provider_name: "Acme Host".to_string(),
            region: None,
            training: false,
            retains_prompts: false,
            price_in: 1.0,
            price_out: 1.0,
        }],
    );
    let completer = crate::llm::OpenRouterCompleter::for_agent(
        "sk-or-v1-made-up-test-value".to_string(),
        std::sync::Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
        crate::provider_policy::ProviderPolicy::default(),
        registry,
    );
    let before = refused_calls().len();
    // The 60 s timeout only stops a hang; "at once" is the refusal count below (#1021).
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        completer.complete(LlmRequest::new("hello").with_model(model)),
    )
    .await
    .expect("the call must fail at once, not wait on the network");
    let err = format!(
        "{:#}",
        outcome.expect_err("no model answers on the dead address")
    );
    assert!(err.contains("test rig"), "says why: {err}");
    assert!(
        err.contains("OpenRouter API (POST /api/v1/chat/completions)"),
        "names the provider and the call: {err}"
    );
    assert_eq!(
        refused_since(before),
        vec!["OpenRouter API POST /api/v1/chat/completions".to_string()],
        "the dead address counts the call, so a harness's no-model-calls check sees it"
    );
}

/// #914: the model registry's OpenRouter lookups (the model list, the provider catalog and a
/// model's endpoints) are sent with the saved key too, so they go to the dead address and are
/// counted. Each fails at once: the registry caches the failure as empty, as it does offline.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(process_env)]
async fn the_registrys_openrouter_lookups_under_the_guard_go_to_the_dead_address_and_are_counted() {
    let _online = camerata_test_env::EnvGuard::remove("CAMERATA_OFFLINE");
    let _dead = DeadApiGuard::set();
    let registry = crate::model_registry::ModelRegistry::new();
    let key = "sk-or-v1-made-up-test-value";
    let before = refused_calls().len();
    // The 60 s timeout only stops a hang; "at once" is the refusal count below (#1021): each
    // lookup reached the dead address exactly once.
    let (models, endpoints) = tokio::time::timeout(std::time::Duration::from_secs(60), async {
        (
            registry.refresh_openrouter(key).await,
            registry
                .refresh_provider_endpoints(Some(key), "acme/example-model")
                .await,
        )
    })
    .await
    .expect("every lookup must fail at once, not wait on the network");
    assert!(models.is_empty(), "no model list came back: {models:?}");
    assert!(endpoints.is_empty(), "no endpoint came back: {endpoints:?}");
    assert_eq!(
        refused_since(before),
        vec![
            "OpenRouter API GET /api/v1/models".to_string(),
            "OpenRouter API GET /api/frontend/v1/all-providers".to_string(),
            "OpenRouter API GET /api/v1/models/acme/example-model/endpoints".to_string(),
        ]
    );
}

/// #914: an OpenRouter or OpenAI URL built under the guard is on the dead address, under the
/// provider's own prefix, and back on the production host once the last guard is dropped.
#[test]
#[serial_test::serial(process_env)]
fn a_guard_points_openrouter_and_openai_urls_at_the_dead_address_too() {
    let _online = camerata_test_env::EnvGuard::remove("CAMERATA_OFFLINE");
    {
        let _dead = DeadApiGuard::set();
        for (url, prefix) in [
            (
                openrouter_url("/api/v1/models"),
                "/openrouter/api/v1/models",
            ),
            (
                openai_url("/v1/chat/completions"),
                "/openai/v1/chat/completions",
            ),
        ] {
            assert!(authority(&url).starts_with("127.0.0.1:"), "{url}");
            assert!(url.ends_with(prefix), "{url}");
        }
        // The same listener as the Anthropic URLs: one address, one record.
        assert_eq!(
            authority(&openrouter_url("/x")),
            authority(&anthropic_url("/x"))
        );
    }
    assert_eq!(
        openrouter_url("/api/v1/models"),
        "https://openrouter.ai/api/v1/models"
    );
    assert_eq!(
        openai_url("/v1/chat/completions"),
        "https://api.openai.com/v1/chat/completions"
    );
}

/// #914: the dead address names the provider a call was meant for from the URL's prefix, and
/// records the provider's own path: an Anthropic path has no prefix.
#[test]
fn the_dead_address_names_the_provider_from_the_prefix() {
    for (target, provider, path) in [
        ("/v1/messages", "Anthropic", "/v1/messages"),
        (
            "/openrouter/api/v1/chat/completions",
            "OpenRouter",
            "/api/v1/chat/completions",
        ),
        (
            "/openai/v1/chat/completions",
            "OpenAI",
            "/v1/chat/completions",
        ),
        // A prefix only counts as a whole segment.
        ("/openaiish/v1", "Anthropic", "/openaiish/v1"),
    ] {
        assert_eq!(dead::provider_of(target), (provider, path), "{target}");
    }
}

/// The production URLs of the model APIs. A source file that names one sends past the URL
/// builders above, so the test rig's dead address would not cover its call.
const PRODUCTION_API_URLS: [&str; 3] = [
    "https://api.anthropic.com",
    "https://openrouter.ai/api",
    "https://api.openai.com",
];

/// Whether `path` (relative to `crates/`) is a test file, which names these URLs as data.
fn is_test_file(path: &str) -> bool {
    path.contains("/tests/") || path.ends_with("tests.rs") || path.ends_with("_test.rs")
}

/// Every line of `source` (at `path`, a production file) that names a production model API URL,
/// comment lines aside. `crates/llm/src/api_base.rs` alone may: it holds the bases.
fn urls_named_past_the_builders(path: &str, source: &str) -> Vec<String> {
    if path == "llm/src/api_base.rs" || is_test_file(path) {
        return Vec::new();
    }
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !line.trim_start().starts_with("//"))
        .filter(|(_, line)| PRODUCTION_API_URLS.iter().any(|url| line.contains(url)))
        .map(|(n, line)| format!("crates/{path}:{}: {}", n + 1, line.trim()))
        .collect()
}

fn rust_sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("a source folder").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// #914: every model API URL a product builds goes through [`anthropic_url`], [`openrouter_url`]
/// or [`openai_url`], so no test that holds the guard can reach a real provider. A call site that
/// wrote the host itself would go to the real API with a test's made-up key.
#[test]
fn no_production_source_names_a_model_api_url_past_the_builders() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crates folder");
    let mut files = Vec::new();
    for entry in std::fs::read_dir(crates).expect("read crates/").flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            rust_sources(&src, &mut files);
        }
    }
    assert!(files.len() > 200, "the scan must see the workspace");
    let found: Vec<String> = files
        .iter()
        .flat_map(|file| {
            let rel = file
                .strip_prefix(crates)
                .expect("under crates/")
                .to_string_lossy()
                .replace('\\', "/");
            let source = std::fs::read_to_string(file).unwrap_or_default();
            urls_named_past_the_builders(&rel, &source)
        })
        .collect();
    assert!(
        found.is_empty(),
        "build these with camerata_llm::api_base:\n{}",
        found.join("\n")
    );
}

/// The guard above catches each provider's URL written in a production file, and passes the
/// bases' own file, test files and comments.
#[test]
fn a_model_api_url_written_in_a_production_file_is_caught() {
    for planted in [
        "const URL: &str = \"https://openrouter.ai/api/v1/chat/completions\";",
        "    let url = format!(\"https://openrouter.ai/api/v1/models/{id}/endpoints\");",
        "const URL: &str = \"https://api.openai.com/v1/chat/completions\";",
        "const URL: &str = \"https://api.anthropic.com/v1/messages\";",
    ] {
        assert_eq!(
            urls_named_past_the_builders("server/src/new_client.rs", planted).len(),
            1,
            "{planted}"
        );
        assert!(urls_named_past_the_builders("llm/src/api_base.rs", planted).is_empty());
        assert!(urls_named_past_the_builders("server/src/new_client_tests.rs", planted).is_empty());
        assert!(urls_named_past_the_builders("server/tests/e2e.rs", planted).is_empty());
    }
    assert!(urls_named_past_the_builders(
        "server/src/new_client.rs",
        "// calls https://openrouter.ai/api/v1/models"
    )
    .is_empty());
}
