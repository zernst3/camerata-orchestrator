//! The client a method is called on, for both languages: which SDK clients a receiver may hold
//! at the call, and what that settles about the call.

use super::resolve;
use super::table::{Client, Sdk, Shape};
use crate::ai_app::inventory::{Fact, Operation};

/// An SDK client the file constructs and stores (`client`, `this.client`, `self.client`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClientBinding {
    pub(crate) sdk: &'static Sdk,
    pub(crate) client: &'static Client,
    /// The construction sets its own base URL.
    pub(crate) base_url: bool,
}

/// A method call on a receiver, as the table reads it.
pub(crate) struct MethodCall {
    /// The first SDK whose client the receiver may hold and that has the method; its row says
    /// where the model id sits.
    pub(crate) sdk: &'static Sdk,
    pub(crate) shape: &'static Shape,
    /// Every library whose client has the method, sorted (`anthropic or openai`).
    pub(crate) library: String,
    /// `None` when the provider is the SDK's own; otherwise the reason it is not determined.
    pub(crate) provider: Option<Fact<String>>,
    pub(crate) operation: Fact<Operation>,
}

/// The call of the method `path` on a receiver that may hold any of `bindings` at the call:
/// several when the code stores different clients in one variable with the same scope
/// (`if a: client = OpenAI() else: client = Anthropic()`). `None` in `bindings` is a
/// construction of something that is not an SDK client.
///
/// The call is recognized when any binding's SDK has the method. When the bindings are not all
/// clients of one SDK, the provider is not determined, and the entry names every library whose
/// client has the method: the call is never dropped because one of the clients lacks it.
pub(crate) fn method_on(bindings: &[Option<ClientBinding>], path: &str) -> Option<MethodCall> {
    let matching: Vec<(ClientBinding, &'static Shape)> = bindings
        .iter()
        .flatten()
        .filter_map(|b| {
            b.sdk
                .methods
                .iter()
                .find(|m| m.name == path)
                .map(|shape| (*b, shape))
        })
        .collect();
    let (first, shape) = *matching.first()?;
    let several = bindings
        .iter()
        .flatten()
        .any(|b| b.sdk.modules[0] != first.sdk.modules[0]);
    let provider = if several {
        Some(resolve::several_sdks())
    } else if bindings.iter().any(Option::is_none) {
        Some(resolve::client_or_other_object())
    } else if let Some(hosted) = bindings.iter().flatten().find(|b| b.client.hosted) {
        Some(resolve::hosted_client(hosted.client.class))
    } else if bindings.iter().flatten().any(|b| b.base_url) {
        Some(resolve::own_base_url())
    } else {
        None
    };
    let mut libraries: Vec<&str> = matching.iter().map(|(b, _)| b.sdk.modules[0]).collect();
    libraries.sort_unstable();
    libraries.dedup();
    let shapes: Vec<&Shape> = matching.iter().map(|(_, s)| *s).collect();
    Some(MethodCall {
        sdk: first.sdk,
        shape,
        library: libraries.join(" or "),
        provider,
        operation: resolve::shared_operation(&shapes),
    })
}
