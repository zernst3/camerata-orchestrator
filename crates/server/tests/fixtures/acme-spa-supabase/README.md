# acme-spa-supabase

A small keyed proof app for issue #853, shaped like an app an AI app builder makes: React and Vite
as a single-page app, Supabase called straight from the browser and Stripe handled in Supabase edge
functions (Deno). Everything in it is made up: the company, the names, the tables and the data.
Nothing here is a real client's code, and no key or token in it is real.

The app exists so every check the site names has a planted case the inspection must find, and a
twin it must not flag. The key says what each case is, why, and which part of the inspection finds
it. The app's own comments only say what each file does: nothing in the app tells a reader which
file is planted and which is the twin.

## Layout

- `site-checks.toml`: the site page's check list, one entry per page sentence, with the rule ids
  it maps to. The tests read the list from here; when the page changes, this file changes in the
  same week.
- `planted/`: the key. One TOML file per planted case, named after the case id. See
  `planted/README.md` for the format.
- `src/`: the React and Vite client (`src/lib/` helpers, `src/components/` screens).
- `supabase/migrations/`: tables, policies, views and `SECURITY DEFINER` functions.
- `supabase/schemas/`: exports of the database (`supabase db dump`), read after the migrations,
  for the rules set in the Supabase dashboard. `client_dashboard_export.sql` stands for a client's
  export placed the interim way (#1119 part 1): put in the inspected checkout under that name and
  never committed to the client's repository. It holds a policy that exists in no migration.
- `public/assets/` (a minified bundle) and `yarn.lock`: files the inspection does not read, for the
  secret search over them.
- `supabase/functions/`: the Deno edge functions (Stripe webhooks, checkout, the assistant proxy
  and two scheduled reports).
- `.env.example` and `supabase/functions/.env.example`: the variable names, with no values.

## The planted key value

The hardcoded key case needs a key-shaped value, and this repository holds no key-shaped literal.
`supabase/functions/monthly-report/index.ts` and `public/assets/admin-tools-5d1f0a.min.js` therefore
carry the template token `{{SERVICE_ROLE_JWT}}`, and the tests write a value built by `camerata_secrets::fixtures::jwt` in
its place when they copy the app to a temporary folder. The value is a made-up JWT that was never a
credential.

## Rules for adding a case

- A case names the `site-checks.toml` entry it proves, and comes with its negative twin, in a file
  of its own: the twin's file holds no row of the rule anywhere.
- The explanation goes in the case's `why`, never in the app: no comment, name or string in the
  app may say which file is planted or clean.
- The planted line carries a comment with the case's marker (`planted: <case id>`), so the case
  survives edits that move lines.
- Made-up names only (`acme-*`).

`crates/server/tests/acme_spa_supabase_proof.rs` reads every key file, checks each marker
appears exactly once in its file and proves each case through the inspection.
