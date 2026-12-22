//! The provider column of the reviewed host table and the JSR names (#723): what the AI call map
//! reads from this crate to name the provider of a plain HTTP call and the SDK a `jsr:` import
//! binds.

use super::{signal, signals};
use crate::{
    jsr_npm_name, looks_like_model_call, may_name_provider_host, provider_host_of, AiSignalKind,
    PROVIDER_HOSTS, RUNTIME_PART,
};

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

/// The gateways of app builders and the common proxies (PO, 2026-12-22 on #723): the gateway is
/// the provider of the call.
#[test]
fn a_model_gateway_is_the_provider_of_its_calls() {
    for (url, host, provider) in [
        (
            "https://ai.gateway.lovable.dev/v1/chat/completions",
            "ai.gateway.lovable.dev",
            "lovable",
        ),
        (
            "https://ai-gateway.vercel.sh/v1/responses",
            "ai-gateway.vercel.sh",
            "vercel",
        ),
        (
            "https://gateway.ai.cloudflare.com/v1/acc/gw/openai/chat/completions",
            "gateway.ai.cloudflare.com",
            "cloudflare",
        ),
        (
            "https://eu.openrouter.ai/api/v1/chat/completions",
            "eu.openrouter.ai/api",
            "openrouter",
        ),
        (
            "https://api.portkey.ai/v1/chat/completions",
            "api.portkey.ai",
            "portkey",
        ),
        (
            "https://ai-gateway.helicone.ai/chat/completions",
            "ai-gateway.helicone.ai",
            "helicone",
        ),
        (
            "https://oai.helicone.ai/v1/chat/completions",
            "oai.helicone.ai",
            "helicone",
        ),
    ] {
        let found = provider_host_of(url).unwrap_or_else(|| panic!("{url}"));
        assert_eq!(
            (found.host.as_str(), found.provider),
            (host, Some(provider)),
            "{url}"
        );
    }
    // The publishers' other pages and addresses are no model calls.
    for url in [
        "https://docs.lovable.dev/features/ai",
        "https://lovable.dev/projects/x",
        "https://vercel.com/docs/ai-gateway",
        "https://docs.helicone.ai/gateway/overview",
        "https://api.v0.dev/v1/chats",
    ] {
        assert_eq!(provider_host_of(url), None, "{url}");
    }
}

/// Cloudflare runs models under an account's path, on a host with many other services. The
/// account id is not copied.
#[test]
fn cloudflares_model_path_counts_and_its_other_paths_do_not() {
    let runtime = format!(
        "https://api.cloudflare.com/client/v4/accounts/{RUNTIME_PART}/ai/v1/chat/completions"
    );
    for url in [
        "https://api.cloudflare.com/client/v4/accounts/0123abc/ai/run/@cf/acme/m",
        runtime.as_str(),
    ] {
        let found = provider_host_of(url).unwrap_or_else(|| panic!("{url}"));
        assert_eq!(
            (found.host.as_str(), found.provider),
            ("api.cloudflare.com", Some("cloudflare"))
        );
    }
    for url in [
        "https://api.cloudflare.com/client/v4/accounts/0123abc/ai-gateway/gateways",
        "https://api.cloudflare.com/client/v4/accounts/0123abc/workers/scripts",
        "https://api.cloudflare.com/client/v4/zones/0123abc/ai",
    ] {
        assert_eq!(provider_host_of(url), None, "{url}");
    }
}

/// An address that ends like a model API's, on a host the table does not know.
#[test]
fn an_unknown_service_with_a_model_apis_path_is_seen() {
    let base = format!("{RUNTIME_PART}/chat/completions");
    for url in [
        "https://llm.acme.dev/v1/chat/completions",
        "http://localhost:4000/chat/completions",
        "https://llm.acme.dev/v1/responses",
        "https://llm.acme.dev/v1/messages?beta=true",
        "https://llm.acme.dev/v1/messages/",
        base.as_str(),
    ] {
        assert!(looks_like_model_call(url), "{url:?}");
    }
    for url in [
        // A known host is an entry of its own.
        "https://api.openai.com/v1/chat/completions",
        // The app's own address: its server's call is what counts.
        "/api/chat/completions",
        "/v1/messages",
        "https://api.acme.dev/messages",
        "https://api.acme.dev/v1/messages/42",
        "https://api.acme.dev/survey/responses",
        "docs/chat/completions",
        "",
    ] {
        assert!(!looks_like_model_call(url), "{url:?}");
    }
}

