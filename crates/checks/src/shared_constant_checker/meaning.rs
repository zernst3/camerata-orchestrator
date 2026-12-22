//! What a place says about the meaning of a value. The rule asserts a fault only for the same
//! value with the same meaning; equal values that may be equal by chance are "not determined".
//! So a fault needs two places that name the same kind of thing: a queue, a channel, an event, a
//! bucket, a flag, a cache key or an analytics event. Anything else is held for review.

use super::Shape;
use crate::clone_rules::split_words;
use crate::extract::LiteralCtx;

/// The kinds of thing a place names, one bit each. A generic word (`publish`, `topic`) sets two.
pub(super) type Kinds = u8;

const QUEUE: Kinds = 1;
const EVENT: Kinds = 2;
const BUCKET: Kinds = 4;
const FLAG: Kinds = 8;
const CACHE: Kinds = 16;
const ANALYTICS: Kinds = 32;

const KIND_WORDS: &[(Kinds, &[&str])] = &[
    (
        QUEUE,
        &[
            "queue", "queues", "enqueue", "job", "jobs", "worker", "consumer", "producer",
            "consume", "pull",
        ],
    ),
    (
        EVENT,
        &[
            "event", "events", "emit", "emitter", "dispatch", "listen", "on", "once", "off",
        ],
    ),
    (
        QUEUE | EVENT,
        &[
            "publish",
            "subscribe",
            "unsubscribe",
            "topic",
            "topics",
            "channel",
            "channels",
            "send",
            "broadcast",
        ],
    ),
    (BUCKET, &["bucket", "buckets", "storage"]),
    (
        FLAG,
        &["flag", "flags", "feature", "features", "experiment"],
    ),
    (CACHE, &["cache", "redis"]),
    (ANALYTICS, &["track", "capture", "analytics"]),
];

/// The kinds of thing `ctx` names: by the call that receives the value, the key it is the value
/// of, or the constant that holds it.
pub(super) fn kinds_named(ctx: &LiteralCtx) -> Kinds {
    let mut kinds = 0;
    for name in [
        ctx.callee_chain.as_deref(),
        ctx.value_of_key.as_deref(),
        ctx.module_const.as_ref().map(|c| c.name.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        let words: Vec<String> = name
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .flat_map(split_words)
            .collect();
        for (kind, list) in KIND_WORDS {
            if words.iter().any(|w| list.contains(&w.as_str())) {
                kinds |= kind;
            }
        }
    }
    kinds
}

/// The one kind that the most of `places` name, when at least two do.
pub(super) fn shared_kind(places: &[Kinds]) -> Option<Kinds> {
    [QUEUE, EVENT, BUCKET, FLAG, CACHE, ANALYTICS]
        .into_iter()
        .map(|kind| (places.iter().filter(|p| **p & kind != 0).count(), kind))
        .filter(|(count, _)| *count >= 2)
        // The first of equals, so the answer does not depend on the order of the files.
        .max_by_key(|(count, kind)| (*count, std::cmp::Reverse(*kind)))
        .map(|(_, kind)| kind)
}

/// Keys of an object whose value is a link, a redirect, a request or a matcher.
const ROUTE_KEYS: &[&str] = &[
    "href",
    "to",
    "path",
    "pathname",
    "url",
    "uri",
    "route",
    "link",
    "matcher",
    "source",
    "destination",
    "redirect",
    "redirectTo",
    "endpoint",
];

/// Calls of a client-side data library that take a query key.
const QUERY_KEY_CALLEES: &[&str] = &[
    "useQuery",
    "useInfiniteQuery",
    "useSuspenseQuery",
    "useMutation",
    "useSWR",
    "useSWRMutation",
    "useSWRInfinite",
    "invalidateQueries",
    "refetchQueries",
    "removeQueries",
    "cancelQueries",
    "resetQueries",
    "prefetchQuery",
    "fetchQuery",
    "ensureQueryData",
    "getQueryData",
    "getQueriesData",
    "setQueryData",
    "setQueriesData",
];

/// Calls that name a table or a function of a database.
const TABLE_CALLEES: &[&str] = &["from", "table", "rpc", "schema"];

/// Calls that turn their literals into a type, and calls whose library types them.
const TYPE_CALLEES: &[&str] = &[
    "enum",
    "nativeEnum",
    "literal",
    "picklist",
    "pgEnum",
    "mysqlEnum",
    "TRPCError",
];

/// Parts of a file path or of a call that point at an outside service, whose event names are not
/// the app's to define.
const OUTSIDE_SERVICES: &[&str] = &["webhook", "stripe", "shopify", "paddle", "github"];

/// Whether the rule calls the value correct in this place, whatever other places hold.
pub(super) fn is_correct_here(shape: Shape, ctx: &LiteralCtx) -> bool {
    let callee = ctx.callee.as_deref().unwrap_or("");
    let chain = ctx.callee_chain.as_deref().unwrap_or("");
    let key = ctx.value_of_key.as_deref().unwrap_or("");
    match shape {
        // A route in a link, a redirect, a request or a matcher, and the table that lists routes.
        // What stays is a path whose use the place does not show.
        Shape::Route => {
            ctx.jsx_attr.is_some()
                || ctx.callee.is_some()
                || ctx.attribute
                || ctx.compared
                || ctx.module_const.is_some()
                || ROUTE_KEYS.contains(&key)
        }
        Shape::Token | Shape::ScreamingSnake => {
            matches!(key, "queryKey" | "mutationKey")
                || QUERY_KEY_CALLEES.contains(&callee)
                || (TABLE_CALLEES.contains(&callee) && !chain.contains("storage"))
                // An edge function called by its name: a request.
                || (callee == "invoke" && chain.contains("functions"))
        }
        Shape::Rate => false,
    }
}

/// Whether this place makes the value a member of a type.
pub(super) fn is_typed_here(ctx: &LiteralCtx) -> bool {
    ctx.type_position
        || ctx
            .callee
            .as_deref()
            .is_some_and(|c| TYPE_CALLEES.contains(&c))
}

/// Whether the place handles the events of an outside service.
pub(super) fn names_an_outside_service(file: &str, ctx: &LiteralCtx) -> bool {
    let holds = |text: &str| {
        let lower = text.to_ascii_lowercase();
        OUTSIDE_SERVICES.iter().any(|s| lower.contains(s))
    };
    holds(file) || ctx.callee_chain.as_deref().is_some_and(holds)
}
