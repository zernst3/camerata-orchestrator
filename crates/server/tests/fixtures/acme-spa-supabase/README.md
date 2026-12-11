# acme-spa-supabase

A small keyed proof app for issue #853, shaped like an app an AI app builder makes: React and Vite
as a single-page app, Supabase called straight from the browser and Stripe handled in Supabase edge
functions (Deno). Everything in it is made up: the company, the names, the tables and the data.
Nothing here is a real client's code, and no key or token in it is real.

The app exists so every check the site names has a planted case the inspection must find, and a
twin it must not flag. The key says what each case is and which part of the inspection finds it.

## Layout

- `planted/`: the key. One TOML file per planted case, named after the case id. See
  `planted/README.md` for the format.
- `src/`: the React and Vite client (`src/lib/` helpers, `src/components/` screens).
- `supabase/migrations/`: tables, policies, views and `SECURITY DEFINER` functions.
- `supabase/functions/`: the Deno edge functions (Stripe webhooks, checkout, the assistant proxy
  and two scheduled reports).
- `.env.example` and `supabase/functions/.env.example`: the variable names, with no values.

## The planted key value

The hardcoded key case needs a key-shaped value, and this repository holds no key-shaped literal.
`supabase/functions/monthly-report/index.ts` therefore carries the template token
`{{SERVICE_ROLE_JWT}}`, and the tests write a value built by `camerata_secrets::fixtures::jwt` in
its place when they copy the app to a temporary folder. The value is a made-up JWT that was never a
credential.

## Rules for adding a case

- A rule case comes with its negative twin, in a file of its own: the twin's file holds no row of
  the rule anywhere.
- The planted line carries a comment with the case's marker (`planted: <case id>`), so the case
  survives edits that move lines.
- Made-up names only (`acme-*`).

`crates/server/tests/acme_spa_supabase_proof.rs` reads every key file, checks each marker
appears exactly once in its file and proves each case through the inspection.
