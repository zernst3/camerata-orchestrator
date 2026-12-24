//! Names that a tool sets by itself. They are fixed names of that tool, so each list is short and
//! has its source. A name that a person sets as well, such as `GITHUB_TOKEN`, stands in none.

/// <https://nextjs.org/docs/app/guides/environment-variables> and
/// <https://nextjs.org/docs/app/guides/instrumentation>, 2026-12-24. Vite sets the first one too.
const NEXT: [&str; 2] = ["NODE_ENV", "NEXT_RUNTIME"];

/// <https://vite.dev/guide/env-and-mode>, 2026-12-24. Only `import.meta.env` has them:
/// `process.env.BASE_URL` is a setting of the app.
const VITE: [&str; 5] = ["BASE_URL", "DEV", "MODE", "PROD", "SSR"];

/// <https://docs.github.com/en/actions/reference/workflows-and-actions/variables>, 2026-12-24.
/// Other hosts of builds set `CI` as well.
const GITHUB_ACTIONS: [&str; 7] = [
    "CI",
    "GITHUB_ACTIONS",
    "GITHUB_REF",
    "GITHUB_REF_NAME",
    "GITHUB_REPOSITORY",
    "GITHUB_RUN_ID",
    "GITHUB_SHA",
];

/// <https://vercel.com/docs/environment-variables/system-environment-variables>, 2026-12-24.
const VERCEL: [&str; 9] = [
    "VERCEL",
    "VERCEL_BRANCH_URL",
    "VERCEL_ENV",
    "VERCEL_GIT_COMMIT_REF",
    "VERCEL_GIT_COMMIT_SHA",
    "VERCEL_PROJECT_PRODUCTION_URL",
    "VERCEL_REGION",
    "VERCEL_TARGET_ENV",
    "VERCEL_URL",
];

/// Whether a tool sets `name`. `in_build` is true for `import.meta.env`.
pub(super) fn sets(name: &str, in_build: bool) -> bool {
    NEXT.contains(&name)
        || GITHUB_ACTIONS.contains(&name)
        || VERCEL.contains(&name)
        || (in_build && VITE.contains(&name))
}
