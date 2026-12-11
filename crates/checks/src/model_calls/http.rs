//! Plain HTTP calls to a model API with no SDK (#723): the rules both languages share.
//!
//! A string literal in product code that names a host from the reviewed provider table
//! (`camerata_ai_detect::provider_host_of`, the table stack detection arms the `ai-app` domain on)
//! is a model call the map must list. Each language reader ([`super::http_ecma`],
//! [`super::http_python`]) follows the literal to where the code uses it:
//!
//! - **A request** it reads (`fetch`, axios, ky, got and ofetch; `requests`, `httpx`, `aiohttp`
//!   and `urllib`): one entry at the request, with the HTTP client as its library, the provider
//!   the host names and the model id the request body names under `model`.
//! - **An HTTP client instance** made with the host as its base URL (`axios.create`,
//!   `httpx.Client(base_url=...)`): one entry at the instance, its kind and model not determined,
//!   because the requests made on it are not followed.
//! - **An SDK client** given the host as its base URL: nothing here, since the SDK table reads
//!   that client's calls.
//! - **Any other call** it is passed to (a helper from another file): one entry at that call, its
//!   library [`super::PLAIN_HTTP`], with the reason.
//! - **Nowhere** the file shows (an exported constant, a config value): one entry at the literal,
//!   library [`super::PLAIN_HTTP`], with the reason.
//!
//! Recall first: a host the reader cannot follow to a request is never dropped. The kind of call
//! is not determined on any plain HTTP entry: no reviewed table maps a provider's URL paths to
//! kinds yet, so the reason says so rather than guessing from the path.

use camerata_ai_detect::ProviderHost;

use super::resolve;
use super::Recognized;
use crate::ai_app::inventory::{Fact, ModelId, Operation};

/// How a host literal reached the call an entry sits at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reached {
    /// An HTTP client instance made with the host as its base URL.
    Instance,
    /// A call the reader does not read as a request; the callee as written.
    Unread,
}

/// The provider fact a host gives.
pub(super) fn provider(hosts: &[ProviderHost]) -> Fact<String> {
    let mut providers: Vec<Option<&str>> = hosts.iter().map(|h| h.provider).collect();
    providers.sort();
    providers.dedup();
    match providers.as_slice() {
        [Some(name)] => resolve::provider(name),
        [None] => resolve::provider_not_determined(format!(
            "the host `{}` is the customer's own cloud deployment, which serves models of more \
             than one provider, so the provider is not settled by the code",
            hosts.first().map(|h| h.host.as_str()).unwrap_or_default()
        )),
        _ => resolve::provider_not_determined(
            "the request goes to one of more than one model API host, chosen when the code runs, \
             so the provider is not determined",
        ),
    }
}

/// The hosts as a reason names them: `api.openai.com`, or several joined with "or".
fn shown(hosts: &[ProviderHost]) -> String {
    let mut names: Vec<&str> = hosts.iter().map(|h| h.host.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    names
        .iter()
        .map(|h| format!("`{h}`"))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// The kind of a request the reader reads: never determined, with the reason.
pub(super) fn request_operation(hosts: &[ProviderHost]) -> Fact<Operation> {
    Fact::not_determined(resolve::because(format!(
        "a plain HTTP call to the model API at {}: the kind of call is read from SDK methods \
         only, and no reviewed table maps this provider's URL paths to kinds yet",
        shown(hosts)
    )))
}

/// The kind and model of an entry the reader could not follow to a request it reads.
pub(super) fn unfollowed(
    reached: Reached,
    callee: &str,
    hosts: &[ProviderHost],
) -> (Fact<Operation>, ModelId) {
    let hosts = shown(hosts);
    let why = match reached {
        Reached::Instance => format!(
            "the requests go through the HTTP client instance this call makes with the model API \
             host {hosts}, and calls on the instance are not followed"
        ),
        Reached::Unread => format!(
            "the model API host {hosts} is passed to `{callee}`, which this extractor does not \
             read as a request"
        ),
    };
    (
        Fact::not_determined(resolve::because(format!(
            "{why}, so the kind of call is not determined"
        ))),
        resolve::not_determined(format!("{why}, so the model id is not determined")),
    )
}

/// The kind and model of a host no request in the file is shown using.
pub(super) fn not_shown(hosts: &[ProviderHost]) -> (Fact<Operation>, ModelId) {
    let why = format!(
        "the code names the model API host {} here, but the request that uses it is not shown \
         in this file",
        shown(hosts)
    );
    (
        Fact::not_determined(resolve::because(format!(
            "{why}, so the call is listed at the host and its kind is not determined"
        ))),
        resolve::not_determined(format!("{why}, so the model id is not determined")),
    )
}

/// A request that sends no body the code shows.
pub(super) fn no_body() -> ModelId {
    resolve::not_determined(
        "the request has no body the code shows, so no model id is read from it",
    )
}

/// A request body that names no `model` key.
pub(super) fn no_model_key() -> ModelId {
    resolve::not_determined(
        "the request body names no `model` key, so the model id is not determined (a model named \
         in the URL path is not read)",
    )
}

/// A request body that is not an object or dict the code shows (a string, a parameter).
pub(super) fn body_not_shown() -> ModelId {
    resolve::not_determined(
        "the request body is not an object the code shows at the call, so the model id in it is \
         not determined",
    )
}

/// The language reader's entries added to the SDK reader's, without a second entry at a place the
/// SDK reader already listed.
pub(super) fn merge(mut sdk: Vec<Recognized>, http: Vec<Recognized>) -> Vec<Recognized> {
    let taken: Vec<(u32, u32)> = sdk.iter().map(|r| (r.line, r.column)).collect();
    sdk.extend(
        http.into_iter()
            .filter(|r| !taken.contains(&(r.line, r.column))),
    );
    sdk
}
