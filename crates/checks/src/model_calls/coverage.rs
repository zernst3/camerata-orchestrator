//! What the extractor does not read or follow, in plain words: the AI coverage statement (#725)
//! prints this list under "Not covered" for every repository whose map was built. The module docs
//! of [`super`] describe the same limits; this is the one list a reader of the package sees, and
//! `tests/not_followed.rs` proves each line against the extractor.

/// Each kind of code or call the extractor does not read or follow, so a model call there has no
/// entry in the map.
pub const NOT_FOLLOWED: &[&str] = &[
    "code in languages other than JavaScript, TypeScript and Python",
    "calls to a model API made with plain HTTP to a host the provider table does not list, such as \
     a proxy",
    "the script blocks of .vue, .svelte and .astro files",
    "Jupyter notebook cells",
    "calls on a client imported from another file that name no model, because imports are not \
     followed",
    "test code and vendored or built code",
];
