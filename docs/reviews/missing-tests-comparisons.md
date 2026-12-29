# Missing tests of the comparisons in `crates/checks`

Started from `436a2a49b`.

## Read first: what happens when the four other branches join

Tried on this machine only, nothing was pushed: this branch with `claude/pairs-settings` (`cfdef1065`),
`claude/zealous-ritchie-ag4eo3` (`0c811e4ea`) and `claude/stoic-clarke-hdn1jh` (`b07ee3e23`). They merge without a
conflict and compile. 25 of the new tests show rows that differ, and that is what the rows are for: each is to be looked
at once. Most of them are what those sessions improved (views are read, `.or("…")`, Vue files, a name in Python,
`z.string()` that stops the start). `claude/pairs-tools-data` (`3c4834521`) has conflicts in `ecma/described.rs`,
`ecma/flow.rs` and `tests/trial.rs` of `tool_ends`. It was not joined.

**1. A false finding on `claude/pairs-settings`, to repair before it lands.** A schema that is happy without the setting
is reported as "missing, to start". Input: `package.json`, `.env.example` with `OTHER=`, and in `src/env.ts` one of
these lines:

| Schema | Read | True |
|---|---|---|
| `z.object({ A: z.string() }).parse(process.env)` | missing, to start | right |
| `z.object({ A: z.string().default("") }).parse(process.env)` | missing, to start | it starts |
| `z.object({ A: z.string().default(make()) }).parse(process.env)` | missing, to start | it starts |
| `z.object({ A: z.string() }).partial().parse(process.env)` | missing, to start | it starts |
| `z.object({ A: z.string() }).safeParse(process.env)` | missing, to start | `safeParse` stops nothing |

The reading of the schema is older: these fields counted as "needed" before, which said nothing about the start. The new
sentence makes it wrong.

**2. A question for `claude/zealous-ritchie-ag4eo3`.** `import type { Socket } from "socket.io"; export function
take(socket: Socket) { socket.on("jion", go); socket.emit("jioned"); }` was listed as "perhaps, can't tell". Now neither
name is listed at all, not even as "something else". Is that meant? A handler in a file of its own looks like this, and
its wrong name would go without a word.

## How the gaps were found

A copy of the seven folders was changed in about 23,200 small ways, one at a time: a condition is always true or never
true, a limit is off by one, a branch of a `match` is left out, a function gives nothing back, a line is left out. Each
change ran against the tests that reach it. What no test noticed is a gap, and only such a change was the reason for a
new test. The new cases ran against the same changes, so each file of cases is known to notice some that nothing noticed
before.

Not every unnoticed change is a gap. Many change nothing that can be seen (a counter of steps, a check that a later one
repeats), so the numbers below say where to look and are no goal.

## How the new tests look

The cases stand in text files beside the tests: a line of code and what the comparison must say of it, or a small app
and its whole result. A test runs a whole file and shows every line that differs at once. A new form of code is one more
line. `ends_shared.rs` holds the two readers of such files and their own tests.

## 1. `client_server`

7,086 changes that a test could notice, 2,973 not noticed before. The new cases notice 780 of them.

What no test held before, with a change that nobody noticed:

- **Addresses.** An address with an IPv6 host and a port (`!port.ends_with(']')` left out), an empty host, `//host/a`, a
  base that is empty or `null`, a query in the middle, letters written as numbers (`\u00fc`).
- **Names in code.** A name of an outer block that is used after an inner one hides it, `catch (p)`, names taken out of
  lists, `export * from` over two files, a default that is given another name (the entry of an export left out).
- **Texts put together.** `concat`, `[...].join`, `&&`, a fallback after `||` that isn't needed, a spread in a list
  (each branch could be left out).
- **Libraries.** `ofetch.raw`, `ky.extend`, `got`, the parts of a library that send nothing (`isTimeoutError`, `stop`),
  Angular, jQuery, `sendBeacon`, `EventSource`: whole branches could be left out.
