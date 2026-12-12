//! Hand-made AI maps for the check tests: the lane plan on #369 builds each check against map
//! fixtures, so a check is proven on the facts it reads before the extractor that fills them
//! lands. Made-up paths and names only.

use crate::ai_app::inventory::{
    AiInventory, CallSite, DataHint, DataInput, Entrypoint, EntrypointKind, Fact, Found,
    InputSource, Language, LineRef, Location, Reason, RepoPath, Runtime, Scope, Traced,
};

/// A path in the map.
pub(crate) fn path(p: &str) -> RepoPath {
    RepoPath::new(p).unwrap()
}

/// A line in the map.
pub(crate) fn line_ref(file: &str, line: u32) -> LineRef {
    LineRef {
        file: path(file),
        line,
    }
}

/// A reason for a fact the code does not settle.
pub(crate) fn reason(text: &str) -> Reason {
    Reason::new(text).unwrap()
}

/// A call site at `file:line`, every fact not extracted, run on a server.
pub(crate) fn call(file: &str, line: u32) -> CallSite {
    let mut site = CallSite::new(
        Location {
            file: path(file),
            line,
            column: 3,
            scope: Scope::function(vec!["handler".to_string()]),
        },
        Language::TypeScript,
        "openai",
    );
    site.context.runtime = Fact::determined(Runtime::Server);
    site
}

/// An endpoint declared at `file:line` with the given caller check.
pub(crate) fn endpoint(
    kind: EntrypointKind,
    file: &str,
    line: u32,
    caller_check: Fact<bool>,
) -> Entrypoint {
    Entrypoint {
        kind,
        at: line_ref(file, line),
        caller_check,
    }
}

/// An input reaching a call, hinted as personal data when `personal` is true.
pub(crate) fn input(name: &str, file: &str, line: u32, personal: bool) -> DataInput {
    DataInput {
        source: InputSource::RequestField,
        name: name.to_string(),
        at: line_ref(file, line),
        hint: personal.then_some(DataHint::NameSuggestsPersonalData),
    }
}

/// The complete list of `items`.
pub(crate) fn complete<T>(items: Vec<T>) -> Traced<T> {
    Traced::complete(items)
}

/// The map of these call sites, with ids assigned.
pub(crate) fn map_of(call_sites: Vec<CallSite>) -> AiInventory {
    AiInventory::build(Found {
        call_sites,
        vector_stores: Vec::new(),
        unread: Vec::new(),
    })
}

/// The repository's files as the checks read them.
pub(crate) fn files(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(p, c)| (p.to_string(), c.to_string()))
        .collect()
}
