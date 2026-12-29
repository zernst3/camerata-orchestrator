//! Where every model API call is sent (Anthropic, OpenRouter, OpenAI) and the test rig's dead
//! address for them (#887, #914).
//!
//! Production sends to [`ANTHROPIC_API_BASE`], [`OPENROUTER_API_BASE`] and [`OPENAI_API_BASE`];
//! every model API URL in the workspace is built by [`anthropic_url`], [`openrouter_url`] or
//! [`openai_url`] from that base and the endpoint's path.
//!
//! TEST SUPPORT. A test that sets a project's backend to the API with a test key, or saves a
//! made-up OpenRouter key, relies on a refusal happening before any model call. Were that refusal
//! to regress, the call would go to the real API with the test key: a request off the machine and
//! minutes of waiting (the transport retries a network error, and the run's network wait holds on
//! through an outage). So the test rig holds a [`DeadApiGuard`]. While one is alive, every model
//! API URL points at a local address that answers each request at once with a refusal naming the
//! provider and the call (`Anthropic API POST /v1/messages`), an error no retry or wait repeats.
//! A Camerata binary a test starts gets the same address: a test starts every binary offline
//! (`camerata_test_env::offline_command`), and a test build reads that switch as "the test rig's
//! address" too.
//!
//! One listener serves all three providers. An OpenRouter or OpenAI URL carries the provider's
//! own prefix on the dead address (`/openrouter`, `/openai`), so the refusal and the record name
//! the provider the test called; an Anthropic URL has none, as before.
//!
//! None of this exists in a production build: the guard, the address and the switch are compiled
//! only for tests and the `test-support` feature, which is enabled from dev-dependencies alone
//! (`crates/llm/tests/test_support_feature_guard.rs` holds every manifest to that).

/// The Anthropic API host every production call goes to.
pub const ANTHROPIC_API_BASE: &str = "https://api.anthropic.com";

/// The OpenRouter host every production call goes to (its paths start with `/api`).
pub const OPENROUTER_API_BASE: &str = "https://openrouter.ai";

/// The OpenAI API host. No production code calls it today (an `openai` vendor is refused before
/// any call); a call added later builds its URL here, so the test rig's dead address covers it.
pub const OPENAI_API_BASE: &str = "https://api.openai.com";

/// The full URL of the Anthropic endpoint at `path` (for example `/v1/messages`).
pub fn anthropic_url(path: &str) -> String {
    format!("{}{path}", base(ANTHROPIC_API_BASE, ""))
}

/// The full URL of the OpenRouter endpoint at `path` (for example `/api/v1/chat/completions`).
pub fn openrouter_url(path: &str) -> String {
    format!("{}{path}", base(OPENROUTER_API_BASE, "/openrouter"))
}

/// The full URL of the OpenAI endpoint at `path` (for example `/v1/chat/completions`).
pub fn openai_url(path: &str) -> String {
    format!("{}{path}", base(OPENAI_API_BASE, "/openai"))
}

/// The production host, always: a production build has no dead address.
#[cfg(not(any(test, feature = "test-support")))]
fn base(production: &'static str, _dead_prefix: &str) -> String {
    production.to_string()
}

/// The production host, or the dead address with the provider's prefix while the rig is in force.
#[cfg(any(test, feature = "test-support"))]
fn base(production: &'static str, dead_prefix: &str) -> String {
    if let Some(stub) = stub::address() {
        format!("{stub}{dead_prefix}")
    } else if dead::in_force() {
        format!("{}{dead_prefix}", dead::address())
    } else {
        production.to_string()
    }
}

#[cfg(any(test, feature = "test-support"))]
pub use dead::{refused_calls, DeadApiGuard};
#[cfg(any(test, feature = "test-support"))]
pub use stub::StubApiGuard;

/// A test's own stand-in for the model APIs: a local server that answers with scripted replies and
/// keeps what it was sent, for a test that reads the exact request a whole route puts on the wire.
#[cfg(any(test, feature = "test-support"))]
mod stub {
    static ADDRESS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