/// The key Lovable makes for every project is a sign of its own: its page names the key and not
/// the gateway's address.
#[test]
fn reading_lovables_key_is_a_sign_and_naming_it_in_a_comment_is_not() {
    let want = |path: &str| vec![signal(path, "LOVABLE_API_KEY", AiSignalKind::ModelService)];
    for code in [
        "const key = Deno.env.get(\"LOVABLE_API_KEY\");\n",
        "const key = process.env.LOVABLE_API_KEY!;\n",
        "const key = process.env[\"LOVABLE_API_KEY\"];\n",
    ] {
        assert_eq!(signals(&[("src/ai.ts", code)]), want("src/ai.ts"), "{code}");
    }
    for code in [
        "// set LOVABLE_API_KEY first\n",
        "/*\n * process.env.LOVABLE_API_KEY\n */\n",
        "const key = process.env.ACME_LOVABLE_API_KEY_OLD;\n",
    ] {
        assert!(signals(&[("src/ai.ts", code)]).is_empty(), "{code}");
    }
}

/// An unknown service arms the AI rules only where the address or the request says it is a
/// model's: `/v1/messages` alone is also how an SMS service spells its address.
#[test]
fn an_unknown_service_arms_the_ai_rules_when_it_is_clearly_a_model() {
    let chat = "await fetch(\"https://llm.acme.dev/v1/chat/completions\", { method: \"POST\" });\n";
    assert_eq!(
        signals(&[("src/ai.ts", chat)]),
        vec![signal(
            "src/ai.ts",
            "llm.acme.dev",
            AiSignalKind::ModelService
        )]
    );
    let claude = "await fetch(\"https://llm.acme.dev/v1/messages\", { body: JSON.stringify({ model: \"m\", max_tokens: 9, messages }) });\n";
    assert_eq!(signals(&[("src/ai.ts", claude)]).len(), 1);
    let sms = "await fetch(\"https://sms.acme.dev/v1/messages\", { body: JSON.stringify({ to, text }) });\n";
    assert!(signals(&[("src/sms.ts", sms)]).is_empty());
}

/// Services that keep messages and answers of their own are no model: the words "model" and
/// "input" elsewhere in the file say nothing (first review of PR 1752).
#[test]
fn a_message_or_form_service_does_not_switch_the_ai_rules_on() {
    for (path, code) in [
        ("src/sms.ts", "// the data model of a text\nexport const send = (input) => fetch(\"https://api.sms.example/v1/messages\", { method: \"POST\", body: input });\n"),
        ("src/Form.tsx", "type FormModel = { name: string };\nexport const Page = () => <input onChange={() => fetch(\"https://forms.example/v1/responses\")} />;\n"),
        ("src/car.ts", "const car = { model: \"T\" };\nfetch(\"https://api.sms.example/v1/messages\", { body: JSON.stringify({ to, messages: [text] }) });\n"),
        ("src/note.ts", "// { model: \"m\", messages: [] }\nfetch(\"https://api.sms.example/v1/messages\", { body });\n"),
    ] {
        assert!(signals(&[(path, code)]).is_empty(), "{code}");
    }
    for (path, code) in [
        ("src/a.ts", "fetch(\"https://llm.acme.dev/v1/messages\", { body: JSON.stringify({ model: \"m\", messages }) });\n"),
        ("src/b.ts", "const body = {\n  \"model\": MODEL,\n  \"input\": question,\n};\nfetch(\"https://llm.acme.dev/v1/responses\", { body: JSON.stringify(body) });\n"),
        ("app/c.py", "payload = dict(model=\"m\", max_tokens=9)\nrequests.post(\"https://llm.acme.dev/v1/messages\", json=payload)\n"),
    ] {
        assert_eq!(signals(&[(path, code)]).len(), 1, "{code}");
    }
}

/// TanStack AI and its adapters, Lovable's among them
/// (https://tanstack.com/ai/latest/docs/adapters/lovable).
#[test]
fn tanstack_ai_and_its_adapters_arm_ai_app() {
    for name in ["@tanstack/ai", "@tanstack/ai-lovable"] {
        let package = format!("{{\"dependencies\":{{\"{name}\":\"1.0.0\"}}}}");
        assert_eq!(
            signals(&[("package.json", &package)]),
            vec![signal("package.json", name, AiSignalKind::Dependency)]
        );
    }
    for name in ["@tanstack/react-query", "@tanstack/aim"] {
        let package = format!("{{\"dependencies\":{{\"{name}\":\"1.0.0\"}}}}");
        assert!(signals(&[("package.json", &package)]).is_empty(), "{name}");
    }
}
