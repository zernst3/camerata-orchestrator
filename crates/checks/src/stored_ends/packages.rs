//! Packages that keep cookies, browser storage or a cache in a way the readers do not take. Each
//! is named, because it may be the other end of a key.

const NOT_READ: &[&str] = &[
    // Cookies.
    "cookie",
    "cookies-next",
    "nookies",
    "react-cookie",
    "universal-cookie",
    "hono/cookie",
    "http.cookies",
    "itsdangerous",
    "express-session",
    "cookie-session",
    "iron-session",
    "next-auth",
    "starlette.middleware.sessions",
    // Browser storage.
    "localforage",
    "store2",
    "redux-persist",
    "zustand/middleware",
    "jotai/utils",
    "pinia-plugin-persistedstate",
    "usehooks-ts",
    "react-use",
    "@uidotdev/usehooks",
    "@vueuse/core",
    "next-themes",
    "idb-keyval",
    // Caches.
    "redis",
    "ioredis",
    "@upstash/redis",
    "@vercel/kv",
    "node-cache",
    "django.core.cache",
    "cachetools",
    "diskcache",
];

/// The package of the list that the module `path` belongs to.
pub(super) fn not_read(path: &str) -> Option<&'static str> {
    let of = |known: &&&str| {
        path.strip_prefix(**known)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '.']))
    };
    NOT_READ.iter().find(of).copied()
}

pub(super) fn reason(package: &str) -> String {
    format!("keys that the package `{package}` keeps")
}