- **Clients and their hooks.** An interceptor that is taken away again, a hook that gives another request, options kept
  under a name and changed later, a `fetch` that the app replaces.
- **Methods of a handler.** `switch (req.method)`, a map of methods, `405` in a helper, `if` with `return` on one side
  only, `OPTIONS` (the reading of a helper could give any result).
- **Fields that a handler needs and gives.** 178 rows for Express, Next.js, Hono, Fastify schemas, zod and yup. `?.`,
  `!a && !b` against `!a || !b`, a default before the check, `strict()`, `refine`, an error answer.
- **What stands in front.** `matcher` of Next.js in all its forms, `clerkMiddleware`, a rewrite, a redirect to one page,
  sign-in checks of known packages (the list of packages could be empty).
- **Registrations.** Express, Fastify and Hono: `app[method]`, `bind`, `once("request")`, a server only for developers,
  plugins with and without a prefix, `basePath`, `mount`, a router below itself, a router that nobody mounts.
- **Patterns** of the three frameworks and the files of Next.js (`(group)`, `@slot`, `[[...all]]`, `_private`).
- **Other servers.** 58 changes in the list of servers that are known and not read: nearly every entry could be removed.
- **Files.** Windows line ends, a mark at the start, a very long line, names that aren't English, a broken line between
  two calls, an empty file, `.vue` and `.svelte`.

Bugs found and repaired, each with a test that failed before:

| Input | Wrong | Now |
|---|---|---|
| `serve({ fetch, port: 3001 })`, `const port = Number(process.env.PORT)` | the port wasn't found | it is found |
| `if (window.fetch === mine)` | taken for a new `fetch`, so no address of the app was known | a question changes nothing |
| `fetch("/v1/\u00fcber")` | the letters `u00fc` stood in the address | the sign itself |
| `let p = "/v1/a"; for (p of list) …; fetch(p)` | `/v1/a`, for sure | not known |
| `["/v1", "a"].join(sep)` | `/v1sepa` | `/v1{value}` |
| `(req, res) => { if (…) return res.end("x"); app(req, res); }` | only the addresses of `app`, so an address that the function answers could be called missing | the server is open, as it already was with `app.handle` and `app.fetch` |
| `new Hono({ strict: false })` | any setting was taken for `getPath`, so such a server was never compared | compared |

Repaired after the first review (`missing-tests-client-server-1.md`), each with a test that failed before:

| Input | Wrong | Now |
|---|---|---|
| `let t; for (t of tools) t.input_schema.properties.reason = R` | the repair of the loop above reached the comparison of AI tools: a changed description counted as unchanged, and the difference was called certain | the name in the loop is the loop's own again, for every comparison, and the name from before the loop gets another value. `tool_ends` and the messages say the same as before the whole piece, checked with all cases of this page |
| `for (var p of list)` with an earlier `var p = "/v1/a"` | `/v1/a`, for sure, after the loop | not known |
| `Bun.serve({ port: 9090, fetch: live })`, `net.createServer(live).listen(9000)` beside a Hono or Express app | the service got the port of the other server | a port counts only where the app itself listens or a server that hands its requests to it. Everything else gives no port, also a plain number |
| `listen(0)` | port 0 | none |
| `app.get((c) => …)` of Hono with nothing before it | answers every address | answers `/` |
| `app.basePath("/v2").get((c) => …)` | `/v2/v2` | below `/v2` |
| `self.onfetch = …` | never read as a function in front of `fetch` | read like `addEventListener("fetch", …)` |
| `window.fetch = (url) => old(url)` | goes on as written | changed, since the options are lost |
| `process.env[API]` | the setting `API` | not known |

Repaired after the second review (`missing-tests-client-server-2.md`, approved), and one found on the way:

