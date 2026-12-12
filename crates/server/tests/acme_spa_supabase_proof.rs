#![allow(clippy::unwrap_used)]
//! THE PROOF FIXTURE (#853): every check the site names fires on a React, Vite and Supabase app
//! with Deno edge functions, and none fires on its clean twin.
//!
//! The site's page about apps made with an AI app builder names a list of checks. Claims lead and
//! the code follows, so this file pins that list (`site-checks.toml` in the fixture, one entry per page
//! sentence, read by [`key::site_checks`]) to a committed, made-up app (`tests/fixtures/acme-spa-supabase`) whose key (`planted/`, one TOML file per planted case)
//! plants one defect per check and a clean twin for each. A check that stops firing, stops being
//! proposed or stops reaching its file breaks the build here.
//!
//! What runs, all with no model call and no network:
//!
//! 1. [`stack`]: stack detection through the real phase-one entry point (`onboard::scan_repos`)
//!    gives the app every domain the page relies on, and the rule proposal suggests every site
//!    check for it (each is default-on).
//! 2. [`routing`]: each site check is sent the file of each of its planted cases, by its
//!    declared `applies_to` and its id's language, and a check with a candidate locator has a
//!    located site covering the planted line.
//! 3. [`deterministic`]: the inspection's deterministic half (the security floor and the
//!    architectural checkers, through `onboard::audit_repos_with_llm` with a model that fails the
//!    test if it is called) reports every case the key marks `found_by = "deterministic"` at its
//!    line, and no row of the rule anywhere in any twin's file.
//! 4. [`finder`]: the finder over the fixture, through the same entry point with the model
//!    finder on. The model answers from recorded replies (`recorded/finder-replies.json`); each
//!    planted defect the key marks `found_by = "finder"` must be reported at its line and each
//!    twin's file must hold no row of its rule. See that module for the recording and what runs
//!    until the first one is made.
//!
//! The key value the hardcoded key case needs is never committed: the app carries the template
//! token `{{SERVICE_ROLE_JWT}}` and [`key::staged_app`] writes a made-up JWT
//! (`camerata_secrets::fixtures::jwt`) in its place when it copies the app to a temporary folder.

#[path = "acme_spa_supabase_proof/key.rs"]
mod key;

#[path = "acme_spa_supabase_proof/stack.rs"]
mod stack;

#[path = "acme_spa_supabase_proof/routing.rs"]
mod routing;

#[path = "acme_spa_supabase_proof/deterministic.rs"]
mod deterministic;

#[path = "acme_spa_supabase_proof/finder.rs"]
mod finder;
