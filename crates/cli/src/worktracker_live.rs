//! `camerata worktracker-live`: the LIVE GitHub round-trip harness.
//!
//! This is the command to run once you supply a GitHub token. It exercises the real
//! `GithubProvider` over `ReqwestTransport` against a real repo and issue:
//!   1. ingest the issue as a CanonicalStory,
//!   2. post a clarifying-question comment on it,
//!   3. poll for inbound events.
//!
//! Everything it uses is the same code path the BFF wires; this harness just drives
//! it directly so you can confirm the live connection before running the app in
//! GitHub mode. See `docs/GITHUB_SETUP.md` for the env vars and token scopes.

use camerata_worktracker::{
    ExternalRef, GithubConfig, GithubProvider, Provider, ReqwestTransport, WorkItemProvider,
};

fn env_required(key: &str) -> anyhow::Result<String> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| anyhow::anyhow!("{key} is not set (see docs/GITHUB_SETUP.md)"))
}

/// Stop the live round-trip unless an internal project lists `repo` and no client engagement
/// does. The error carries the one notice sentence.
pub fn refuse_unless_internal(
    projects: &camerata_server::project::ProjectStore,
    repo: &str,
) -> anyhow::Result<()> {
    camerata_server::client_delivery::refuse_client_repo(projects, repo)?;
    Ok(())
}

/// The issue number, as a number (#785): the value goes into a URL path, so anything that is
/// not a plain unsigned integer (a `/`, a `..`, a `?`) is refused before a provider is built.
fn parse_issue_number(raw: &str) -> anyhow::Result<u64> {
    raw.trim()
        .parse::<u64>()
        .map_err(|_| anyhow::anyhow!("CAMERATA_GITHUB_ISSUE must be an issue number, got {raw:?}"))
}

/// Run the live GitHub round-trip. Reads:
///   CAMERATA_GITHUB_TOKEN, CAMERATA_GITHUB_REPO (owner/repo), CAMERATA_GITHUB_ISSUE.
pub async fn run_worktracker_live() -> anyhow::Result<()> {
    println!("== Camerata live work-tracker round-trip (GitHub) ==\n");

    // The token saved in the app (Keychain) first, `CAMERATA_GITHUB_TOKEN` only as the fallback.
    let token = camerata_server::credentials::github_token(
        &camerata_server::credentials::KeyringCredentialStore,
    )
    .ok_or_else(|| {
        anyhow::anyhow!(
            "no GitHub token: add it in the app (Settings, Credentials) or set \
             CAMERATA_GITHUB_TOKEN (see docs/GITHUB_SETUP.md)"
        )
    })?;
    let repo_spec = env_required("CAMERATA_GITHUB_REPO")?;
    let issue = parse_issue_number(&env_required("CAMERATA_GITHUB_ISSUE")?)?;
    let (owner, repo) = repo_spec
        .split_once('/')
        .map(|(o, r)| (o.to_string(), r.to_string()))
        .ok_or_else(|| anyhow::anyhow!("CAMERATA_GITHUB_REPO must be `owner/repo`"))?;

    // #785: this command comments on the issue, so it stops on a client engagement's repository
    // (or one no internal project lists) before it builds a provider. Nothing is sent.
    let projects = camerata_server::app_dirs::camerata_dir()
        .map(|dir| camerata_server::project::ProjectStore::load_or_new(dir.join("projects.json")))
        .unwrap_or_default();
    refuse_unless_internal(&projects, &format!("{owner}/{repo}"))?;

    println!("repo:  {owner}/{repo}");
    println!("issue: #{issue}\n");

    // Token-only connection (no baked-in repo): the per-request container on the
    // reference is what selects the repo, exactly as the multi-repo app path works.
    let config = GithubConfig::from_token(token);
    let transport = ReqwestTransport::new(config.auth_header())?;
    let provider = GithubProvider::new(config, transport);

    let reference = ExternalRef {
        provider: Provider::GitHub,
        external_id: issue.to_string(),
        container: Some(format!("{owner}/{repo}")),
        url: format!("https://github.com/{owner}/{repo}/issues/{issue}"),
        revision: None,
    };

    // 1. Ingest.
    println!("[1/3] ingest_story…");
    let story = provider.ingest_story(&reference).await?;
    println!("      title:  {}", story.title);
    println!("      status: {:?}", story.status);

    // 2. Post a clarifying question (a real comment on the issue).
    println!("\n[2/3] post_clarifying_questions…");
    let questions = [
        "Camerata live test: please ignore. Confirming the clarify-bridge round-trip.".to_string(),
    ];
    let comment_ref = provider
        .post_clarifying_questions(&reference, &questions)
        .await?;
    println!("      posted comment ref: {comment_ref}");

    // 3. Poll for inbound events.
    println!("\n[3/3] poll (cursor=None)…");
    let (events, next_cursor) = provider.poll(None).await?;
    println!(
        "      {} event(s); next cursor: {next_cursor}",
        events.len()
    );
    for ev in events.iter().take(5) {
        println!("      - {:?} on {}", ev.kind, ev.reference.external_id);
    }

    println!("\nLIVE ROUND-TRIP: OK");
    println!("Check issue #{issue} on GitHub: it should now have a Camerata comment.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::parse_issue_number;

    #[test]
    fn a_path_form_issue_id_is_refused_and_a_number_is_kept() {
        for bad in ["5/../../../../client/api/issues/7", "7?x=1", "-1", "", "x"] {
            assert!(parse_issue_number(bad).is_err(), "{bad:?}");
        }
        assert_eq!(parse_issue_number("42").unwrap(), 42);
    }
}
