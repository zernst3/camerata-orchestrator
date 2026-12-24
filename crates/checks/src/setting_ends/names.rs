//! What is known about names: the ones platforms set, the ones libraries read by themselves, and
//! when two names were probably meant to be one.

/// Set by the platform, the runtime or the shell. A name here is silent whatever host is used.
const GIVEN: [&str; 30] = [
    "CI",
    "CONTEXT",
    "DEPLOY_PRIME_URL",
    "DEPLOY_URL",
    "DYNO",
    "EDITOR",
    "FORCE_COLOR",
    "HOME",
    "HOST",
    "HOSTNAME",
    "INIT_CWD",
    "JEST_WORKER_ID",
    "K_REVISION",
    "K_SERVICE",
    "LANG",
    "NETLIFY",
    "NEXT_PHASE",
    "NEXT_RUNTIME",
    "NODE_ENV",
    "NO_COLOR",
    "PATH",
    "PORT",
    "PWD",
    "RENDER",
    "SHELL",
    "TMPDIR",
    "TZ",
    "USER",
    "VERCEL",
    "VITEST",
];

const GIVEN_STARTS: [&str; 13] = [
    "AWS_LAMBDA_",
    "CF_PAGES",
    "DENO_",
    "FLY_",
    "GITHUB_",
    "HEROKU_",
    "NETLIFY_",
    "NEXT_PUBLIC_VERCEL_",
    "NPM_",
    "RAILWAY_",
    "RENDER_",
    "RUNNER_",
    "VERCEL_",
];

/// Set by Vite and read through `import.meta.env` only.
const GIVEN_BY_VITE: [&str; 5] = ["BASE_URL", "DEV", "MODE", "PROD", "SSR"];

/// Set in every Supabase edge function
/// (<https://supabase.com/docs/guides/functions/secrets>, read 2026-12-24).
const GIVEN_IN_EDGE_FUNCTIONS: [&str; 7] = [
    "SUPABASE_ANON_KEY",
    "SUPABASE_DB_URL",
    "SUPABASE_JWKS",
    "SUPABASE_PUBLISHABLE_KEYS",
    "SUPABASE_SECRET_KEYS",
    "SUPABASE_SERVICE_ROLE_KEY",
    "SUPABASE_URL",
];

/// Whether the platform sets `name` by itself for the code at `path`.
pub(super) fn is_given(name: &str, path: &str, by_vite: bool) -> bool {
    let in_edge_function =
        path.starts_with("supabase/functions/") || path.contains("/supabase/functions/");
    GIVEN.contains(&name)
        || GIVEN_STARTS.iter().any(|s| name.starts_with(s))
        || (by_vite && GIVEN_BY_VITE.contains(&name))
        || (in_edge_function && GIVEN_IN_EDGE_FUNCTIONS.contains(&name))
}

/// Read by a library or a tool itself, so code that names them nowhere is no sign of a mistake.
const READ_BY_LIBRARIES: [&str; 14] = [
    "ANTHROPIC_API_KEY",
    "BLOB_READ_WRITE_TOKEN",
    "DATABASE_URL",
    "DIRECT_URL",
    "EDGE_CONFIG",
    "EXPO_TOKEN",
    "GOOGLE_APPLICATION_CREDENTIALS",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NODE_OPTIONS",
    "NO_PROXY",
    "OPENAI_API_KEY",
    "SHADOW_DATABASE_URL",
    "TURBO_TOKEN",
];

const READ_BY_LIBRARIES_STARTS: [&str; 13] = [
    "AUTH_",
    "AWS_",
    "CLERK_",
    "KV_",
    "NEXTAUTH_",
    "NEXT_PUBLIC_CLERK_",
    "OTEL_",
    "PG",
    "POSTGRES_",
    "SENTRY_",
    "SUPABASE_",
    "TURBO_",
    "UPSTASH_",
];

pub(super) fn a_library_reads(name: &str) -> bool {
    READ_BY_LIBRARIES.contains(&name)
        || READ_BY_LIBRARIES_STARTS.iter().any(|s| name.starts_with(s))
}

/// What puts a setting into the code of the browser. With and without it is one setting.
const PUBLIC: [&str; 7] = [
    "EXPO_PUBLIC_",
    "GATSBY_",
    "NEXT_PUBLIC_",
    "NUXT_PUBLIC_",
    "PUBLIC_",
    "REACT_APP_",
    "VITE_",
];