| Input | Wrong | Now |
|---|---|---|
| ten functions that call one another, one of them handed to `http.createServer` | the search for the port took 12 seconds | a function is looked at again only with more steps left; under 0.1 seconds |
| ten functions that hand a `server` on to one another | the test was stopped after three minutes | each parameter is looked at once; under 0.1 seconds |
| `const one = new Api(); one.app.listen(4000)`, `make().listen(4000)` | the port wasn't found any more | found |
| `pages/api/reindex.ts` | answered `/api/re`, so **a right call to `/api/reindex` was called missing**. Every file whose name ends in "index" was hit | `/api/reindex` |
| `pages/api.ts` | no route | answers `/api` |

Three more changes are noticed now: an instance that is made from a changed one, an answer in `finally`, a wrapper that
hands another request to its function.

Rows that hold a wrong result stand under "Wrong today" in their files, with what is true. They are: the name of a
function inside itself (`const f = function p() { fetch(p) }`), `"/v1" + null`, a text behind `URLSearchParams`, a
service worker that answers everything with one written address, `method !== "post"`, `save()` before a `404`, and
`route.mts`.

Still open. None of them calls a right address wrong:

- `res.writeHead(400); res.end()` in front of Express opens the whole server, `res.status(400).end()` doesn't.
- `app.ready().then(…)` of Fastify opens the whole server, `app.ready(callback)` doesn't.
- `const o = { port: 4000, fetch: app.fetch }; serve(o)`: no port is found, because `serve` could change the object.
- `const make = (h) => http.createServer(h); make(app).listen(4000); make(live).listen(9000)`: the service of `app` gets both
  ports, before it had none. The answer would have to look at the arguments of the one call. Nothing reads the port yet.
- `export default { port: 3000, fetch: app.fetch }` of Bun: the port isn't read.
- Two more ports aren't found, and a call to `http://localhost:4000` then finds no service: `let app; function start() {
  app = express(); app.listen(4000); }`, and a server that gets the app by `server.on("request", app)` or by a
  condition.
- `const b = await read(req)` and `await save(request)`: the list of needed fields says that it is complete, although
  the whole request went to code that isn't shown. `save(req.body)` says that there may be more. No check for clients
  reads these fields today; whoever starts to use them should repair this first.
- FastAPI isn't among the servers that are recognized and not read, while Flask, Django and Starlette are.
- `HTTP://LOCALHOST:3001` counts as another host.
- `ky.create().extend().extend()` gives no call and no word about it, `api[method]("/a")` neither when the address has
  one short part.
- Silent for the whole server although only a part is unclear: `req.app.get("db")` in a middleware of Express, `export
  default auth(…)` of NextAuth, `matcher: [{ source }]` of Next.js.
- Settings of SWR behind a name, `useRef(options)`, `fetch(url.href)` and a list element (`L[0]`) are "not known".
- Not looked at again: what an app reads from an answer (`app/answer/asked*`, 208 of 433 changes unnoticed) and
  `handler/needs.rs`. Both are about fields, which no check for clients reads yet.

## 2. `app_database`

2,859 changes that a test could notice, 984 not noticed before. The new cases notice 213 of them: 720 rows and small
apps in `compare/tests/cases/`.

What no test held before, with a change that nobody noticed:

- **Whether a name is there.** A schema of its own beside `public` (`n.schema == schema` never true), a view of the same
  name (`v.name == *name`), a table that another project makes (`makes_something` always true).
- **Functions by their arguments.** `fits(f)` always true, arguments that take anything (`takes_any`), a name without
  its arguments in `drop function`.
- **Columns that a trigger fills.** `before` against `after` (`is_before` always true), `new` against `old`, a trigger
  that is made anew under the same name, one that another table holds.
- **Statements of SQL.** `add column if not exists`, `rename`, `drop default`, `set session`, several columns in one
  statement, `create or replace`: each branch could be left out.
- **Clients.** A client of another project, a client in a class, in an interface, in an object that is changed later,
  two schemas in one file (`one.schema != other.schema`).
- **Queries.** Joined tables with and without the name of their key, `insert` from `map`, computed keys, `upsert`,
  `match`.

