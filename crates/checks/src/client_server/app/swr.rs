//! SWR: `useSWR(key, fetcher)` calls the fetcher with the key and keeps its answer.
//!
//! What else gets the answer stands in the settings, those of the call and those an app gives to
//! `SWRConfig` for all of them. Settings that are not known leave the list of fields open.

use super::kept::is_changed;
use super::{Caller, Gets};
use crate::client_server::syntax::module::is_function;
use crate::client_server::syntax::{plain_key, At, Program, Value};

/// The call `useSWR(key, fetcher)` or `useSWRMutation(key, fetcher)` as a call of the fetcher.
/// `shared` says whether the settings for all calls are known.
pub(super) fn caller(program: &Program<'_>, call: At, shared: bool) -> Option<(At, Caller)> {
    let module = program.module(call.file)?;
    let here = |node| At {
        file: call.file,
        node,
    };
    let function = module.tree.child(call.node, "function")?;
    let Value::Outside(outside) = program.value(here(function)) else {
        return None;
    };
    let is_swr =
        matches!(outside.specifier, "swr" | "swr/immutable" | "swr/mutation") && outside.is_main();
    if !is_swr {
        return None;
    }
    let arguments = module.arguments(call.node);
    let (Some(key), Some(fetcher)) = (arguments.first(), arguments.get(1)) else {
        return None;
    };
    let Value::Code(fetcher) = program.value(here(*fetcher)) else {
        return None;
    };
    let own = arguments
        .get(2)
        .is_none_or(|o| keep_the_answer(program, here(*o)));
    is_function(program.kind(fetcher)).then(|| {
        let caller = Caller {
            at: call,
            arguments: vec![here(*key)],
            gets: Gets::AsData {
                whole: shared && own,
            },
        };
        (fetcher, caller)
    })
}

/// Whether every setting is one that neither gets the answer nor puts another in its place.
fn keep_the_answer(program: &Program<'_>, settings: At) -> bool {
    let Some(module) = program.module(settings.file) else {
        return false;
    };
    let node = module.bare(settings.node);
    let object = match program.value(At { node, ..settings }) {
        Value::Code(object) if program.kind(object) == "object" => object,
        Value::Absent => return true,
        _ => return false,
    };
    if object.node != node && is_changed(program, settings, None) {
        return false;
    }
    let Some(module) = program.module(object.file) else {
        return false;
    };
    let tree = &module.tree;
    let known = |member| match tree.kind(member) {
        "pair" => tree.child(member, "key").is_some_and(|key| {
            !tree.is(key, "computed_property_name") && is_harmless(plain_key(tree.text(key)))
        }),
        "method_definition" => tree
            .child(member, "name")
            .is_some_and(|name| is_harmless(plain_key(tree.text(name)))),
        "shorthand_property_identifier" => is_harmless(tree.text(member)),
        _ => false,
    };
    tree.children(object.node).all(known)
}

/// The settings of SWR that say when it asks again, and those that only see an error. Not here:
/// `onSuccess`, `use`, `fallback`, `fallbackData`, `provider`, `compare`, `populateCache` and
/// `optimisticData`.
fn is_harmless(key: &str) -> bool {
    matches!(
        key,
        "refreshInterval"
            | "refreshWhenHidden"
            | "refreshWhenOffline"
            | "dedupingInterval"
            | "focusThrottleInterval"
            | "loadingTimeout"
            | "revalidateIfStale"
            | "revalidateOnFocus"
            | "revalidateOnMount"
            | "revalidateOnReconnect"
            | "revalidate"
            | "shouldRetryOnError"
            | "errorRetryCount"
            | "errorRetryInterval"
            | "keepPreviousData"
            | "suspense"
            | "isPaused"
            | "throwOnError"
            | "fetcher"
            | "onError"
            | "onErrorRetry"
            | "onLoadingSlow"
            | "onDiscarded"
    )
}

/// Whether every `SWRConfig` of the app is an element whose settings are known.
pub(super) fn is_set_up_plainly(program: &Program<'_>) -> bool {
    program.files().all(|(file, module)| {
        if !module.specifiers().contains(&"swr") {
            return true;
        }
        let tree = &module.tree;
        let is_config = |node| {
            matches!(program.value(At { file, node }), Value::Outside(o)
                if o.specifier == "swr" && o.path.last() == Some(&"SWRConfig"))
        };
        tree.subtree(tree.root()).all(|node| {
            let whole = match tree.kind(node) {
                "identifier" => !tree.is(tree.parent(node), "member_expression"),
                "member_expression" => true,
                _ => return true,
            };
            if !whole || !is_config(node) {
                return true;
            }
            let up = tree.parent(node);
            match tree.kind(up) {
                "import_specifier" | "jsx_closing_element" => true,
                "jsx_opening_element" | "jsx_self_closing_element" => tree
                    .children(up)
                    .filter(|part| Some(*part) != tree.child(up, "name"))
                    .all(|part| {
                        let value = tree.children(part).last();
                        let value = value.filter(|v| tree.is(*v, "jsx_expression"));
                        let settings = value.and_then(|v| tree.children(v).next());
                        tree.is(part, "jsx_attribute")
                            && settings
                                .is_some_and(|node| keep_the_answer(program, At { file, node }))
                    }),
                _ => false,
            }
        })
    })
}
