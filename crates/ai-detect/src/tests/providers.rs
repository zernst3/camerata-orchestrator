//! The provider column of the reviewed host table and the JSR names (#723): what the AI call map
//! reads from this crate to name the provider of a plain HTTP call and the SDK a `jsr:` import
//! binds.

use crate::{jsr_npm_name, may_name_provider_host, provider_host_of, PROVIDER_HOSTS, RUNTIME_PART};

/// Every row names the provider that runs the host, except the customer's own cloud deployments
/// (Azure OpenAI, Google Vertex AI, Amazon Bedrock), which serve models of more than one provider.
#[test]
fn every_host_row_names_its_provider_or_is_a_cloud_deployment() {
    const CLOUD: &[&str] = &[
        ".openai.azure.com",
        "-aiplatform.googleapis.com",
        "aiplatform.googleapis.com",
        "bedrock-runtime.",
    ];
    for row in PROVIDER_HOSTS {
        let cloud = CLOUD.contains(&row.needle);
        assert_eq!(row.provider.is_none(), cloud, "{}", row.needle);
        if let Some(provider) = row.provider {
            assert!(
                !provider.is_empty()
                    && provider
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                "{}: {provider}",
                row.needle
            );
        }
    }
}

#[test]
fn a_literal_gives_its_host_and_provider() {
    let found = provider_host_of("https://API.OpenAI.com/v1/chat/completions").unwrap();
    assert_eq!(found.host, "api.openai.com");
    assert_eq!(found.provider, Some("openai"));
    let found = provider_host_of("https://generativelanguage.googleapis.com/v1beta/x").unwrap();
    assert_eq!(found.provider, Some("google"));
    let found = provider_host_of("https://acme-1.openai.azure.com/openai").unwrap();
    assert_eq!(found.host, "acme-1.openai.azure.com");
    assert_eq!(found.provider, None);
    assert_eq!(provider_host_of("https://api.openai.com.acme.dev/x"), None);
    assert_eq!(provider_host_of("/api/chat"), None);
}

/// The SDK table's provider names are the ones the four SDK providers' hosts give, so an SDK
/// entry and a plain HTTP entry of one provider read the same.
#[test]
fn the_sdk_providers_hosts_give_the_sdk_tables_names() {
    for (url, provider) in [
        ("https://api.openai.com/v1", "openai"),
        ("https://api.anthropic.com/v1", "anthropic"),
        ("https://generativelanguage.googleapis.com/v1beta", "google"),
        ("https://api.mistral.ai/v1", "mistral"),
    ] {
        assert_eq!(
            provider_host_of(url).and_then(|h| h.provider),
            Some(provider),
            "{url}"
        );
    }
}

/// The quick filter the call map runs before parsing a file holds for every row.
#[test]
fn the_quick_filter_finds_every_row() {
    for row in PROVIDER_HOSTS {
        assert!(may_name_provider_host(row.needle), "{}", row.needle);
    }
    assert!(!may_name_provider_host("fetch(\"/api/chat\")"));
}

#[test]
fn a_jsr_name_gives_the_npm_name_of_its_sdk() {
    assert_eq!(jsr_npm_name("@openai/openai"), Some("openai"));
    assert_eq!(jsr_npm_name("@acme/openai"), None);
    assert_eq!(jsr_npm_name("openai"), None);
}

/// A part of a URL the code fills in when it runs (written [`RUNTIME_PART`] by the caller) counts
/// as a host label where a cloud deployment row expects one, and the host shows it as `*`. A
/// provider's own host reads as before, and a cloud suffix that does not end the host is none
/// (review round 1).
#[test]
fn a_runtime_part_is_a_label_of_a_cloud_host_only() {
    let part = RUNTIME_PART;
    let cloud = |text: String, host: &str| {
        let found = provider_host_of(&text).unwrap_or_else(|| panic!("{text:?}: no host"));
        assert_eq!(found.host, host, "{text:?}");
        assert_eq!(found.provider, None, "{text:?}");
    };
    cloud(
        format!("https://{part}.openai.azure.com/openai/deployments/{part}/chat"),
        "*.openai.azure.com",
    );
    cloud(
        format!("{part}.openai.azure.com/openai"),
        "*.openai.azure.com",
    );
    cloud(
        format!("https://acme-{part}.openai.azure.com/openai"),
        "acme-*.openai.azure.com",
    );
    cloud(
        format!("https://bedrock-runtime.{part}.amazonaws.com/model/{part}/invoke"),
        "bedrock-runtime.*.amazonaws.com",
    );
    cloud(
        format!("https://{part}-aiplatform.googleapis.com/v1/projects/{part}"),
        "*-aiplatform.googleapis.com",
    );

    let own = provider_host_of(&format!("{part}api.openai.com/v1")).expect("own host");
    assert_eq!(
        (own.host.as_str(), own.provider),
        ("api.openai.com", Some("openai"))
    );
    for text in [
        format!("https://{part}.openai.azure.com.acme.dev/v1"),
        format!("https://{part}.api.openai.com/v1"),
        format!("https://bedrock-runtime.{part}.amazonaws.com.acme.dev/x"),
    ] {
        assert_eq!(provider_host_of(&text), None, "{text:?}");
    }
}
