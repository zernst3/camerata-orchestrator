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

/// A class imported from a module a table row lists, or from a listed vendor's npm scope, that
/// the table does not list (`AnthropicNext` from `@anthropic-ai/sdk`): the next client an SDK
/// adds. Its methods are read against the rows of its own vendor (#872).
#[derive(Debug, Clone)]
pub(crate) struct UnlistedClass {
    /// The class as the code names it at the import.
    pub(crate) class: String,
    /// The module it is imported from, as imported: the library the entry shows.
    pub(crate) module: String,
    /// The table rows of that module, or of its npm scope when no row lists the module itself.
    pub(crate) rows: Vec<&'static Sdk>,
}

/// What a stored construction may hold.
#[derive(Debug, Clone)]
pub(crate) enum Held {
    /// A client the table lists.
    Client(ClientBinding),
    /// A class of a listed SDK that the table does not list.
    Unlisted(UnlistedClass),
    /// An imported class that is not an SDK's: its methods are known not to be model calls.
    Other,
}

impl Held {
    /// The library a call on this receiver names, `None` for an object that is not an SDK's.
    fn library(&self) -> Option<&str> {
        match self {
            Held::Client(b) => Some(b.sdk.modules[0]),
            Held::Unlisted(u) => Some(&u.module),
            Held::Other => None,
        }
    }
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

/// Whether every object the receiver may hold is an unlisted class of a listed SDK. When none
/// of their rows has the method, the receiver tells nothing and the call is left to the shape
/// rule, as it was before those classes were stored (round 1 review of PR 961).
pub(crate) fn only_unlisted(held: &[Held]) -> bool {
    !held.is_empty() && held.iter().all(|h| matches!(h, Held::Unlisted(_)))
}

/// The call of the method `path` on a receiver that may hold any of `held` at the call: several
/// when the code stores different clients in one variable with the same scope (`if a: client =
/// OpenAI() else: client = Anthropic()`).
///
/// The call is recognized when any listed client has the method, or when an unlisted class of a
/// listed SDK may hold it and a row of that SDK's vendor has a method of that path. When the
/// receiver may hold more than one library, or an object that is not a listed client, the
/// provider is not determined, and the entry names every library whose client may have the
/// method: the call is never dropped because one of the objects lacks it.
pub(crate) fn method_on(held: &[Held], path: &str) -> Option<MethodCall> {
    let mut libraries: Vec<&str> = Vec::new();
    let mut shapes: Vec<(&'static Sdk, &'static Shape)> = Vec::new();
    for h in held {
        let found: Vec<(&'static Sdk, &'static Shape)> = match h {
            Held::Client(b) => b
                .sdk
                .methods
                .iter()
                .find(|m| m.name == path)
                .map(|shape| (b.sdk, shape))
                .into_iter()
                .collect(),
            Held::Unlisted(u) => u
                .rows
                .iter()
                .flat_map(|sdk| sdk.methods.iter().map(move |m| (*sdk, m)))
                .filter(|(_, m)| m.name == path)
                .collect(),
            Held::Other => Vec::new(),
        };
        if !found.is_empty() {
            libraries.extend(h.library());
        }
        shapes.extend(found);
    }
    // A listed client's row says where the model sits, ahead of a row read for an unlisted class.
    let listed_first = held.iter().find_map(|h| match h {
        Held::Client(b) => b
            .sdk
            .methods
            .iter()
            .find(|m| m.name == path)
            .map(|shape| (b.sdk, shape)),
        _ => None,
    });
    let (sdk, shape) = listed_first.or_else(|| shapes.first().copied())?;
    let mut held_libraries: Vec<&str> = held.iter().filter_map(Held::library).collect();
    held_libraries.sort_unstable();
    held_libraries.dedup();
    let unlisted = held.iter().find_map(|h| match h {
        Held::Unlisted(u) => Some(u),
        _ => None,
    });
    let clients = || {
        held.iter().filter_map(|h| match h {
            Held::Client(b) => Some(b),
            _ => None,
        })
    };
    let provider = if held_libraries.len() > 1 {
        Some(resolve::several_sdks())
    } else if held.iter().any(|h| matches!(h, Held::Other)) {
        Some(resolve::client_or_other_object())
    } else if let Some(u) = unlisted {
        Some(resolve::unlisted_class(&u.class, &u.module))
    } else if let Some(hosted) = clients().find(|b| b.client.hosted) {
        Some(resolve::hosted_client(hosted.client.class))
    } else if clients().any(|b| b.base_url) {
        Some(resolve::own_base_url())
    } else {
        None
    };
    libraries.sort_unstable();
    libraries.dedup();
    let shape_refs: Vec<&Shape> = shapes.iter().map(|(_, s)| *s).collect();
    Some(MethodCall {
        sdk,
        shape,
        library: libraries.join(" or "),
        provider,
        operation: resolve::shared_operation(&shape_refs),
    })
}
