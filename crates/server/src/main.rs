//! Entry point for the camerata BFF. Binds the Axum app and serves until killed.
//!
//! Run it with:
//!     cargo run -p camerata-server
//! Override the bind address with CAMERATA_SERVER_ADDR (default 127.0.0.1:8787). It takes no
//! arguments: everything is set through the environment.

use tracing_subscriber::EnvFilter;

/// Install the process-global `tracing` subscriber, once (Phase H1 foundation).
///
/// Writes to STDERR — this process's stdout is not a stdio protocol channel like the
/// gateway's, but keeping BOTH binaries on the same "logs go to stderr" convention
/// means a shared log-tailing setup works uniformly across both.
///
/// Filter precedence: `CAMERATA_LOG` env var, then the conventional `RUST_LOG`, then
/// a hardcoded `"info"` default. Uses `try_init()` (not `init()`) so a double-init —
/// e.g. this binary embedding another crate that also installs a subscriber, or a
/// test harness that calls `main()` twice — is a silent no-op instead of a panic.
fn init_tracing() {
    let filter = EnvFilter::try_from_env("CAMERATA_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .try_init();
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Before anything is read or locked: who asks for something else, such as a test program's
    // `--list`, did not mean to start a server on the data folder of this machine.
    if let Some(argument) = std::env::args_os().nth(1) {
        eprintln!(
            "camerata-server: unknown argument {argument:?}. It takes none and was not started. Set \
             CAMERATA_SERVER_ADDR and CAMERATA_DATA_DIR in the environment instead."
        );
        std::process::exit(2);
    }
    camerata_server::crash_text::keep_off_the_console();
    init_tracing();
    // Auto-load the gitignored .env (standalone-server path), the documented names only.
    let from_file = dotenvy::dotenv_iter().into_iter().flatten();
    let (allowed, left_out) =
        camerata_api_types::env_file::documented_part(from_file.map_while(Result::ok));
    let _ = dotenvy::from_read(allowed.as_bytes());
    if let Some(message) = camerata_api_types::env_file::left_out_message(left_out) {
        eprintln!("{message}");
    }
    let addr =
        std::env::var("CAMERATA_SERVER_ADDR").unwrap_or_else(|_| "127.0.0.1:8787".to_string());
    camerata_server::serve(&addr).await
}
