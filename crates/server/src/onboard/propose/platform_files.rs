//! What the files around an app show about where it runs, how it is built and which outside
//! platforms it uses, beyond what `detect_frameworks_and_ai` reads from the manifests.
//!
//! Each label here turns on rules through `FRAMEWORK_DOMAINS`. Before, the rule on infrastructure
//! files reached Terraform, Terragrunt, Bicep, Pulumi and CloudFormation alone, although its text
//! names compose files, Kubernetes manifests, the settings of hosting platforms and CI workflows.

/// The rules about the settings of AI coding agents. Such files stand in many repositories whose
/// app uses no AI, so they don't turn on the rules for AI apps. A rule joins with `extra_domains`;
/// there is no folder of that name.
pub(super) const AGENT_SETTINGS_DOMAIN: &str = "agent-settings";

/// The settings file of a hosting platform, by file name.
const HOSTING_SETTINGS: &[&str] = &[
    "fly.toml",
    "render.yaml",
    "vercel.json",
    "netlify.toml",
    "railway.json",
    "railway.toml",
    "wrangler.toml",
    "wrangler.json",
    "firebase.json",
    "apphosting.yaml",
    "amplify.yml",
    "serverless.yml",
    "serverless.yaml",
];

/// The settings file of an AI coding agent or its list of tool servers, by the end of its path.
const AGENT_SETTINGS: &[&str] = &[
    ".mcp.json",
    ".claude/settings.json",
    ".claude/settings.local.json",
    ".codex/config.toml",
    ".cursor/mcp.json",
    ".cursor/cli.json",
    ".gemini/settings.json",
];

/// The labels the file at `path` sets. `file` is its name and `lc` its text in lower case.
pub(super) fn labels(path: &str, file: &str, lc: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut when = |found: bool, label: &'static str| {
        if found {
            out.push(label);
        }
    };
    let yaml = file.ends_with(".yml") || file.ends_with(".yaml");
    let in_folder = |folder: &str| path.starts_with(folder) || path.contains(&format!("/{folder}"));
    let line_starts = |key: &str| lc.lines().any(|line| line.starts_with(key));

    when(
        yaml && (file.starts_with("compose.") || file.starts_with("docker-compose")),
        "Docker Compose",
    );
    when(
        yaml && line_starts("apiversion:") && line_starts("kind:"),
        "Kubernetes",
    );
    when(file == "cdk.json", "AWS CDK");
    when(
        HOSTING_SETTINGS.contains(&file)
            // `fly.staging.toml`, one for each environment.
            || (file.starts_with("fly.") && file.ends_with(".toml"))
            || crate::onboard::files::is_supabase_settings(path),
        "Hosting settings",
    );

    when(
        matches!(file, "action.yml" | "action.yaml") && line_starts("runs:"),
        "GitHub Actions",
    );
    when(in_folder(".gitea/workflows/"), "Gitea Actions");
    when(in_folder(".forgejo/workflows/"), "Forgejo Actions");
    when(in_folder(".buildkite/"), "Buildkite");
    when(
        in_folder(".woodpecker/") || matches!(file, ".woodpecker.yml" | ".woodpecker.yaml"),
        "Woodpecker CI",
    );

    when(uses_supabase(path, file, lc), "Supabase");
    when(
        AGENT_SETTINGS
            .iter()
            .any(|end| path == *end || path.ends_with(&format!("/{end}"))),
        "AI agent settings",
    );
    out
}

/// Supabase used in another way than through an npm package, `supabase/config.toml` or a
/// migration: an Edge Function, a Deno import, the Python client or the Terraform provider.
fn uses_supabase(path: &str, file: &str, lc: &str) -> bool {
    let script = [".ts", ".tsx", ".js", ".mjs"]
        .iter()
        .any(|end| file.ends_with(end));
    if script || matches!(file, "deno.json" | "import_map.json") {
        return path.contains("supabase/functions/")
            || ["npm:@supabase/", "jsr:@supabase/", "esm.sh/@supabase/"]
                .iter()
                .any(|import| lc.contains(import));
    }
    if file.ends_with(".tf") {
        return lc.contains("\"supabase/supabase\"") || lc.contains("\"supabase_");
    }
    is_python_manifest(file) && names_python_package(lc, "supabase")
}

/// The files in which a Python app lists its packages. `requirements-dev.txt` and its like count as
/// `requirements.txt` does.
pub(super) fn is_python_manifest(file: &str) -> bool {
    matches!(file, "pyproject.toml" | "Pipfile")
        || (file.starts_with("requirements") && file.ends_with(".txt"))
}

/// Whether a Python manifest in lower case lists exactly `package`: at the start of a line or of a
/// quoted entry, and not as the beginning of a longer name.
fn names_python_package(lc: &str, package: &str) -> bool {
    lc.split(['\n', ',', '[', '"', '\''])
        .filter_map(|entry| entry.trim_start().strip_prefix(package))
        .any(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || "-_.".contains(c)))
}
