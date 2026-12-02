//! Where [`super::PythonCheckRunner`] finds `ruff` (#587).
//!
//! Camerata provisions ruff itself, at a pinned version with a verified checksum, into its own
//! tooling folder, and starts it by absolute path. The provisioning code lives in the server crate
//! (`camerata_server::pinned_tools`), which this crate cannot depend on, so the server registers
//! a provider here once ([`set_ruff_provider`]) and the Python check asks it for the binary.
//!
//! The check never runs a `ruff` from the user's `PATH` or from the repository's virtual
//! environment. With no provider registered (a process that never started the server) it fails
//! closed: the work is "not verified", never "clean".

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};

/// The future a [`RuffProvider`] returns: the provisioned ruff's absolute path, or why it could
/// not be provisioned.
pub type RuffFuture = Pin<Box<dyn Future<Output = Result<PathBuf, String>> + Send>>;

/// Provisions (or finds) Camerata's pinned ruff.
pub type RuffProvider = Arc<dyn Fn() -> RuffFuture + Send + Sync>;

static PROVIDER: OnceLock<RuffProvider> = OnceLock::new();

/// Register the process's ruff provider. The first registration wins; a later one is ignored
/// (the server registers once per process, and every registration is the same provider).
pub fn set_ruff_provider(provider: RuffProvider) {
    let _ = PROVIDER.set(provider);
}

/// The message of the fail-closed refusal when no provider is registered.
pub const NO_RUFF_PROVIDER: &str = "PythonCheckRunner: ruff is provisioned by Camerata into its \
     tooling folder, and this process has no ruff provider; the Python check did not run \
     (fail-closed: not reporting clean)";

// Test-only seam: a test scopes a provider onto ITS OWN task, so it neither leaks into a
// concurrently running test nor needs the process-wide registration.
#[cfg(test)]
tokio::task_local! {
    pub(crate) static TEST_RUFF_PROVIDER: RuffProvider;
}

/// The provisioned ruff from the registered provider.
pub(crate) async fn provisioned_ruff() -> anyhow::Result<PathBuf> {
    #[cfg(test)]
    let scoped = TEST_RUFF_PROVIDER.try_with(|p| p.clone()).ok();
    #[cfg(not(test))]
    let scoped: Option<RuffProvider> = None;
    let provider = match scoped {
        Some(p) => p,
        None => PROVIDER
            .get()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!(NO_RUFF_PROVIDER))?,
    };
    let path = provider().await.map_err(|why| {
        anyhow::anyhow!(
            "PythonCheckRunner: Camerata's ruff could not be provisioned: {why} (fail-closed: \
             not reporting clean)"
        )
    })?;
    if !path.is_absolute() {
        anyhow::bail!(
            "PythonCheckRunner: the ruff provider returned {}, which is not an absolute path \
             (fail-closed: not reporting clean)",
            path.display()
        );
    }
    Ok(path)
}

#[cfg(test)]
#[path = "ruff_provider_tests.rs"]
mod tests;
