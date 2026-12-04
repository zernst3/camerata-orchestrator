//! Where a call runs and what reaches it: the runtime (browser, server or edge function) and
//! the endpoint that triggers it. Read by the browser check (#371) and the caller check
//! (#726). No extractor story owns these facts yet, so they stay not determined until one does.

use super::fact::Fact;
use super::identity::LineRef;
use serde::{Deserialize, Serialize};

/// Where and on whose request a call runs.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CallContext {
    /// The runtime the call's file runs in.
    pub runtime: Fact<Runtime>,
    /// The endpoint or function that triggers the call. Determined as `null` when the code
    /// shows no endpoint reaches it (a batch job, a script).
    pub entrypoint: Fact<Option<Entrypoint>>,
}

/// The runtime a file runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Runtime {
    #[serde(rename = "browser")]
    Browser,
    #[serde(rename = "server")]
    Server,
    #[serde(rename = "edge function")]
    EdgeFunction,
}

/// An endpoint or function that triggers a call.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Entrypoint {
    pub kind: EntrypointKind,
    /// Where the endpoint is declared.
    pub at: LineRef,
    /// Whether the endpoint checks who the caller is (a verified session or token, not only a
    /// client-supplied id) before the call.
    pub caller_check: Fact<bool>,
}

/// The kinds of entrypoint the map tells apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EntrypointKind {
    #[serde(rename = "HTTP route")]
    HttpRoute,
    #[serde(rename = "edge function")]
    EdgeFunction,
}
