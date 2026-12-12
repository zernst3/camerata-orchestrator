//! Plain HTTP calls (#723) to the customer's own cloud deployment (Azure OpenAI, Vertex AI,
//! Bedrock), written the usual way: the resource or region is filled in when the code runs, by a
//! template substitution, an f-string field, `.format` or `+`. Each is one entry with no guessed
//! provider (review round 1). Every key and model id here is made up.

use super::*;

/// The one entry of a one-file repository is a cloud deployment call: the provider is not
/// determined for the own cloud reason, and the reasons name the host with `*` where the code
/// fills in a part.
#[track_caller]
fn cloud_entry(path: &str, source: &str, host: &str, library: &str) {
    let site = one(path, source);
    assert_eq!(site.library, library, "{site:#?}");
    let reason = site
        .provider
        .reason()
        .map(|r| r.as_str())
        .unwrap_or_default();
    assert!(reason.contains("own cloud"), "{site:#?}");
    assert!(reason.contains(&format!("`{host}`")), "{site:#?}");
}

#[test]
fn an_azure_resource_in_a_template_is_an_entry() {
    cloud_entry(
        "src/azure.ts",
        "export const ask = (RESOURCE: string, DEPLOYMENT: string) => fetch(`https://${RESOURCE}.openai.azure.com/openai/deployments/${DEPLOYMENT}/chat/completions?api-version=2024-02-01`, { method: \"POST\", body: JSON.stringify({ messages: [] }) });\n",
        "*.openai.azure.com",
        "fetch",
    );
}

#[test]
fn a_bedrock_region_in_a_template_is_an_entry() {
    cloud_entry(
        "src/bedrock.ts",
        "export const ask = (REGION: string, MODEL: string) => fetch(`https://bedrock-runtime.${REGION}.amazonaws.com/model/${MODEL}/invoke`, { method: \"POST\", body: \"{}\" });\n",
        "bedrock-runtime.*.amazonaws.com",
        "fetch",
    );
}

#[test]
fn a_vertex_region_in_an_f_string_is_an_entry() {
    cloud_entry(
        "app/vertex.py",
        "import httpx\n\
         def ask(region, project, m):\n\
         \x20   return httpx.post(f\"https://{region}-aiplatform.googleapis.com/v1/projects/{project}/locations/{region}/publishers/google/models/{m}:generateContent\", json={\"contents\": []})\n",
        "*-aiplatform.googleapis.com",
        "httpx",
    );
}

#[test]
fn a_resource_joined_with_plus_or_format_is_an_entry() {
    cloud_entry(
        "src/azure.ts",
        "export const ask = (resource: string) => fetch(\"https://\" + resource + \".openai.azure.com/openai/deployments/x/chat/completions\", { method: \"POST\", body: \"{}\" });\n",
        "*.openai.azure.com",
        "fetch",
    );
    cloud_entry(
        "app/azure.py",
        "import requests\n\
         def ask(resource):\n\
         \x20   return requests.post(\"https://\" + resource + \".openai.azure.com/openai/deployments/x/chat/completions\", json={})\n",
        "*.openai.azure.com",
        "requests",
    );
    cloud_entry(
        "app/bedrock.py",
        "import requests\n\
         def ask(region):\n\
         \x20   return requests.post(\"https://bedrock-runtime.{}.amazonaws.com/model/x/invoke\".format(region), json={})\n",
        "bedrock-runtime.*.amazonaws.com",
        "requests",
    );
}

/// A filled-in part counts only where a cloud row expects a label: a provider's own host with a
/// part before it reads as before, and a cloud suffix that does not end the host is no entry.
#[test]
fn a_filled_in_part_counts_only_as_a_cloud_label() {
    let site = one(
        "src/ai.ts",
        "export const ask = (scheme: string) => fetch(`${scheme}api.openai.com/v1/chat/completions`, { method: \"POST\", body: JSON.stringify({ model: \"acme-1\" }) });\n",
    );
    assert_eq!(provider(&site), Some("openai"));
    none(
        "src/azure.ts",
        "export const ask = (x: string) => fetch(`https://${x}.openai.azure.com.acme.dev/v1`);\n",
    );
    none(
        "app/azure.py",
        "import requests\n\
         def ask(x):\n\
         \x20   return requests.get(f\"https://{x}.openai.azure.com.acme.dev/v1\")\n",
    );
}