Bug found and repaired: `cmin` and `cmax`, which PostgreSQL gives to every table, were called missing.

Found and left to the session that works on this comparison. The first two can hide or invent something:

| Input | Read | True |
|---|---|---|
| `insert([{ a: 1, b: 2 }, { a: 1 }])` with a needed `b` | `b` is given | the second row lacks it |
| a project of one client whose migrations make nothing, beside another project | compared with the tables of the other project, so a right name can be called missing | can't tell |
| `drop view a`, while `a` is a table | the table counts as removed | the statement fails, the table stays |
| `drop table a, n` where nobody makes `n` | "never made" for `n` | nothing to say of `a` |
| `create domain d as int not null` and a column of that type | not needed | needed |
| `q[method]("nope", 1)` | counts as compared | can't tell |
| a call `f({})` for `f(int)` without a name for the argument | fine | the argument is missing |
| a comment inside a comment of SQL | the next statement isn't read, and the file is named for it | read |
| a table that another project only alters | "stands in another schema" | another reason |
| everything is dropped at the end | "holds no schema files" | nothing is left |

Not followed, and said so: `.or("…")`, quoted column names, a client in a static member, a getter, `useRef` or a
parameter without a type.

Rows that hold a wrong result stand under "Wrong today" in the case files. Each hides a fault and none invents one:

| Row | It says | PostgreSQL |
|---|---|---|
| `b text not null default null` | a new row can do without `b` | refuses the row |
| a trigger `for each statement`, or with neither of the two words | the trigger fills `b` | refuses the row, such a trigger fills nothing |
| `create table if not exists a (id int, c int)` after `a` was made | `a` has `c` | `a` keeps its old columns |

## 3. `tool_ends`

7,029 changes that a test could notice, 3,106 not noticed before. The new cases notice 307 of them: 800 rows and apps.
That is the smallest share of all folders. The questions to a model (`ask`), `order.rs` and the parts of nested fields
(`parts`) were not looked at again: 960 of the changes that nobody notices lie there.

What no test held before, with a change that nobody noticed:

- **How the code picks a tool.** A name that a loop compares (`while` and `for` could be left out), a table of
  functions, `Map.get`, a branch that runs nothing (`!runs_nothing` always true), and in Python `match`, `:=` and a
  `dict` of functions.
- **What a function reads.** `args.id ?? args.orderId`, `a && args.id`, a field out of a ternary, `Object.assign`,
  `Object.hasOwn`, a pattern inside a pattern, `**args`, a field that is only handed on.
- **What "can do without" means.** `??`, `||`, `&&`, `!`, `not` and `all(…)` in Python: each could be turned round
  (`truth` true or false) without a test that failed.
- **Schemas.** `partial`, `type: "object"` behind a name, a list that is written out into another one, `pydantic` with
  settings that change the names, names that start with `_`.
- **Which file is meant.** `may_serve` always true, a file that can't be read (`ends.unread` empty), code that only
  prints (`is_quiet` always true or never).
- **Whole apps** with the libraries that the code names, a wrong one beside its correct twin, in both languages.

Bugs found and repaired, each in a commit of its own with a test that failed before. **The four sessions that work on
the same checks may take or drop them:**

| Input | Wrong | Commit |
|---|---|---|
| `const id = args.id ?? args.orderId` | the right side was lost, so `orderId` counted as not needed or as spelled otherwise | `977361f50` |
| `function getIt() { return get(args.id) }`, called without anything | nobody read `id`, so a field that no description has went unnoticed. In Python as well, and `dict(get_order=lambda a: …)` counted for every tool | `3a2701087` |
| `args.update(user)`, `{**args, **user}` | "nobody reads the field" as the reason for "can't tell" | `fa61e3389` |
| `tool_choice: { type: "function", function: { name } }`, and calls that go back into the messages | a second description without fields, so "two descriptions differ" in a correct app | `b17d0c9e9` |
| `tool_choice` as above, when the code doesn't show the tools (a JSON file, a function that loads them); the same for `allowed_tools`, a list of names | "needs `orderId`, its description has no such field": false and certain. In Python the commit above brought it in, in TypeScript it is older | "The choice of a tool never describes its fields", and the commit after the second review |
| `const { address: { city } } = args` | nobody read `address`: a tool without that field "agreed" | `18b732351` |

