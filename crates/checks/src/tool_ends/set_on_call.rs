//! Words for the code that runs a tool of a library itself, with fields of its own in the call: see
//! `python/set_on_call.rs` and `ecma/set_on_call.rs`.

/// Methods that run a tool with the arguments they get.
pub(super) const RUNS: &[&str] = &[
    "invoke",
    "ainvoke",
    "run",
    "arun",
    "_run",
    "_arun",
    "call",
    "acall",
    "_call",
    "execute",
    "func",
    "coroutine",
    "handler",
];
/// Keys that only a record of a call that has run already has.
pub(super) const RESULTS: &[&str] = &["result", "output"];
/// Keys under which a tool call has its arguments.
pub(super) const ARGUMENTS: &[&str] = &["args", "arguments", "input"];
