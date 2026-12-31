# Settings and schedules are compared with the code (#1808)

Slices 1 and 2 are written and connected behind two switches that are off (`three-comparisons.md`). Paths without a crate stand in `crates/checks/src/`. **In short:** code reads both sides of both comparisons, exactly and free. A missing line in an example file is low, and all of them are one row. A schedule that reaches no route is medium. Four questions are at the end.

## 0. What the reviews changed (2026-12-24)

Where this section and a later one differ, this one counts.

**Settings.** Hosts, build tools and start scripts set settings outside the files, so "nothing sets it" is never a fault, and the row for missing lines is gone. The one difference is **another name for the same setting**: the example of the package names `REDIS_URI`, no file we read uses that name, and the code reads `REDIS_URL`. An installed package may read the first by itself (`MLFLOW_TRACKING_URI`), so **every difference waits for a person**, and its sentence says so.

| The files show | Result |
|---|---|
| Another spelling: other order, `URL` and `URI`, a slip in a longer word | Difference, held for a person |
| The same, but the code or another file may set the right name, or a part that isn't read may use or set any | Can't tell |
| A word more or less, a plural, a word cut short: `MAIL_KEY` and `MAIL_API_KEY`, `SMTP_PASS` and `SMTP_PASSWORD` | Difference, held for a person, when it is the only possible pair; otherwise can't tell |
| A compose file, `fly.toml` or a `Dockerfile` gives the app of the package a value | Set, when every program that is built from the folder gets it; otherwise can't tell. `A: ${A}` hands on what somebody else sets, and another folder may hold another program: both stay can't tell |
| Every place that reads it has another value or only switches something: `?? "x"`, `.default("x")`, `X ? a : b` | Not needed. `?? ""`, `?? fail()` and `!X` don't count |
| A tool sets it by itself: `NODE_ENV`, `CI`, `VERCEL_URL`, `import.meta.env.MODE` | Set, but only where the files show that this tool runs this code; otherwise can't tell. One short list for each tool, with its source (`tools.rs`) |
| An example names a setting that no file we read uses | Can't tell, listed: `next start` reads `PORT` by itself |
| Nothing sets a name the code reads, and the package has an example, a compose or a deploy file | Can't tell |
| The same without such a file | No statement, only a count |
| Only an example of another package names it | Can't tell, and the sentence says that |

- Code that sets a setting is in the form: `process.env.A = ...`, `Object.assign(process.env, ...)`, `Deno.env.set`, `define`, and `env` for a program that Node.js starts or in the settings of Next.js and pm2. Where the code shows no name, it may set any. Any other object called `env` sets nothing.
- Other languages also write a name in small letters: `redis_uri` and `redis.uri` read `REDIS_URI`.
- Beside the names that a tool sets, there is no list of special names, and no *app* or *script*. A setting is needed as soon as one place uses it as it is. An example counts only for its own package. A name that is commented out there is named there.
- Forms without a reader are named as not read: NestJS, SvelteKit `$env`, `c.env` of Hono, Go, Python, Vue, Svelte, Astro.

**Schedules.** The key `schedules` of `vercel.json` is read beside `crons`; it sends `POST` unless it says `GET`. Where `middleware.ts` or `proxy.ts` may answer an address first, a schedule agrees when its route is there, and a note beside it names that code. SvelteKit, Nuxt, Astro and the functions of Vercel are read by the places of their files (`frameworks/`). Settings that move addresses leave the whole app open for that one reason; hooks, modules and integrations, which may add addresses, only leave a missing one open. Whether the newer schedules follow a redirect wasn't found, so there a redirect is open too. What stands in front counts by where its answer is imported from, not by its name. Files in `public` and the metadata files of Next.js are routes. The same address at the same time under two entries is open. Workflows and SQL that call an address by the clock are named as not read.

**Which programs run the code** (`programs.rs`). A setting agrees only for the program and the host that the files show it is given to. This one list decides it, for the settings of a file and for the names of a tool:

- A program of its own is each service of a compose file, each Dockerfile that no other file names, and each file of a host: `vercel.json`, `fly.toml`, `render.yaml`, Kubernetes and others. An adapter for a host in `package.json` counts too.
- A service that starts the image another one builds runs the same code. Any other image may hold the app, unless it is a well-known finished program such as `postgres`.
- A program belongs to the nearest package. When that only holds others together, it may run each of them.
- A name is set when every program of the package gets it. A program whose settings are not shown gets none, so the name is in the grouped note.

This costs notes in correct apps with several hosts, such as a compose file for the own computer beside Vercel without an example file. The limit of two lines for each app holds in all sets.

**When a tool runs the code** (`tools.rs`). Next.js and Vite: the package uses it, and no command starts the file by itself. Vercel: `vercel.json` or its adapter stands in the package, and no other program may run it. GitHub: a workflow starts the file, directly or by a script; no other file or script names either, and no code loads the file.

**When a schedule agrees less easily.**

- Code in front is also `middleware.ts` or `middleware.js` at the top of any app on Vercel, and `proxy.entrypoint` of `vercel.json`. A matcher, in the file or in `proxy.matcher`, that leaves the address out takes the note away.
- A handler of Nuxt takes every method only as a plain `defineEventHandler` that doesn't hand the request to code of the app that looks at the method, in whatever form: `event.method`, `const { method } = event`. `fallback` of SvelteKit and `ALL` of Astro are held to the same.
- A page of SvelteKit beside a `+server` file answers only who asks for HTML. If only the page would take the method, the row waits for a person; if both would, it is a note.
- Where the files decide, one route gets the request, whatever its method. The very address goes first. When two routes fit and one refuses the method, it is a note.

**Every new way to agree has an app with a fault as its test** (`tests/last_look.rs`, `tests/final_run.rs`), because each of these mistakes had made a fault silent.

**Notes.** Nothing that is only "can't tell" is a row. `notes()` of both results gives one line for each cause with its number and places (`ends_notes.rs`).

## 1. One form for each

