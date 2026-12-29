//! Packages that keep cookies, browser storage or a cache. The functions that take a key are read
//! in [`KEPT_BY`]; every other package is named, because it may be the other end of a key.
//!
//! Read on 2026-12-29 in the type files: `usehooks-ts` 3.1.1, `react-use` 17.6.1,
//! `@uidotdev/usehooks` 2.4.1, `cookie` 2.0.1, `@vueuse/core` 15.1.0, `jotai` 3.1.1, `cookies-next` 6.2.0,
//! `nookies` 2.5.2, `react-cookie` 8.1.2, `universal-cookie` 8.1.2, `hono` 5.0.6, `next-themes`
//! 0.4.6, `zustand` 5.1.1 and `ahooks` 3.11.0.

use super::form::{Act, Hides, Store};

/// Packages that are not read, with what they may hide.
const NOT_READ: &[(&str, Hides)] = &[
    ("http.cookies", Hides::Store(Store::Cookie)),
    // They give their own cookies their own names.
    ("itsdangerous", Hides::Nothing),
    ("express-session", Hides::Nothing),
    ("cookie-session", Hides::Nothing),
    ("iron-session", Hides::Nothing),
    ("next-auth", Hides::Nothing),
    ("starlette.middleware.sessions", Hides::Nothing),
    // Browser storage.
    ("store2", Hides::Store(Store::Local)),
    ("redux-persist", Hides::Store(Store::Local)),
    ("pinia-plugin-persistedstate", Hides::Store(Store::Local)),
    // Neither a cookie nor one of the two stores.
    ("localforage", Hides::Nothing),
    ("idb-keyval", Hides::Nothing),
    ("redis", Hides::Nothing),
    ("ioredis", Hides::Nothing),
    ("@upstash/redis", Hides::Nothing),
    ("@vercel/kv", Hides::Nothing),
    ("node-cache", Hides::Nothing),
    ("django.core.cache", Hides::Nothing),
    ("cachetools", Hides::Nothing),
    ("diskcache", Hides::Nothing),
];

/// The package of the list that the module `path` belongs to.
pub(super) fn not_read(path: &str) -> Option<(&'static str, Hides)> {
    NOT_READ
        .iter()
        .find(|(known, _)| is_of(path, known))
        .copied()
}

fn is_of(path: &str, package: &str) -> bool {
    path.strip_prefix(package)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '.']))
}

pub(super) fn reason(package: &str) -> String {
    format!("keys that the package `{package}` keeps")
}

/// Where a function takes its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyAt {
    Argument(usize),
    /// Under this name in the options at this place, which may hold another store under
    /// `storage`.
    Option(usize, &'static str),
}

/// A function of a package that keeps a value under a key.
#[derive(Debug, Clone, Copy)]
pub(super) struct Keeper {
    package: &'static str,
    function: &'static str,
    pub(super) store: Store,
    pub(super) acts: &'static [Act],
    pub(super) key: KeyAt,
}

const BOTH: &[Act] = &[Act::Write, Act::Read];

const fn keeper(
    package: &'static str,
    function: &'static str,
    store: Store,
    acts: &'static [Act],
    key: usize,
) -> Keeper {
    Keeper {
        package,
        function,
        store,
        acts,
        key: KeyAt::Argument(key),
    }
}

const KEPT_BY: &[Keeper] = &[
    keeper("usehooks-ts", "useLocalStorage", Store::Local, BOTH, 0),
    keeper("usehooks-ts", "useSessionStorage", Store::Session, BOTH, 0),
    keeper(
        "usehooks-ts",
        "useReadLocalStorage",
        Store::Local,
        &[Act::Read],
        0,
    ),
    keeper("react-use", "useLocalStorage", Store::Local, BOTH, 0),
    keeper("react-use", "useSessionStorage", Store::Session, BOTH, 0),
    keeper("react-use", "useCookie", Store::Cookie, BOTH, 0),
    keeper(
        "@uidotdev/usehooks",
        "useLocalStorage",
        Store::Local,
        BOTH,
        0,
    ),
    keeper(
        "@uidotdev/usehooks",
        "useSessionStorage",
        Store::Session,
        BOTH,
        0,
    ),
    keeper("ahooks", "useLocalStorageState", Store::Local, BOTH, 0),
    keeper("ahooks", "useSessionStorageState", Store::Session, BOTH, 0),
    keeper("@vueuse/core", "useLocalStorage", Store::Local, BOTH, 0),
    keeper("@vueuse/core", "useSessionStorage", Store::Session, BOTH, 0),
    keeper("@vueuse/core", "useStorage", Store::Local, BOTH, 0),
    keeper("jotai", "atomWithStorage", Store::Local, BOTH, 0),
    Keeper {
        package: "zustand",
        function: "persist",
        store: Store::Local,
        acts: BOTH,
        key: KeyAt::Option(1, "name"),
    },
    keeper("cookies-next", "getCookie", Store::Cookie, &[Act::Read], 0),
    keeper("cookies-next", "hasCookie", Store::Cookie, &[Act::Read], 0),
    keeper("cookies-next", "setCookie", Store::Cookie, &[Act::Write], 0),
    keeper(
        "cookies-next",
        "deleteCookie",
        Store::Cookie,
        &[Act::Remove],
        0,
    ),
    keeper("cookie", "serialize", Store::Cookie, &[Act::Write], 0),
    keeper("nookies", "setCookie", Store::Cookie, &[Act::Write], 1),
    keeper("nookies", "destroyCookie", Store::Cookie, &[Act::Remove], 1),
    keeper("hono", "getCookie", Store::Cookie, &[Act::Read], 1),
    keeper("hono", "getSignedCookie", Store::Cookie, &[Act::Read], 2),
    keeper("hono", "setCookie", Store::Cookie, &[Act::Write], 1),
    keeper("hono", "setSignedCookie", Store::Cookie, &[Act::Write], 1),
    keeper("hono", "deleteCookie", Store::Cookie, &[Act::Remove], 1),
];

/// The function called `function` of the module `path`, when it keeps a value under a key.
pub(super) fn keeper_of(path: &str, function: &str) -> Option<&'static Keeper> {
    let mut known = KEPT_BY.iter();
    known.find(|one| one.function == function && is_of(path, one.package))
}

/// Classes whose objects have the methods `get`, `set` and `remove` for a cookie.
pub(super) fn is_cookie_class(path: &str) -> bool {
    is_of(path, "universal-cookie") || is_of(path, "react-cookie")
}