Open. **These say "can do without" although the code refuses the call, so a missing field is reported too softly:** `if
(!("nope" in args)) throw`, `if "nope" not in args: raise`, `assert "nope" in args`, `if not args.get("nope"): raise`,
`args.get("nope").strip()`, and a check that stands above the choice of the tool.

How an object that only names a tool is read now, in both languages:

- **As the choice of a tool, and nothing is said of it:** where the code is seen to give it to `tool_choice` or to the
  `tools` of an `allowed_tools`, also over a name, a condition, a function, a table, one of several rounds or a spread.
- **As a tool without fields:** where the code puts it into a list or gives it as the tools.
- **As a tool whose fields the code doesn't show:** where neither is seen, or both. The report then says "Can't tell",
  so no such tool goes without a word.

Open here:

- **A false finding, older than this work, in TypeScript:** a choice that stands in a list and is taken out by a loop
  (`for (const choice of rounds) … tool_choice: choice`), by `rounds.at(i)` or `rounds.find(…)`, or that stands in a `Map` or
  is put into a list with `push`. The list alone makes it a tool, so the report says "needs `orderId`". A list could count as tools only when
  it goes to `tools` or holds a whole tool. Python says "Can't tell". The first form stands as WRONG in the cases.
- "Can't tell" without need, when the code doesn't show the tools: a choice that a function gets as an argument or as the
  default of one, and `let choice = "auto"; if (forced) choice = { … }`.

Open. **Two other findings that are certain and false, both older. They belong to the session that works on this check:**

| Input | It says | True |
|---|---|---|
| `const user = session.user ?? args.user; return get(args.orderId, user.id)` | the tool "needs `user`" | it does without |
| `const key = name === "get_order" ? args.orderId : args.email;` above the choice of the tool | the other tool "needs `orderId`" | it reads `email` |

Open, with "can't tell" or nothing where more could be said:

- Picked by `list.some((n) => n === name)`, `name in table`, `Object.hasOwn`, `Object.keys(table).includes(name)`,
  `run[name].call(null, args)`, `let f; f = run[name]`, `Map.set` afterwards.
- Read through `structuredClone(args)`, `JSON.parse(JSON.stringify(args))`, `const { orderId, ...rest } = args;
  rest.nope`, `[...args.nope]`, `if not all(k in args for k in …)`, and `args.nope.toLowerCase()` or `.trim()`.
- A computed key makes a schema open. Lists of Python that are joined with `+` give "no code we read runs a tool of its
  list".
- A helper with a name like `zodFunction` that is code of the app: a wrong field there stays silent.
- A service whose own code doesn't run its only tool agrees through the code of another service.
- A function inside that stands above the choice gives a note for every tool; a text for a `custom` tool that goes to
  code that isn't read gives a "can't tell" without need.

## 4. `message_ends`

3,556 changes that a test could notice, 1,356 not noticed before. The new cases notice 379 of them: 1,168 rows and small
apps.

What no test held before, with a change that nobody noticed:

- **Which names a handler takes.** `switch`, `if` with `else`, a job that is told apart by its name, `return` in the
  middle (`branches.rs`, 35 changes; a whole function could give nothing).
- **Socket.IO.** Middleware, `io.of`, `to(room)`, a server that is made in a function, a page with two connections
  (`is_connection` always true).