A **reader** turns one kind of file into the form and says what it couldn't read. The comparison sees only the form and names no framework or host.

**Settings** (`setting_ends/`)

- **Read:** name, place, need (`needed`, `optional`, `not shown`), where (`app`, `script`). *Needed*: the code stops without it (`os.environ["X"]`, `!`, `throw`, a required field of a schema) or uses it as it is. *Optional*: a default, a test (`if (process.env.X)`) or a comparison, at any one place.
- **Set:** name, place, kind (`example`, `deployment`).
- **Not read:** place, a fixed reason, what it may hide: one name, all names read or all names set.

No entry has a field for a value.

**Schedules** (`schedule_ends/`)

- **Call:** method, address, target (`this app` with its folder, `functions of this project`, a host, the name of a setting, not shown), place.
- **Route:** method, address, the app's folder, place.
- **Not read:** place, reason, what it may hide: one address, everything below it or everything.

**On paper, not built first.** None of the four changes the comparison:

| Reader | What it gives |
|---|---|
| Terraform | Each key of `environment { variables = { X = ... } }` is *set, deployment*. `merge(var.env)` is *not read* |
| `BaseSettings` (pydantic) | Each field is *read*, in capitals, with its `env_prefix` or alias, and *needed* without a default. An unknown base class hides all names read |
| A scheduled workflow with `curl` | Method from `-X`, the path, the target from the host or from `${{ secrets.APP_URL }}`. |
| FastAPI | `@router.get("/x")` with the prefix of `include_router` is a *route*. A prefix that isn't shown hides everything |

## 2. Can code read both sides?

**Names in the code: yes.** `client_server/syntax` gives JavaScript and TypeScript as trees and follows names across files, `extract/python.rs` gives the tree of a Python file. Schemas are needed from the start: the correct twin of the proof app `acme-arch-shop` reads its names through `EnvSchema.parse(process.env)`. Not readable: `process.env[name]`, or the whole environment handed to code we can't follow.

**Names in the files:** example files, TOML, JSON and Dockerfile, yes. **YAML has no parser in the workspace** (question 2). An `env_file` outside the repository is like the host's dashboard: its names are unknown, and no row claims that the live app lacks one.

**Routes: `client_server/server` can be used as it is.** `server_routes` (`client_server/mod.rs:114`) is public and gives method, address, place, `basePath`, rewrites and what it couldn't read, for Next.js, Express, Fastify and Hono. What is missing goes into our folder:

- **Matching** an address with a route: it exists only in `crates/server/src/app_server/fit.rs`, for saved entries. A schedule's address is plain text, so ours is short.
- **Supabase functions:** each folder in `supabase/functions` but `_shared` is a route for every method.
- **Rewrites, redirects and `routes` in `vercel.json`:** where one may take the address, it is not compared.
- **Python servers:** none is read, and FastAPI isn't on the list of servers that can't be read (`client_server/server/others.rs`). Until there is a reader, a Python file that imports a web framework makes the routes not whole. The map check of #1776, for the operator only, has the same gap.

## 3. Fault, correct, not compared

**Settings, two faults:**

- **Two names that were meant to be one.** The code needs `MAIL_API_KEY`, a file sets `MAIL_KEY`, nothing reads `MAIL_KEY`, and it is the only partner. The names may differ by one word or one letter. Medium in a deployment file, because that runs live. Low in an example file.
- **Needed and named nowhere,** also not in the example. The live app may run well, only the next person to set it up loses time: **low, one row for the project**.

| Correct and silent | Decided by |
|---|---|
| A default or a test in the code | Reader: *optional* |
| `PORT`, `NODE_ENV`, `CI`, `VERCEL_URL`, `NEXT_RUNTIME`, `SUPABASE_URL` in an edge function | One table of names that platforms set, whatever host is used |
| Read only in tests, scripts or tool settings | Tests aren't read, the others are `script` |
| In the example and read by nobody | A library may read it. A count for the operator |
| Missing in a deployment file | It may stand in the host's dashboard |
| Named in a README or in a file no reader knows | A search for the word: found means silent |

**Not compared:** no example file (a wrong name in a deployment file is still found); an example with fewer than half of the needed names, so nobody keeps it as a list; a list of files that was cut off, which the caller must tell us; something not read that may hide the name.

**Schedules, two faults,** both at most medium, because the work silently isn't done and code can't tell how much it matters: no route has the address, or the route doesn't take the method.