    pub(super) fn address() -> Option<String> {
        ADDRESS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    fn put(address: Option<String>) -> Option<String> {
        std::mem::replace(
            &mut *ADDRESS
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            address,
        )
    }

    /// While alive, every model API URL points at this address (it wins over the dead one). The
    /// address is the process's, so a test that holds one runs alone (`serial(process_env)`).
    #[must_use = "the stub address ends when the guard is dropped"]
    pub struct StubApiGuard(Option<String>);

    impl StubApiGuard {
        /// Point every model API call in this process at `url` (`http://127.0.0.1:<port>`).
        /// Refuses any address that is not this machine's own.
        pub fn at(url: &str) -> Self {
            assert!(
                url.starts_with("http://127.0.0.1:"),
                "a stub model API is a local address, not {url}"
            );
            Self(put(Some(url.to_string())))
        }
    }

    impl Drop for StubApiGuard {
        fn drop(&mut self) {
            put(self.0.take());
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
mod dead {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// How many guards are alive in this process.
    static HOLDERS: AtomicUsize = AtomicUsize::new(0);

    /// Every request the listener refused, oldest first, each naming the provider it was meant
    /// for (`"Anthropic API POST /v1/messages"`, `"OpenRouter API GET /api/v1/models"`), for the
    /// life of the process. A caller that absorbs the 403 leaves no other trace; a harness reads this to
    /// prove no model call was made.
    static REFUSED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

    /// What the dead address has refused so far in this process, oldest first.
    pub fn refused_calls() -> Vec<String> {
        REFUSED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The variable a test sets on every Camerata binary it starts (the same name as
    /// `camerata_test_env::OFFLINE_ENV` and the server's `pinned_tools::OFFLINE_ENV`).
    const OFFLINE_ENV: &str = "CAMERATA_OFFLINE";

    /// While alive, every model API URL (Anthropic, OpenRouter, OpenAI) points at the test rig's
    /// dead address. Guards nest: the
    /// address stays until the last one is dropped.
    #[must_use = "the dead address ends when the guard is dropped"]
    pub struct DeadApiGuard(());

    impl DeadApiGuard {
        /// Point every model API call in this process at the test rig's dead address.
        pub fn set() -> Self {
            // Start the listener now, so a guard that cannot have one fails here, in the rig.
            let _ = address();
            HOLDERS.fetch_add(1, Ordering::SeqCst);
            Self(())
        }
    }

    impl Drop for DeadApiGuard {
        fn drop(&mut self) {
            HOLDERS.fetch_sub(1, Ordering::SeqCst);
        }
    }

    /// Whether this process sends to the dead address: a guard is alive, or the process is a
    /// Camerata binary a test started offline.
    pub(super) fn in_force() -> bool {
        HOLDERS.load(Ordering::SeqCst) > 0
            || std::env::var_os(OFFLINE_ENV).is_some_and(|v| !v.is_empty())
    }

    /// `http://127.0.0.1:<port>` of the local listener that refuses every request, started once
    /// for the process. A port nothing listens on would be refused too, but a refused connection
    /// is a network error the transport retries for minutes; an HTTP refusal is final at once.
    pub(super) fn address() -> &'static str {
        static ADDRESS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        ADDRESS.get_or_init(|| {
            let listener = std::net::TcpListener::bind("127.0.0.1:0")
                .expect("the test rig could not open a local port for the dead API address");
            let port = listener
                .local_addr()
                .expect("the test rig's local port has an address")
                .port();
            std::thread::Builder::new()
                .name("dead-api-address".into())
                .spawn(move || {
                    for stream in listener.incoming().flatten() {
                        // One thread for each connection, so a slow one holds up no other.
                        let _ = std::thread::Builder::new()
                            .name("dead-api-reply".into())
                            .spawn(move || refuse(stream));
                    }
                })
                .expect("the test rig could not start the dead API address");
            format!("http://127.0.0.1:{port}")
        })
    }

    /// The provider a request on the dead address was meant for, from the prefix its URL builder
    /// put on the path (`/openrouter`, `/openai`; none for Anthropic), and the provider's own path.
    pub(super) fn provider_of(target: &str) -> (&'static str, &str) {
        for (prefix, provider) in [("/openrouter", "OpenRouter"), ("/openai", "OpenAI")] {
            if let Some(path) = target.strip_prefix(prefix) {
                if path.is_empty() || path.starts_with('/') {
                    return (provider, path);
                }
            }
        }
        ("Anthropic", target)
    }

    /// Read one request and answer it with a 403 that names it. The whole request is read first:
    /// closing a socket with unread bytes resets it, and a reset is a network error.
    fn refuse(stream: std::net::TcpStream) {
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
        let Ok(reader_side) = stream.try_clone() else {
            return;
        };
        let mut reader = BufReader::new(reader_side);
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).is_err() {
            return;
        }
        let mut length = 0usize;
        loop {
            let mut header = String::new();
            match reader.read_line(&mut header) {
                Ok(0) | Err(_) => break,
                Ok(_) if header.trim().is_empty() => break,
                Ok(_) => {
                    if let Some((name, value)) = header.split_once(':') {
                        if name.trim().eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        let _ = std::io::copy(
            &mut reader.by_ref().take(length as u64),
            &mut std::io::sink(),
        );
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or_default();
        let (provider, path) = provider_of(parts.next().unwrap_or_default());
        let call = format!("{method} {path}");
        REFUSED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(format!("{provider} API {call}"));
        let message = format!(
            "camerata test rig: this test called the {provider} API ({call}) while the model APIs \
             are pointed at a dead local address. A test that sets the API backend or saves a \
             provider key with a test value must be refused before any model call; that refusal \
             did not happen."
        );
        // Also on the test's own output: a caller that absorbs the refusal (a stage that carries
        // on without its model) still leaves the attempted call in the failing test's log.
        eprintln!("{message}");
        let body = serde_json::json!({
            "type": "error",
            "error": { "type": "permission_error", "message": message },
        })
        .to_string();
        let reply = format!(
            "HTTP/1.1 403 Forbidden\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
             connection: close\r\n\r\n{body}",
            body.len()
        );
        let mut stream = stream;
        let _ = stream.write_all(reply.as_bytes());
        let _ = stream.flush();
    }
}

#[cfg(test)]
#[path = "api_base_tests.rs"]
mod tests;
