# acme-ai-sample

A small keyed sample app for the `ai-app` domain (epic #369). Everything in it is made up: the
company, the names, the model ids and the data. Nothing here is a real client's code, and no key
or token in it is real.

The app exists so every AI extractor and every AI rule has a planted case the inspection must
find, and a twin it must not flag. The key says what each case is and what the inspection must
produce.

## Layout

- `planted/`: the key. One TOML file per planted case, named after the case id. See
  `planted/README.md` for the format.
- `web/`: a Next.js client app with client components, app router route handlers, a
  `pages/api` route and shared helpers under `src/lib/` that nothing imports, so where they run is
  not determined (the browser rule's cases, #371 and #810).
- `js-service/`: the JavaScript and TypeScript service (added by the first story that plants a
  case in it).
- `py-service/`: the Python service (added the same way).
- `supabase/functions/`: Supabase edge functions (Deno), such as the greeting function that
  calls a model API over plain HTTP (#723).
- `supabase/functions/ask-anyone/`, `ask-member/` and `ask-shared-auth/` with
  `supabase/config.toml`: the caller check rule's cases (#726): no caller check, a verified user
  and a check in a package the repository does not hold.
- `support-desk/`, `clinic-desk/` and `catalog-desk/`: three small apps for the privacy notice
  rule's cases (#727), each with its own notice: one that names no model provider, one that names
  it and a privacy page that fetches its notice at run time.
- `next-site/`, `vite-app/` and `vite-ssr/`: the monorepo packages of the runtime cases (#786):
  a Next.js app router package, a Vite single-page app beside it and a Vite app with its own
  Express server.

Stack detection (#370) adds its dependency files here too, so the sample arms the `ai-app`
domain the same way a client repository does.

## Rules for adding a case

- Each planted case gets its own source file and its own key file, so stories built in parallel
  never edit the same file.
- The planted line carries a comment with the case's marker (`planted: <case id>`), so the case
  survives edits that move lines.
- A rule case comes with its negative twin: a second case with `expect = "no finding"`.
- Made-up names only (`acme-*`). No real provider key, even an expired one: use an obviously fake
  value that the secret scanners still read as fake.

`crates/checks/src/ai_app/sample_tests.rs` reads every key file and checks that each marker
appears exactly once in its file.

The AI rules calibration run (#754, `crates/checks/tests/ai_rules_calibration.rs`) runs every
AI rule over this app and `acme-no-ai-sample/` and pins the result in
`crates/checks/tests/fixtures/ai-calibration/expected.json`. A new AI rule fails it until it has
a planted finding and a twin here and the result is written again
(`CAMERATA_WRITE_AI_CALIBRATION=1`).