**Silent:** a route that no schedule calls, a sender outside the code. **Not compared:** a host or a setting as target; a part of the server above the address that isn't read; another server in the repository that can't be read; no route read at all; a `vercel.json` that belongs to no app or to several; a job scheduled twice or unscheduled anywhere (so the order of migrations doesn't matter); an address put together in SQL.

**How a value could still get out,** each closed by a test with a planted marker:

- The `toml` parser quotes the line in its message. Our reasons are fixed texts, never a parser's.
- The last line of a key over several lines (`abc123==`) looks like a name. Such blocks are skipped whole.
- An address may hold a secret (`?key=...`). Query, user part and headers are dropped, the path goes through the redactor.
- The reviewer of the second look opens files (question 4).

## 4. Slices

The two switches are off by default and independent. Off is tested: no prompt text, cost, row or line. Up to slice 5 only the operator sees results and no model is called.

| # | What | Planted fault | Correct twin |
|---|---|---|---|
| 1 | Schedules: form, `crons` of `vercel.json`, routes, comparison | A renamed route, a route with only `POST` | Same address, `basePath`, a parameter, a rewrite |
| 2 | Settings: form, example files, JavaScript and TypeScript with schemas, comparison | `MAIL_KEY` for `MAIL_API_KEY`, a name left out | Each row of the table above |
| 3 | `cron.schedule` with `net.http_post`, Supabase functions | A renamed function | A job unscheduled, `_shared` |
| 4 | Python: `os.environ`, `getenv`, `BaseSettings` | As in slice 2 | Default, `env_prefix`, alias |
| 5 | Deployment files: TOML, JSON, Dockerfile, then YAML | A wrong name in `fly.toml` | The secret is in the dashboard |
| 6 | Second look and rows, when `Ends` is there | Stored answers | Agreeing answers give no row |

**The smallest part that finds real faults is slices 1 and 2.** Schedules come first: the fault is worse and most of the reading exists. `acme-arch-shop` plants neither fault (all 9 names are in the example, all 4 schedules have a route), so it and its twin must stay silent. The planted cases are new small files. **Later:** workflows, FastAPI, Terraform, database webhooks, `${NAME}` in compose files.

**To confirm before slice 1:** that the host's schedules send `GET`, and whether `basePath` belongs in the path. Its documentation can't be opened from here.

## 5. Correct code that could still end as a problem

1. **Something outside the repository answers the address:** a function deployed from the dashboard, another repository, a proxy. Guard: another route or function of the same target is in the code, and the row says what it can't see.
2. **A setting that looks needed and isn't:** `new Client({ key: process.env.X })` where the library can do without. Guard: one low row and the second look.
3. **Two settings that only look alike,** when a library reads the second itself: `DATABASE_URL` beside `DATABASE_POOL_URL`. Guard: a table of names that libraries read, only one partner, the second look.

## 6. Questions

1. **Which rule?** `ARCH-CONFIG-CHECKED-AT-START-1` covers neither settings fault. I recommend a small rule of its own. Schedules fit `ARCH-APP-SERVER-AGREE-1` with one more sentence, because a schedule in a settings file isn't a call "that the project's code makes". Slices 1 to 5 need no rule.
2. **A YAML parser?** I recommend `saphyr-parser` (0.4.1, MIT or Apache-2.0), which gives places. Without one, YAML files count as not read; slices 1 to 4 don't need it.
3. **Is a low row for missing lines worth showing to a client,** or does it stay with the operator? I would show it.
4. **Can `Ends` mark a place as "name only"?** The question to the reviewer then gives the file, line and name, never the line's text, and doesn't ask to open the file. The reviewer reads only the code's side.

## 7. Until it is usable: the author's rounds (from 2026-12-29)

Measured with `ends_count` on 170 published packages of apps from PyPI and npm, 10 of them looked at
while working ("practice"), 160 only counted ("held out"). Cloning other repositories from GitHub is
not possible in the session where this was written, because its access covers this repository only.
Published packages often leave out compose files and workflows, so the numbers for apps in a full
checkout have to come from the review.

The author planted 32 faults, each with a correct look-alike: 20 for settings, 12 for schedules.

| Step | Names read | Agree | Certain | Held | Can't tell | Left out | Planted settings: certain, open, silent | Planted schedules |
|---|---|---|---|---|---|---|---|---|
| Before | 763 | 360 | 0 | 0 | 209 | not counted | 0, 10, 10 | 2, 0, 10 |
| Python is read | 5315 | 1722 | 0 | 0 | 1278 | not counted | 0, 14, 6 | 2, 0, 10 |
| Certain differences | 5315 | 1709 | 1 | 0 | 91 | a line of its own | 5, 9, 6 | 2, 0, 10 |
| Every place that names a setting | 5320 | 1795 | 1 | 0 | 55 | 2202 | 16, 2, 2 | 2, 0, 10 |
| What a schedule starts, and its time | 5320 | 1795 | 1 | 0 | 55 | 2202 | 16, 2, 2 | 12, 0, 0 |
| Slips, and what hides a pair | 5322 | 1792 | 1 | 0 | 57 | 2204 | 16, 2, 2 | 12, 0, 0 |

**The planted faults of the author said too much.** They were written by the one who wrote the check. So a
script changed one name at random in each of the 160 held-out apps: one letter, a plural, a word left out,
or `KEY` for `TOKEN`. Two draws of 172 changes in example files and one in workflows gave:

| Random change | Changes | Certain | For a person | Can't tell | Only a general note | Without a word |
|---|---|---|---|---|---|---|
| Settings, before the last step | 172 | 41 | 5 | 59 | 66 | 1 |
| Settings, first draw | 172 | 127 | 6 | 31 | 7 | 1 |
| Settings, second draw | 172 | 135 | 10 | 19 | 8 | 0 |
| Files, scripts and commands in scheduled workflows | 43 | 36 | 0 | 7 | 0 | 0 |

That is 76 of 100 for settings and 84 of 100 for schedules, so settings are **still short of 8 in 10**.
Reasons were repaired after looking at the first draw, so only the second one is a draw the author had
not looked at, and it is of the same apps. In four of the general notes of the first draw only an example script or nothing at
all uses the setting, so the app has no fault. In the workflows ten more changes hit a word that is no command and are not counted.

### Apps that nobody had looked at

After that step the check met four more groups of published packages, one after the other. The first look at
a group is the honest number, and what was repaired afterwards is counted on its own.

| Group | When | Certain rows on unchanged apps | Of them false | "Can't tell" for each app |
|---|---|---|---|---|
| First 204 | first look | 47 | 38, in 5 apps | 0.59 |
| First 204 | after the repairs | 9 | 0 | 0.56 |
| Second 204 | first look | 3 | 1 | 0.26 |
| Second 204 | after the repairs | 2 | 0 | 0.26 |
| Third, 230 | first look | 8 | 4, in 3 apps | 0.50 |
| Third, 230 | after the repairs | 4 | 0 | 0.50 |
| Fourth, 249 | first look | 1 | 0 | 0.36 |
| Fourth, 249 | after the repairs | 2 | 0 | 0.35 |

Schedules gave no certain row on any of the 1,057 unchanged apps, those of the first 170 included. "False" is the
judgement of the author, who read the code behind each row.

One of the 9 depends on how a page is read: it lists a longer name than the one the code reads.

The false rows came from these causes, each repaired with a test that failed before:

- A settings class whose values come from a vault or a file as well, or that is only made inside a function,
  stops nothing on load (31 rows in one app).
- A word that the code puts something in front of (`f"{start}_{name}"`) was taken for another name (4 rows).
- The start of a word with small letters on a page (`SHOP_TableId`) was taken for a setting.
- A folder of first steps for a reader was taken for a part of the app.
- A name that the README tells people to set was called missing, because the example file leaves it out.
- A setting that is a class of its own (`DB`) was called missing, though the example names its parts
  (`DB__HOST`).
- A file that sets up a host (`.bicep`, `.tf`) gives settings, and was taken for code that reads them.
- A name that another setting in the same file is made of (`${QUEUE_HOST}`) was called unused.
- A tool in a folder `testing` was taken for a part of the app.

Random changes, as above, two draws for each group:

| Group and state | Changes | Certain | For a person | Can't tell | Only a general note |
|---|---|---|---|---|---|
| First 204, first look, one draw | 182 | 139 | 13 | 22 | 8 |
| Second 204, first look | 466 | 349 | 10 | 87 | 20 |
| First 204, now | 369 | 300 | 12 | 43 | 14 |
| Second 204, now | 466 | 369 | 13 | 64 | 20 |
| Third, 230, first look | 518 | 435 | 7 | 64 | 12 |
| Third, 230, now | 518 | 444 | 9 | 53 | 12 |
| Fourth, 249, first look | 586 | 442 | 17 | 93 | 32, and 2 silent |
| Fourth, 249, now | 586 | 467 | 17 | 70 | 32 |

So on the first look at the last two groups **877 of 1,104 changes to settings were certain, 79 of 100**: 84 in the third
group and 75 in the fourth. After the repairs made from all four it is 81 of 100. A first look at apps that
differ this much gives 75 to 85, so the bar of 80 is met on average and not in every group.

Schedules, one draw for each group, now:

| Group | Changes | Certain | Can't tell or a note | No word |
|---|---|---|---|---|
| First 204 | 106 | 82 | 3 | 21 |
| Second 204 | 81 | 53 | 2 | 26 |
| Third, 230 | 136 | 106 (first look 92) | 3 | 27 |
| Fourth, 249 | 120 | 88 (first look 86) | 2 | 30 |

The changes without a word were looked through by hand. They hit a word that is no command (`install` in the
name of a step), a comment, a flag, the text of a message, or a workflow that has no schedule. One was a real
mistake (a flag `-e` behind the name of the script) and is repaired.

What was repaired for the changes that were not certain:

- **A plural is a mistake whatever gives the right name a value.** `MAIL_KEYS` in the example, which nothing uses,
  beside `MAIL_KEY` in the code and in a compose file. It gave no new row on 578 unchanged apps.
- **A value for a test, for a run that only checks the code, or in an example holds no pair.**
- **A second file with a wrong letter is a fault of its own**, also when the example has the right name: another
  example, a compose file, or the list of a README.
- **Another kind of key with a default** (`MAIL_API_TOKEN` for `MAIL_API_KEY`) is "can't tell", and no longer only a note.
- **The settings of `openai`, `anthropic` and `together` are listed by their exact names**, so a wrong one is certain.
- **A workflow's files are looked for where its checkout puts them** (`path:`), and another repository beside
  the own one hides only its own folder. A `config-file:` that an action is given has to be there.
- **A script with one wrong letter beside the right one** is certain, also when the job loads files or when some file
  of the repository was not read.

- **Only the value stands in capitals** in `os.getenv("LEVEL").upper()`. Such a line was taken for code that puts
  names together, and hid other names in 88 of the 127 apps that have one.
- **Data that was too large to read** (a catalog in `.json`, a page) uses no setting. It is still named as not read.
- **A wrong letter counts although a second example has the right name.**
- **A workflow** that writes a text between two marks, builds from a `Dockerfile` by name, or runs a script in an
  image with the repository in it (`docker run -v "$PWD:/src"`) is read. `ref: main`, and a `ref:` that asks for
  the inputs of a run first, are the state that a schedule runs with.

The program that counts (`ends_count`) left out files of tests, and with them every workflow called `tests.yml`. The
inspection hands them over. The program does so too now, and all rows marked "now" are counted that way.

The one certain row on an unchanged app of the first 170 is true: old code reads a name with a prefix that the example
file doesn't have, and nothing uses the name in the example.

What changed:

- **Python is read**: `os.environ`, `getenv`, a copy or a parameter that holds them, helpers that get the
  name, `django-environ`, `environs`, `decouple`, `dj_database_url`, Starlette's `Config` and settings
  classes of pydantic.
- **Another name is certain** when the example names exactly one like it that nothing in the repository
  uses. It waits for a person when something else may read that name: an installed package, a program
  in an image that gets the whole file, or a sentence on a page. It is "can't tell" when code sets
  settings without showing their names, or puts together a name that would fit.
- **A missing setting is certain** when the program stops as soon as the file is loaded and nothing
  names the setting, or when the example names at least eight settings and nine in ten of those used.
- **Left out of the example file** is a group of its own. The code goes on without such a setting as far
  as the files show, and most example files name only what a person has to set. It is one grouped note
  and a number, and no longer one "can't tell" for each name.
- **Every place that names a setting is an end**: a committed file with values, the list of a README (three
  names or more), a compose file, and a workflow that runs the file which reads the setting. A name in
  one of them that nothing uses is another name just like one in the example file.
- **A variable with the same name is no use of the setting.** `REDIS_URI = REDIS_URL` in the code, a line
  that only sets it, and a comment don't count. Before, they hid the difference without a word. A name
  that only tests use is no other spelling, and is still said as unused.
- **What a package reads is known by name.** `package_settings.txt` lists, for 332 common packages, the
  settings their published code reads. Only a package that isn't in the list holds every name that
  begins with a word of its own. The list grows old: a package that starts to read a new setting would
  make a wrong row possible until the list is made again.
- **Code that sets settings without showing their names** leaves open whether a name is missing. It doesn't
  leave open another spelling: such code may set the name that is read, and still nothing uses the one
  that stands in the example.
- `ends_files.rs`, which the comparisons share, knows more endings of files that hold no text (`.mo`, `.so`,
  `.whl` and others). They counted as a list of files that was cut off.

- **A schedule has an end that it starts.** Workflows of GitHub (files, scripts of `package.json`, targets of
  `make`, modules, commands of Django, own actions), the beat of Celery, `CRONJOBS`, `pg_cron` and the crons
  of a Worker name something that has to be there. Whatever may be made while the job runs, is ignored by
  Git, comes from another checkout or lies in a folder of tests is "can't tell" with that reason.
- **Times are read**: a field that is too large, a day that no month has, and a time with the wrong number of
  fields. `crontab(hour=3)` in Celery runs every minute of that hour. That is nearly always a mistake, but
  it does run, so it is not reported.
- **One wrong letter is a class of its own.** `QUEUE_HST` beside `QUEUE_HOST` is a mistake whatever else sets the
  right name, and whatever part is not read. `URL` and `URI`, a plural or a word more may be two settings,
  and stay "can't tell" when code or another file gives the right name a value.
- **Handing on is no value.** `A: ${A:-x}` in a compose file and a manifest that lists `A` leave the pair as it is.
- **A name is put together only of parts that stand somewhere.** With `"MAIL_" + key`, the name `MAIL_HOSTS` is
  possible when some file holds `hosts`. Before, the start alone hid every such name. A test of the first
  review asked for "can't tell" without that; it now has both cases. A name with one more word stays open,
  because a person may type that word in.
- **Code that no reader knows is searched** for a quoted name that is almost like an unused one in the example.
- A workflow step that may fail (`|| true`) and starts a file with one wrong letter beside the right file is certain.
- Outside the two folders: `ends_files.rs` counts `.po` and `.pot` as files that hold no name, and the
  counting in `more_ends.rs` and `ends_count` knows the new ends of schedules.

Time on the largest practice app (511,000 lines): settings 2.4 to 2.6 seconds, before 1.6; schedules 0.5 seconds,
before none, because it had no schedule that was read. For 100,000 lines that is about half a second and
a tenth of one.

### Usable, round one: what the looks of the review showed

The review looked at the work six times before the first marker and named 26 causes. All are worked on. Then two
more groups of published packages were met, 215 and 230 apps, so there are 1,502 now. No certain row on any of them is false as far as
the author can judge, who read the code behind each one.

| Changes now, one draw for each | Changes | Certain | For a person | Can't tell or a note | No word |
|---|---|---|---|---|---|
| A name in an example file, four groups | 872 | 710 (81 of 100) | 27 | 127 | 8 |
| A name in a compose file, a Dockerfile or a README, four groups | 1,120 | 861 (77 of 100) | 23 | 170 | 66 |
| A name changed only in the code, two groups | 296 | 105 (35 of 100) | 29 | 135 | 27 |

At the first look at the last group, 230 apps, it was 83, 79 and 24 of 100. "Can't tell" stands at 0.24 to 0.58 for each
unchanged app, by group, and the middle app has none.

**The last row is the weak one.** The change leaves the old name in every other place, and there it often still
counts: another program of the repository reads it, a compose file hands it on, a list of names is read
in a loop. Many of the 27 without a word are of that kind and are no faults of the app. With one wrong letter it is 45 of
69 on the last group. A whole other word (`SHOP_ID` for `SHOP_ADDRESS`) is nearly never certain, because two real settings
may have such names.

What changed, by the numbers of the review:

- **Files that load only when they are wanted (1, 21, 22, 26).** An import inside a function, a branch, `a && require(..)`,
  both arms of `?:`, and a file that nothing names as a start: a setting that only such a file needs is "can't tell".
- **One of two is enough (2)**, and a schema whose value comes from another name.
- **A large file of data (4)** no longer keeps the whole repository open.
- **Compose files, Dockerfiles, a README with one name, app manifests and cron files are ends (5 to 9)**, also with a finished
  image or a second program beside. Point 4 of the bar: the counts name them, and a file that can't be read has its line.
- **Reasons that are true (11, 15, 17).** The line names the kind of file, and what may set the name. A doubt about a schedule
  names the schedule and what holds it back.
- **An address in a schedule (10, 15)** that is wrong under every base path is certain, also when the app has a home page.
- **Packages of the app's own family (12)** hold no name.
- **A name changed only in the code (14, 16, 23).** One wrong letter is certain when the odd word stands nowhere else. Words in
  another order, or two words glued, are certain when the name stands nowhere else and nothing may ask for the
  right one. Two names that are both read are for a person. A word of one to three letters is never a mistake.
- **Another word where the app is started or on its page (18)** is certain when the example has the right name and the order differs, or
  a word is missing or too many. Two words more on a page are no proof.
- **Settings of other tools (21, 24)** are known by their first word, but not when the code reads a name one letter away.
- **`%NAME%` in a batch file (25)** only asks.
- **A workflow that a scheduled one calls** has to be there, and what it starts is looked at as well.

Some older tests of the author said otherwise and were changed, because these findings overruled them: a file that nobody
loads was certain, and a test that only gives a name kept a pair apart.

Time for apps of about 110,000 lines: settings 0.3 to 0.5 seconds (0.2 at the start, when Python and the files that start an
app were not read), schedules up to 0.1. The largest practice app, with 4.3 million lines: 2.0 and 0.6 seconds. The
slowest, with 1.4 million: 7.4 and 1.0.

### Usable, round two: what the review of the first marker showed

The review of the first marker planted 47 faults in eleven real apps: 24 were certain, 17 open or for a person, 6 had no word. None
of 39 look-alikes was reported. But one of four correct copies of real apps and nine of 19 small correct apps were, all by
cause 27. Every cause it named has been worked on, most important first.

- **A file that starts the app is a proof only for a program that has the code (27).** Compose files, Dockerfiles and the
  folders they copy say which code a program has. Another word there is certain only when that program has the code
  that reads the name. It stays open when something takes `_FILE` off the end of names, when a block is shared with
  somebody else's program, when the image is of the own company, and when names are split at a sign.
- **What another program gets sets nothing for the app (29).** The password in the service of a database, or in its image,
  held a wrong name in the example open. It doesn't any more, and neither does a value for a part of the app that has none of the code
  that reads it. A web server may hand out the app, so it still does, as does an image that nobody knows.
- **Names that nobody asks for have their line (16, 24, 28).** These were passed over: a name in the example that the code only
  writes, as a key, a text or a word of its own; one name alone on a page of the app; names on a page
  that lists mostly other things; the word of a tool with another word behind it; a name that the code may put
  together out of parts; one wrong letter in what a program gets that nobody can place. The first round said "these places still have a line"
  about changes in the code. That was not true then.
- **A rule that can't take the address (15).** `${base}/ingest/:path*` took every address. What stands behind the setting
  now says which ones it can't take. A rule with a known target in the app is followed: when nothing answers there, the
  schedule is wrong.
- **Own findings.** A byte order mark at the start of a file hid its first name. `.env.prod.example`, `shop.env.example` and
  `env.example.txt` were not read as examples. `RESULTS_SERVER_PATH` beside `RESULTS_PATH` in the code was a false
  row, when the example has a user and a port for the same server: such a family stays open.

| Changes now, one draw for each | Changes | Certain | For a person | Can't tell or a note | No word |
|---|---|---|---|---|---|
| A name in an example file, four groups | 1,022 | 838 (82 of 100) | 26 | 153 | 5 |
| A name in a compose file, a Dockerfile or a README, three groups | 919 | 700 (76 of 100) | 21 | 150 | 48 |
| A name changed only in the code, two groups | 296 | 115 (39 of 100) | 30 | 129 | 22 |

The first two rows are over other groups than in round one, so only the third can be held against it: 105 certain and 27 without a word
there. The own planted faults are where they were: 15 of 20 for settings and 12 of 12 for schedules, and nothing on
their correct twins.

What still has no word, as far as looked at: a name that some other place still reads, a name in the service of a finished image that nobody here
knows, a line of a page that is a remark, and words on a page that are no settings (codes of errors, constants). A name in the middle of a
sentence on a page has no line either.

**The 1,502 unchanged apps** stand at 0.18 to 0.51 "can't tell" for each, by group, before 0.25 to 0.58. One certain row is new
since round one, and it is right as far as the author can judge. **They can't show whether the rules for
compose files and Dockerfiles are right**, because published packages seldom hold these files. For those rules
the tests hold the correct look-alikes, written by hand. Eighteen more small correct apps about this round's rules had no certain row.

Time is as before. Two groups together, 445 apps: settings 69.5 seconds (73.5 before), schedules 10.4 (10.4).

### Usable, round three: what the review of the second marker showed

The review of the second marker planted 74 faults in 16 real apps: 36 were certain, 4 had no word, and nothing was reported on the
unchanged apps and on 57 look-alikes. Small correct apps were reported by causes 30 to 32. Schedules were found to be where they should be. Two looks ahead at the commits
after the marker named seven more points, and the state at noon on December 30 two more, with a first look at apps that nobody had seen: 2 of 10
faults certain there, 1 without a word.

**Repaired**

- **Who opens the file, and whose program it is (30, 31, 32).** Names with `_FILE` at the end that a function takes apart, an image without any copy of
  the code, and names of the system in a compose file. After the look ahead also: a name taken apart from its end, a program from the
  web in front of the app, a copy over several lines, and an image of a language that gets the code by a mounted folder.
- **Which places still take the value (16).** An old name kept a pair open wherever it stood. A comment, a message, a log line,
  a label beside a value and a call that writes a file use no setting any more. Where any code goes through names that it doesn't show, a table
  is no list of labels: `{k: os.environ.get(k, v) for k, v in DEFAULTS.items()}` reads each of its keys. Code for tools, examples and workflows
  no longer holds a wrong letter open, and a line says that it still uses the name (38).
- **One name left over on each side (34).** The code needs one setting of a family that no file sets, and a file sets one of
  the family that nobody uses. The first words for this named a cause that may be wrong: a stale line that has nothing to do with it. Now each half is said by itself, and the words
  are true when the two are not one. It is certain only when the code stops without the setting. Otherwise it is
  "can't tell", with both names in one line, however long the names are.
- **A renamed field of a class of settings.** `env_prefix="SHOP_"` counted as the start of a name that the code puts together, so every
  other name with that start stayed open. The class shows all its fields, so it doesn't any more. The old name in a compose file is certain when the app stops without the field, or when the two names are
  like each other. Otherwise both stand in one line.
- **An hour in a call of a scheduler.** `add_job(send, "cron", hour=24)`, `every().day.at("24:00")`, `cron(send, hour={9, 24})`,
  `run_daily(send, time(24, 0))`, `scheduleJob({ hour: 24 }, ..)` and `crons.daily(.., { hourUTC: 24 })` had no word at all. Now each is a time that doesn't
  exist. An interval of 36 hours is a length and stays quiet.
- **Data that kept pairs open (33).** A file with an empty byte holds data, however large it is. A file of code or settings
  with one is named as not read, never passed over. For schedules, a line of a hundred thousand letters in a `.json` holds data too.
- **Words.** `PROXY` and `PROXIES` (39). A setting of PostgreSQL with a wrong letter has its line. So has a
  name of the system in an example that the code doesn't read, and a name that is commented out (37, 40).
- **The first places of a line** are those with something like them on the other side. The rest is counted, as before (16).
- **A rewrite with a known target** is followed for schedules.

| Changes, the same draws before and after | Changes | Round two | Round three |
|---|---|---|---|
| A name changed in the app's own code, two groups | 272 | 106 certain, 10 without a word | 116 certain (43 of 100), 9 without a word |
| A name in a compose file, a Dockerfile or a README, two groups | 591 | 456 certain | 456 certain (77 of 100), 33 without a word |

The first row is a new and fairer measure than in round two: every use of the name in the app's own code is changed, comments and
messages keep the old one, and tools and tests are left alone. Of the 272 changes 56 put
another word in place of the last one. Of these 3 are certain, and most others are open because two real settings are possible. Of the 216 others 113 are certain.

The own planted faults are where they were: 15 of 20 for settings and 12 of 12 for schedules, nothing on their correct twins, and
nothing on 18 small correct apps. **The 1,502 unchanged apps** stand at 0.18 to 0.51 "can't tell" for each, by group. One certain row
is new since round two, a name in an example that no code reads any more. It is right as far as the author can judge. Four rows for a person are new.

Time over two groups, 445 apps: settings 70.0 seconds (76.0 before), schedules 12.2 (10.2). Schedules read a few more Python files,
for calls of schedulers.

**Tests changed on purpose.** A name that is commented out has its line. Two counts of lines in the probes went up by one,
because a name that only a tool uses has a line now.

**Still open.** An image of the own company under the copied code (35): one wrong letter is certain there, another word is not. An old name
that a list, a helper or a second name in the code may still read stays open. On a page, a remark and a name in the
middle of a sentence have no line.

### Usable, round four: names without a word, and the wrong letter in the code

No review of the third marker was there yet, so this round works on causes from the author's own changes and on 242 apps that
nobody had looked at. Schedules did not change.

**Repaired**

- **Names that had no word at all.** Settings that services of a compose file share (`x-common: &common`, `<<: *common`), and a line that
  hands a name on to itself (`A=${A}`), which had counted as a use. A program that may not be the app gets a name like one the code reads: both have
  their line, and it says that.
- **A wrong letter in one place only.** Another file has the right name, or the code itself sets the wrong one. When the wrong word stands
  nowhere else, it is certain. Otherwise both names stand in one line.
- **Two short words that are both meant.** `SHOP_ENV` in a compose file is no wrong `SHOP_VENV`. This was the one false row on the 242
  new apps. A short word counts as meant when settings use it everywhere, or when another name in capitals has it.
- **A wrong letter in the code beside a package.** The package reads the right name, and nobody means the wrong one. The same holds for a
  short word: `HST` for `HOST`. The first word may be another product, so there the pair still goes to a person.
- **A page that tells what to set.** "Put the key in `SHOP_API_KEY`" sent the pair to a person. It is on the side of the example, unless a
  sentence names somebody else who reads the name, or a page has the name of the code too.
- **`Field(env="..")` in a class of `pydantic_settings`** counts for nothing there, only in `pydantic` before version 2. The check took that name. One
  wrong row and 11 lines of "can't tell" are gone, and 59 more names agree. The source of the library was read for this.

| Changes, the same draws before and after | Changes | Round three | Round four |
|---|---|---|---|
| A name changed in the app's own code, two groups | 272 | 116 certain, 9 without a word | 132 certain (49 of 100), 8 without a word |
| Of these, only a wrong letter | 86 | 68 certain | 74 certain (86 of 100) |
| A name in a compose file, a Dockerfile or a README, two groups | 591 | 456 certain, 33 without a word | 466 certain (79 of 100), 14 without a word |

Of the 33, nine had a line that the older count didn't see. The count is corrected in the last column.

| The 242 new apps | Changes | First look, state of the third marker | After the repairs |
|---|---|---|---|
| A name changed in the app's own code | 177 | 73 certain, 18 without a word | 85 certain (48 of 100), 17 without a word |
| A name in a compose file, a Dockerfile or a README | 409 | 327 certain, 21 without a word | 330 certain (81 of 100), 17 without a word |
| Unchanged | | 17 certain rows, 1 of them false | 16 certain rows, none false as far as the author can judge |

**All 1,744 unchanged apps** stand at 0.18 to 0.83 "can't tell" for each, by group, and half of the apps have none. The new group is the one with 0.83. Two more
rows are certain, both of one app whose settings class never reads the names its pages tell to set.

The own planted faults are where they were: 15 of 20 for settings and 12 of 12 for schedules, nothing on their correct twins and on 18
small correct apps. Time over two groups: settings 40.4 seconds (39.5 before), schedules 7.2 (7.2).

**Tests changed on purpose.** A class of `pydantic_settings` with `env=` (the old test said the opposite of the library). A pair with a wrong
letter in a short word is no longer silent. A word more in the code is certain when a page tells to set the shorter name.

**Still open.** Without a word are mostly these: a setting of a program that is not the app (a database image, a model server), and
one place in the code that asks for a longer or another name with a default of its own, while another place still reads the old one. The second is
only in the number of settings that the code can do without. A line for it would stand in many correct apps. So point 2 of the bar, "none
passed over without a word", is not reached. The open points of round three stay, except the name in `env=`.

### Usable, round five: names in one place only, and two fresh groups of apps

No review of markers three and four was there yet. This round worked on what passes without a word, and then on 239 and 258 apps that nobody
had looked at. Schedules did not change.

**The fresh apps showed false rows.** The first group had nine certain rows with the state of marker four. Five were false names and two a wrong
demand, so two were right. So "no false row" in the rounds before held only for apps that the author had repaired for. The causes, all repaired:

- `AUTH_PORT: ${SHOP_AUTH_PORT}` gives one name the value of the other. Both are meant.
- A name in a text for people, the name in `{"name": A, "value": b}` for a program that the code starts, and `ACCESS_TOKEN` inside
  `JWT_ACCESS_TOKEN_LIFETIME` were taken for settings that the code asks for.
- A database image that the check did not know. 50 more images of databases and tools are on the list.
- Scripts whose own head tells what to set (`SHOP_USER=ada node tasks/add.js`) were said to lack it in the example.

The second group came after these repairs. It had four certain rows at first look, one of them false: a file `snippet-03.py`, a piece of the README.
That is repaired too, and no group is left that nobody has looked at. **So the fair number for a new app is one false row on 258 apps, not none.**

**Repaired, names that passed without a word or stayed open**

- **A name that a program gets in one line only**, and nearly the same one is known in the repo or as a setting of a common image, has its line. That
  list of settings (`image_names.txt`) comes from what the author knows of the images' own pages and was not checked against them. It only opens lines, it
  makes nothing certain.
- **A name that only the asking code has**, with nearly the same one in other files, has its line. The same words in another form (`SHOP_KEY_MAIL`) are
  certain, also in several files and also when the code sets the name itself.
- **Two words for the same thing** (`ENDPOINT` and `URL`, `DB` and `DATABASE`), each the only one left over, are certain also where the code can do
  without. Two keys (`KEY`, `TOKEN`) and two units (`MB`, `BYTES`) stay open.
- **A slip in the first word** (`GILAB_URL`) is certain also when a package may read the right name. `MODAL_ID` beside `MODEL_ID` still goes to a person.
- **A setting with a value of its own** in the code, which no file names, is counted in one line of its own.

**The measure was changed.** The changed names used to turn any last word into `ADDRESS` (`API_KEY` into `API_ADDRESS`). Nobody makes that mistake. Now a word
becomes another one for the same thing (`URL` into `ENDPOINT`, `MODEL` into `LLM`, `KEY` into `TOKEN`). The author wrote that list knowing the check. Both
columns use the new measure and the same draws. They were counted just before the last small repair, which only brought back a wrong letter
that a text for people shows.

| A name changed in the app's own code, five groups | Changes | Marker four | Round five |
|---|---|---|---|
| All | 825 | 434 certain (53 of 100), 46 without a word | 500 certain (61 of 100), 18 without a word |
| A wrong letter | 309 | 249 | 267 (86 of 100) |
| Two words changed places | 109 | 65 | 104 (95 of 100) |
| A word less | 138 | 46, 17 without a word | 46, 7 without a word |
| A word more | 165 | 66, 8 without a word | 66, 2 without a word |
| Another word | 104 | 8, 13 without a word | 17, 6 without a word |
| Of all, the second fresh group | 185 | 93 certain, 12 without a word | 110 certain (59 of 100), 5 without a word |

A name changed in a compose file, a Dockerfile or a README, second fresh group, 320 changes: 251 certain before and after (78 of 100), without a word 19 before
and 2 after. One package with 242 MB of code was left out, because the author's script did not get through it. The check itself takes 0.3 seconds there.

| Unchanged apps | Apps | Certain | "Can't tell" for each app |
|---|---|---|---|
| The eight groups from before | 1,744 | 50 before, 51 now, none false as far as the author can judge | 0.45 before, 0.49 now (0.26 to 0.85 by group) |
| The two fresh groups | 497 | 13 before, 5 now | 0.58 before, 0.65 now |

The own planted faults are where they were: 15 of 20 for settings and 12 of 12 for schedules, nothing on their correct twins and on 18 small correct
apps. Time over two groups: settings 38.8 seconds (36.5 with marker four), schedules 7.0 (7.1).

**Tests changed on purpose.** The number of lines on the small apps, because of the line about a value of its own. `SHOP_DB_DATABASE` beside `SHOP_DB_NAME` is
certain also when the code can do without. A partner that something uses has a line now.

**Not reached.** Point 1: one false row on 258 fresh apps. Point 2: 61 of 100 instead of 80 for names changed in the code, and 18 of 825 without a word. Most of these 18 are
names that the code only writes for a package (`os.environ["A"] = b`), and names in folders of templates and demos. A line for the first would stand in many
correct apps. With one more word or one less the certain ones did not move, because two real settings look the same. A rule for them gained 3 of 477
and broke four look-alikes in the tests, so it was taken out again.

### For the owner

1. Settings reach 75 to 85 of 100 on random changes, by group. What is left are mostly names where two real settings are
   possible. **A:** leave them as "can't tell" (as now: no false row left on 1,057 unchanged apps). **B:** say a
   missing word for certain also when another file gives the right name a value: about 3 more
   of 100, but then a correct app that sets the right name itself and still has an old
   name in its example gets a false row. The first review had such an app. The author chose A.
2. A name changed only in the code reaches 39 of 100. **A:** as now, "can't tell" while the old name stands in the code in a way
   that may use it. **B:** certain whenever no line that we know reads the old name. Tried on the same draws: 48 of 100, and 29 new certain rows on
   the 1,502 unchanged apps. Most are false, such as settings of one family where the example names only some of
   them. The author chose A. Since round two an example name that the code only writes has a
   line, so A hides nothing that is known here. The review agrees with A, and says that renamed settings then won't reach 8 of 10. Round three moved part of the way: places that
   can't take the value keep nothing open, and nothing new was wrong for it. On the fairer measure A stands at 43 of 100. So
   point 2 of the bar (8 of 10) is not reached for names changed only in the code, and A can't reach it. Round four stands at 49 of 100, and
   at 86 of 100 for a wrong letter. Round five stands at 61 of 100 on the new measure, where round four has 53.
3. The apps are published packages. Practice on full checkouts needs access to a few public repositories
   for the session.

4. The line "the code has a value of its own for it, and no file names the setting, so a wrong name would show nowhere" stands in 1,265 of 2,241
   unchanged apps, half of them with 4 names or fewer, some with hundreds. **A:** keep it as one line with a number, so that nothing passes
   without a word. **B:** leave it out: the report is quieter in 56 of 100 apps, and a wrong name that only the code has, and that is like no other, passes
   without a word. The line is not in the count of "can't tell" above. The author chose A.

The four planted faults for settings that are not certain: one is needed in code beside a program that
sets settings from a file of the user, and one is set in a Makefile (both "can't tell", with that
reason). One name in the example is one letter off, and the code goes on without it (said as "an example
file names it, and no file we read uses it", which the count takes for silent because the unchanged app has
such a note too). One optional setting is left out of the example, and says so only in the number of
settings left out.