/// Words that make it a setting of another thing: `MAIL_WEBHOOK_KEY` is not `MAIL_KEY`.
const ANOTHER_THING: [&str; 32] = [
    "ADMIN",
    "BACKUP",
    "DEV",
    "DEVELOPMENT",
    "DIRECT",
    "ENABLED",
    "INTERNAL",
    "LEGACY",
    "LOCAL",
    "MAX",
    "MIN",
    "NEW",
    "OLD",
    "POOL",
    "POOLED",
    "POOLER",
    "PREVIEW",
    "PRIVATE",
    "PROD",
    "PRODUCTION",
    "PUBLIC",
    "PUBLISHABLE",
    "READ",
    "REPLICA",
    "SECRET",
    "SHADOW",
    "STAGING",
    "TEST",
    "TIMEOUT",
    "TTL",
    "WEBHOOK",
    "WRITE",
];

/// Whether two different names were probably meant to be one: the same words but for one that is
/// added or left out, the same words in another order, the same name with and without the prefix
/// for the browser, an underscore more or less, or a slip of one letter in a longer word.
pub(super) fn are_nearly_one(a: &str, b: &str) -> bool {
    if a == b {
        return false;
    }
    let bare = |name: &'_ str| -> String {
        let start = PUBLIC.iter().find(|p| name.starts_with(**p));
        start.map_or(name, |p| &name[p.len()..]).to_string()
    };
    let (bare_a, bare_b) = (bare(a), bare(b));
    if bare_a == bare_b {
        // `URL` alone says too little.
        return bare_a.contains('_');
    }
    let words = |name: &str| -> Vec<String> {
        name.split('_')
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let (mut a_words, mut b_words) = (words(a), words(b));
    if a_words.concat() == b_words.concat() {
        // `MAILKEY` and `MAIL_KEY`.
        return true;
    }
    if a_words.len() == b_words.len() && a_words.len() > 1 {
        let mut differ = a_words.iter().zip(&b_words).filter(|(x, y)| x != y);
        if let (Some((x, y)), None) = (differ.next(), differ.next()) {
            return is_a_slip(x, y);
        }
    }
    a_words.sort_unstable();
    b_words.sort_unstable();
    if a_words == b_words {
        return true;
    }
    let (short, long) = if a_words.len() < b_words.len() {
        (a_words, b_words)
    } else {
        (b_words, a_words)
    };
    if short.len() < 2 || long.len() != short.len() + 1 {
        return false;
    }
    let mut more = long;
    for word in &short {
        match more.iter().position(|w| w == word) {
            Some(at) => {
                more.remove(at);
            }
            None => return false,
        }
    }
    more.first().is_some_and(|word| {
        !ANOTHER_THING.contains(&word.as_str()) && !word.bytes().all(|c| c.is_ascii_digit())
    })
}

/// Whether one word is a slip of the other. Short words differ by one letter and mean two things,
/// as `APP` and `API` or `TEXT` and `TEST` do, and a digit counts something.
fn is_a_slip(a: &str, b: &str) -> bool {
    let is_plural = |one: &str, many: &str| many.strip_suffix('S') == Some(one);
    if matches!((a, b), ("URL", "URI") | ("URI", "URL")) || is_plural(a, b) || is_plural(b, a) {
        return true;
    }
    if a.bytes().chain(b.bytes()).any(|c| c.is_ascii_digit()) {
        return false;
    }
    let shorter = a.len().min(b.len());
    (shorter >= 4 && neighbours_swapped(a, b)) || (shorter >= 5 && one_letter_apart(a, b))
}

/// The same letters, but two that stand side by side changed places.
fn neighbours_swapped(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    matches!((&a[start..], &b[start..]), ([p, q, x @ ..], [r, s, y @ ..]) if p == s && q == r && x == y)
}

/// One letter added, left out or replaced.
fn one_letter_apart(a: &str, b: &str) -> bool {
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let (short, long) = (short.as_bytes(), long.as_bytes());
    if long.len() - short.len() > 1 {
        return false;
    }
    let start = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    let (short, long) = (&short[start..], &long[start..]);
    if short.len() < long.len() {
        return short == &long[1..];
    }
    !short.is_empty() && short[1..] == long[1..]
}
