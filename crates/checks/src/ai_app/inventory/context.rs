//! Where a call runs and what reaches it: the runtime (browser, server, edge function or worker)
//! and the endpoints that trigger it. Read by the browser check (#371) and the caller check
//! (#726). #786 fills them (`ai_app::extractors::call_context`): the runtime today, the
//! endpoints in its next part.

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
    /// Shipped to and run in a visitor's browser.
    #[serde(rename = "browser")]
    Browser,
    /// Run on a machine the product's owner runs: a web server, an API route, a script.
    #[serde(rename = "server")]
    Server,
    /// Run in an edge function (Supabase or Netlify functions).
    #[serde(rename = "edge function")]
    EdgeFunction,
    /// Run as a background job off the request path: a queue worker (BullMQ, Celery,
    /// Dramatiq). Server side, like [`Runtime::Server`], but no request reaches it directly.
    #[serde(rename = "worker")]
    Worker,
}

impl Runtime {
    /// Whether code in this runtime runs on the product owner's side, never in a browser.
    pub fn is_server_side(self) -> bool {
        !matches!(self, Runtime::Browser)
    }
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
