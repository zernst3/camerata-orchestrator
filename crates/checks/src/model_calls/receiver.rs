//! The client a method is called on, for both languages: which SDK clients a receiver may hold
//! at the call, and what that settles about the call.

use camerata_ai_detect::provider_host_of;

use super::resolve;
use super::table::{Client, Sdk, Shape};
use crate::ai_app::inventory::{Fact, Operation};

/// The address a client or a provider factory is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BaseUrl {
    /// None: the library's own.
    Own,
    /// One that names a host of the provider table, with the provider that runs it: a model
    /// gateway is the provider of the calls sent through it.
    Host(&'static str),
    /// One the code does not settle, or a host the table does not know.
    NotShown,
}

impl BaseUrl {
    /// The address a settled literal names.
    pub(crate) fn of(url: &str) -> Self {
        provider_host_of(url)
            .and_then(|host| host.provider)
            .map_or(BaseUrl::NotShown, BaseUrl::Host)
    }
}

/// An SDK client the file constructs and stores (`client`, `this.client`, `self.client`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ClientBinding {
    pub(crate) sdk: &'static Sdk,
    pub(crate) client: &'static Client,
    /// The address the construction gives it.
    pub(crate) base_url: BaseUrl,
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
    /// Python: what an imported function (a lowercase name) returns, which the file does not
    /// show (the EM ruling on #998's design note). Alone it tells nothing, so the call is left
    /// to the shape rule; beside an SDK client it leaves the provider open, as [`Held::Other`]
    /// does.
    Unknown,
}

impl Held {
    /// The library a call on this receiver names, `None` for an object that is not an SDK's.
    fn library(&self) -> Option<&str> {
        match self {
            Held::Client(b) => Some(b.sdk.modules[0]),
            Held::Unlisted(u) => Some(&u.module),
            Held::Other | Held::Unknown => None,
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

/// Whether every object the receiver may hold is an unlisted class of a listed SDK or a value
/// the file does not show ([`Held::Unknown`]). When none of their rows has the method, the
/// receiver tells nothing and the call is left to the shape rule, as it was before those classes
/// were stored (round 1 review of PR 961).
pub(crate) fn only_unlisted(held: &[Held]) -> bool {
    !held.is_empty()
        && held
            .iter()
            .all(|h| matches!(h, Held::Unlisted(_) | Held::Unknown))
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
            Held::Other | Held::Unknown => Vec::new(),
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
    libraries.sort_unstable();
    libraries.dedup();
    let shape_refs: Vec<&Shape> = shapes.iter().map(|(_, s)| *s).collect();
    Some(MethodCall {
        sdk,
        shape,
        library: libraries.join(" or "),
        provider: provider_of(held),
        operation: resolve::shared_operation(&shape_refs),
    })
}

/// A call of a method the table does not list, as [`unlisted_method`] reads it.
pub(crate) struct UnlistedCall {
    /// The first SDK the receiver may hold; its own provider applies when nothing else does.
    pub(crate) sdk: &'static Sdk,
    /// Every library the receiver may hold, sorted (`anthropic or openai`).
    pub(crate) library: String,
    pub(crate) provider: Option<Fact<String>>,
    pub(crate) operation: Fact<Operation>,
}

/// A method the table does not list, called with a `model` key on a receiver that may hold an
/// SDK client (#998): the next endpoint an SDK adds, or one the table left out. It is listed
/// with the operation not determined, never dropped, as long as the receiver may hold an object
/// of a listed SDK. The caller checks the `model` key. `None` when the receiver may hold no
/// object of a listed SDK, or when `path` is empty (the receiver itself is called).
pub(crate) fn unlisted_method(held: &[Held], path: &str) -> Option<UnlistedCall> {
    if path.is_empty() {
        return None;
    }
    let sdk = held.iter().find_map(|h| match h {
        Held::Client(b) => Some(b.sdk),
        Held::Unlisted(u) => u.rows.first().copied(),
        Held::Other | Held::Unknown => None,
    })?;
    let mut libraries: Vec<&str> = held.iter().filter_map(Held::library).collect();
    libraries.sort_unstable();
    libraries.dedup();
    Some(UnlistedCall {
        sdk,
        library: libraries.join(" or "),
        provider: provider_of(held),
        operation: resolve::unlisted_method(path),
    })
}

/// Why the provider of a call on a receiver that may hold any of `held` is not the SDK's own,
/// or `None` when it is.
fn provider_of(held: &[Held]) -> Option<Fact<String>> {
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
    if held_libraries.len() > 1 {
        Some(resolve::several_sdks())
    } else if held
        .iter()
        .any(|h| matches!(h, Held::Other | Held::Unknown))
    {
        Some(resolve::client_or_other_object())
    } else if let Some(u) = unlisted {
        Some(resolve::unlisted_class(&u.class, &u.module))
    } else if let Some(hosted) = clients().find(|b| b.client.hosted) {
        Some(resolve::hosted_client(hosted.client.class))
    } else if clients().all(|b| b.base_url == BaseUrl::Own) {
        None
    } else {
        let mut addresses = clients().map(|b| b.base_url);
        let first = addresses.next();
        match first {
            Some(BaseUrl::Host(provider)) if addresses.all(|a| Some(a) == first) => {
                Some(resolve::provider(provider))
            }
            _ => Some(resolve::own_base_url()),
        }
    }
}