- **Supabase.** `broadcast` with a wildcard, a channel that is handed on, tables with a filter.
- **Inngest.** `waitForEvent`, `cancelOn`, `step.sendEvent`, several triggers (`"sendEvent"` could be left out).
- **BullMQ.** Flows, a processor in a file of its own, `upsertJobScheduler`, jobs that fail on purpose.
- **Nest.** `@Processor` with and without a name, `@OnWorkerEvent`, `@Process("x")` (37 changes).
- **Python.** `python-socketio` and Flask, a class as namespace, `on_namespace`, `json=True`.

Two bugs found and **not repaired here**, for the session that works on this comparison:

- **A. A wrong name goes unnoticed when all listeners go through one helper.** Input: `const on = (name, run) =>
  socket.on(name, run); on("cart:left", a); on("cart:gone", b);` while the other side sends `cart:lefft`. Read: "an old
  name of the same handler", silent. Expected: a difference. The reason: the function that the helper registers is the
  same one for each name. The functions that the callers hand on should count as well. The same with a hook
  (`useLive(name, run)`), with Supabase, Inngest and BullMQ. Held in `behind_a_helper.txt` under "Wrong today".
- **B. A message that is kept in a constant first is never compared.** Input: `const message = { type: "broadcast",
  event: "lefft" }; channel.send(message);`. Read: "the name also stands here", so it stays silent. Expected: a
  difference. The use of the constant in its own `send` counts as another place of the name. The same for lists of jobs,
  flows, filters and triggers. Held in `kept_in_a_constant.txt`.

Open:

- **Possible false findings:** `export default "guest:left"`, and `import * as names from "./live"; relay(names.LEFT)`.
  Neither is seen as another place of the name.
- Counts as taking every job although it doesn't: `(job) => { work(job).catch(report); }`, `try { switch … } finally { …
  }`, `return Promise.reject(…)` after the last `if`.
- "Can't tell": `const isPaid = job.name === "paid"`, `switch (true)`, `new Set([…]).has(job.name)`, a `Map`, `indexOf`,
  a regular expression, names out of `Object.values(JOBS)`.
- Not followed: `mail.add.bind(mail)`, `const { send } = room`, a socket whose address a condition chooses, and in
  Python a function `on(name, run)`, a server in a class attribute, a subclass, a star import, `getattr`.
- `upsertJobScheduler("paid", ...options)` counts as "paid"; triggers that a helper makes count twice; a `README`
  without an ending counts as code; "reminder" and "remind" aren't near each other.

## 5. `setting_ends`, `schedule_ends`, `stored_ends`

| Folder | Changes | Not noticed before | Noticed by the new cases | Rows and apps |
|---|---|---|---|---|
| `setting_ends` | 1,220 | 307 | 157 | 797 |
| `schedule_ends` | 1,028 | 296 | 170 | 607 |
| `stored_ends` | 436 | 112 | 56 | 425 |

What no test held before, with a change that nobody noticed:

- **Settings.** `is_create_env` never true, a schema that extends another, a name in quotes in `.env.example`, a
  workflow of GitHub (`is_workflow` always true), the steps before a build, the two shortest names that count as near,
  `ENV` and `ARG` of Docker, `[build]` in `fly.toml`.
- **Schedules.** The files of Next.js, SvelteKit, Nuxt, Astro and of plain functions (whether a file is a route at all,
  one wildcard against several), redirects of the host (`source` with `+`, `*`, `has`), `matcher` in front of an app,
  another server beside it (the list of its endings could be anything), two apps in one repository that call the same
  address at the same time.
- **Stored data.** `localStorage` behind another name, a cookie in `Set-Cookie`, `js-cookie` against a package of
  another name, a key from a function in Python, `Cookie(alias=…)`, `delete`, "all cookies are read at once".

Bugs found and repaired (`stored_ends`, no difference is claimed there, it only counts):

| Input | Wrong | Now |
|---|---|---|
| `const a = { localStorage }` | nothing said, `{ store: localStorage }` was named | "goes to code that is not read" |
| `response.set_cookie(*both)`, `response.set_cookie(**options)` | nothing said | "a key that the code does not show" |

Found in `setting_ends` and left to the session that works on it:

- **A false finding:** a mark at the start of `.env.example` (byte-order mark) hides the first name. With `SHOP_KEY=` in
  the first line and `SHOP_KEYS=` below, the right `SHOP_KEY` in the code is called another spelling. Expected: they
  agree.
- `process["env"].A`, `Deno.env.has("A")`, `"A" in process.env` and `["A"].forEach((n) => check(process.env[n]))` aren't
  read.
- `process.env.A?.[0] ?? "x"` counts as needed, `delete process.env.A` as read, `.partial()` of zod is left out.
- `process.env = { ...process.env, A }` leaves everything open without need. `# export A=1` and `[ env ]` in `fly.toml`
  aren't read.
