//! Where a call runs and what reaches it: the runtime (browser, server or edge function) and
//! the endpoints that trigger it. Read by the browser check (#371) and the caller check
//! (#726). No extractor story owns these facts yet, so they stay not determined until one does.

use super::fact::{Fact, Traced};
use super::identity::LineRef;
use serde::{Deserialize, Serialize};

/// Where and on whose request a call runs. A fact missing from an older map reads as not
/// extracted.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct CallContext {
    /// The runtime the call's file runs in.
    pub runtime: Fact<Runtime>,
    /// Every endpoint or function that triggers the call. A call in a shared helper lists each
    /// endpoint that reaches it, so a route with a caller check and one without are both on
    /// record. Complete and empty means the code shows no endpoint reaches the call (a batch
    /// job, a script).
    pub entrypoint: Traced<Entrypoint>,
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
    #[serde(default)]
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