- A name that only a test reads counts as used.
- Rows of this folder may change with `claude/pairs-settings`, which compares every place and reads Python.

Open in `schedule_ends`:

- A list of redirects in `next.config` that isn't shown (`redirects: () => list`): a schedule "agrees", although the
  list may send its address elsewhere. Honest would be "can't tell". It makes the check quieter, so it is under "For the
  owner".

Open in `stored_ends`:

- `.vue`, `.svelte` and `.html` files aren't looked at, and nothing says so. An app in Vue shows no stored data at all.
- Not counted and not said: `const { theme } = localStorage`, a store that is the default of a parameter, `const jar =
  req.cookies; jar.theme`, `Cookies.withAttributes({}).get("a")`, `headers: { "Set-Cookie": "a=1" }`.
- `req.cookies.size` counts as a cookie `size`. In Python, `Max-Age=0` in a header counts as written and not as removed,
  and `"a" if on else "b"` is not shown.
- Two keys whose gaps stand at other places (`cart:{}` and `{}:cart`) "differ only in spelling". `cart:{}` and `cart:7`
  in two stores aren't called the same key.

## For the owner

- Three choices make the check of calls quieter where it can't be sure, and never louder: `window.fetch = (url) =>
  old(url)` counts as changed, a service worker with `onfetch` is read like one with `addEventListener`, and an Express
  function that answers beside the app leaves its server open. Each can be taken back alone.
- A schedule behind a list of redirects that isn't shown: keep "agrees", or say "can't tell"? I left it as it is.

## Coverage of the library tests

Lines / regions in percent, measured with `cargo llvm-cov --lib` over the code without its tests.

| Folder | Before | After |
|---|---|---|
| `client_server` | 92.4 / 91.1 | 95.4 / 94.6 |
| `app_database` | 94.1 / 92.6 | 96.6 / 95.6 |
| `tool_ends` | 94.3 / 93.0 | 95.2 / 94.0 |
| `message_ends` | 93.1 / 92.2 | 96.1 / 95.7 |
| `setting_ends` | 97.4 / 96.4 | 98.9 / 98.9 |
| `schedule_ends` | 95.4 / 94.8 | 98.5 / 98.8 |
| `stored_ends` | 96.4 / 96.8 | 98.3 / 99.1 |

Not held in all seven folders: the many changes that decide only the wording of a reason, limits on work that no small
app reaches, and what an app reads from an answer (see section 1).

## How the last state was checked

- All tests of `camerata-checks`: 4,926 library tests and all test files pass, 5 are ignored as before.
- `camerata-server`: the 242 tests whose name holds `app_server` and the 3 of `two_ends` passed before the first review round, whose repair touches `tool_ends` only. The others were not run.
- `cargo fmt --check` and `clippy -D warnings --tests` for `camerata-checks` are clean.
- `scripts/ci-script-tests.sh`: 30 pass, 2 fail on this machine, and this branch changes no script. `test-ui-build-artifact.sh`
  needs `zstd`, which isn't installed here. The test of the disk guard reads the free space as empty here.
- The coverage was measured before the last commits to `listens.rs`, the tolerant tests and the first review round.
- Not run: a whole inspection, and the browser tests. No model was run.
