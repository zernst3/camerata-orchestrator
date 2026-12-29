Cloud review (Missing tests client_server)
Head: 34231ce7741a4973a0c699ae3f66c1039c25cf95
VERDICT: CHANGES

**The seven repairs mend real faults and each has a test that fails without it. But the repair of the loop reaches the
comparison of AI tools, which shares that code: it now calls a difference certain that it used to leave open. That line is
shown to a client. The repair of the port also gives a service ports that belong to other servers. And five of the new
rows hold a fault although the file says that each result was judged.**

Read: the eight commits from `436a2a49b` to the head, all case files, `docs/reviews/missing-tests-comparisons.md`, section 3
of `docs/design/2026-12-22_client-server-contract.md` and the code of `tool_ends` that uses the shared part.

Paths are in `crates/checks/src`. The examples are short and made-up code. No model was run.

## Your questions

**1. The seven repairs.** I ran the base and the head on the same small apps.

- **A function in front of an Express app:** right. The server is open when the function answers by itself, also through
  a name, a class, a closure or a helper. It stays compared for `OPTIONS`, a refusal with `res.status(...)` and a function that
  only hands on. Two refusals in another form open it now (see "Later").
- **`new Hono({ strict: false })`:** no new way to a false report. In the source of Hono 5 the setting only makes `/a/` answer
  like `/a`, and the comparison ignores that slash anyway. `getPath` still opens the server in every form I tried: a method,
  a quoted key, a spread, a named object, a choice of two.
- **The loop:** right inside `client_server`, wrong for `tool_ends` (must-fix 1). `for (var p of list)` is still read wrongly
  (see "Later").
- **The port:** finds what it should and more than it should (must-fix 2).
- **A question about `fetch`, letters written as numbers, `join` with a name:** right.
- I switched off each repair, in ten switches because some have two parts. Each time exactly one test failed.

**2. Breaking the code.** I took sixteen places instead of ten. Thirteen were noticed, three were not. The list stands
under "How this was checked", the three gaps under "Later".

**3. The cases.** They are readable: a heading, one line for each form, the result in front. I ran the rows for patterns
and registrations against real Express 4 and 5, Fastify and Hono. The registrations agree in all rows I could run but
one. The patterns agree too, except that Fastify also answers `/` for `/:id`, with an empty value. Some rows do write
down what the code does today, faults included (must-fix 3).

## Must fix

**1. A tool description that a loop changes is now compared as if nothing had changed it.**
`client_server/syntax/module.rs:268`, used by `tool_ends/ecma/parts.rs:287` and `tool_ends/ecma/roles.rs:363`.

Both readers of `tool_ends` know a loop by the name that the loop makes. The repair takes that name away when the loop has
no `const`, `let` or `var`, and nothing in `tool_ends` reads the new form.

```js
let t;
for (t of tools) t.input_schema.properties.reason = R;
```

The tool is described with `code` only and the code that runs it needs `reason`, which the loop adds.

- Before: "Can't tell whether both ends of `find_order` say the same: the description is changed after it was written".
- Now: "`find_order` needs `reason` in src/agent.js:11. Its description in src/agent.js:4 has no such field." That is false
  and stated as certain.

The same happens with `for (t of tools)` without a declaration, `for ({ input_schema } of tools)` and
`for (t of tools) patch(t.input_schema)`.

It also loses something. With `for (block of reply.content)` around the code that runs the tools, a real difference was
reported before. Now it says "Can't tell ... nothing is seen to run it".

Fix: let both readers of `tool_ends` treat a name on the left of such a loop like the loop's own name, together with what
the name held before. Or keep the old binding for them and give only `client_server` the write. Then one test in
`tool_ends/tests/changed.rs` for the loop that changes a description and one in `run_ecma.rs` for the loop around the calls.

**2. A service gets the ports of other servers in its package.** `client_server/server/ports.rs:27-33`.

Every `listen`, `serve`, `Bun.serve` and `Deno.serve` in the folder counts for the service, whoever listens there. That gap
is older for `x.listen(9000)`. The repair widens it to settings objects and to names, the usual form.

```ts
// api.ts: a Hono app with GET /api/a
serve({ fetch: app.fetch, port: 3000 });
// live.ts
Bun.serve({ port: 9090, fetch: (request) => live(request) });
```

- Before: the service had no port, so an address with a port didn't lead to it.
- Now: it has 3000 and 9090. `net.createServer(live).listen({ port: 9000 })` beside an Express app does the same.

By the design a call belongs to a server that listens on its port. So `fetch("http://localhost:9090/api/live")` belongs to the
Hono service, which has `/api/a`, no `/api/live` and nothing open. That is a missing address for certain, and it's false. The
comparison isn't built yet, so no client sees it today, but the map is what it will trust.

Fix: count a port only when the code shows that a server that is read listens there: `listen` is called on the app or on a
Node server that got it, or `fetch` in the settings leads to the app. No port is the careful answer for everything else,
the number form included. Add both apps above as cases.

**3. Five rows hold a wrong result as the right one.** `client_server/server/tests/cases.rs:1-2` and
`client_server/app/tests/cases.rs:1-2` say that the results were judged one by one and are no copy of what the code said. Whoever repairs one
of these later sees a test fail and takes the fault for a decision.

| Row | What it says | What is true |
|---|---|---|
| `server/tests/cases/registrations.txt:194` | `app.get((c) => c.text(''))` answers every `GET` | Hono puts it on the last path, or on `/` when there is none. So every missing `GET` stays hidden |
| `app/tests/cases/replaced_fetch.txt:24` | `self.onfetch` with `respondWith(fetch('/v2'))` leaves requests as written | it sends another request, like the form with `addEventListener`, which is "changed" |
| `app/tests/cases/replaced_fetch.txt:9` | `window.fetch = (url) => old(url)` leaves requests as written | the options are lost, so a `POST` goes out as a `GET` |
| `app/tests/cases/forms_of_code.txt:16` | `fetch(p)` inside `function p()` asks for `/v1/a` | `p` is the function itself there |
| `app/tests/cases/forms_of_code.txt:88` | `process.env[API]` is the setting `API` | `API` is a variable, so the name of the setting isn't known |

Fix: repair the reading, or put such rows under a heading like "Wrong today" and name them in "Still open" of the report.
Either is enough.

## Later

- **Three breakages that no test notices.** The first matters most.
  1. `client_server/app/clients.rs:354`: an instance made from another takes over what was changed there. Without the line,
     `setup(a); const b = a.create({ timeout: 1 }); b.get('/a')` gives `/v1/a` for certain instead of "changed".
  2. `client_server/server/exits.rs:205`: an answer in `finally`. Without the line,
     `try { if (req.method !== 'POST') return ...; } finally { res.json({}) }` answers `POST` only instead of any method.
  3. `client_server/server/middleware.rs:189`: a wrapper that hands another request to the function it wraps. Without
     `!same_request` the server isn't open any more.
- **`for (var p of list)`** with `var p = '/v1/a'` before it still gives `/v1/a` for certain
  (`client_server/syntax/module.rs:268`). `var` belongs to the whole function, so the loop writes the outer name. It was so
  before and is rare.
- **Two refusals in front of Express open the whole server now:** `res.writeHead(400); res.end()` and
  `res.statusCode = err ? 500 : 404; res.end()`. The form with `res.status(400)` doesn't.
- **Smaller rows to look at again:**
  - `server/tests/cases/methods_a_handler_answers.txt:18`: `method !== 'post'` refuses every request in practice, since Node
    gives `POST`.
  - Row 24 there refuses a method although `save()` runs first. The first line of the file says the opposite.
  - `server/tests/cases/files_of_next.txt:14`: `route.mts`. As far as I know Next.js doesn't take that ending without a setting. I
    didn't run it.
  - `app/tests/cases/addresses.txt:89`: gives a query name `/tail`.
  - `fetch('/v1' + null)` is read as `/v1`, JavaScript makes `/v1null`.
- **`app.ready().then(...)`** of Fastify opens the whole server, while `app.ready(callback)` and `app.listen(...).then(...)` don't.
  Careful, but not in "Still open".
- **`listen({ port: 0 })`** gives the service port 0. It means any free port, so it should give none.
- **Long rows** in `app/tests/cases/addresses_in_one_line.txt` hold many calls each. One call a line is easier to repair.

## For the owner

- The function in front of Express makes the check quieter for such servers. That is the careful side and `app.handle` and
  `app.fetch` already worked like that. I count it as right.

## How this was checked

- Base and head side by side on made-up apps, for the map and for `tool_ends`, messages, stored data and settings.
- The three examples of must-fix 1 and 2 were run on both. The lines quoted are what the comparison gave. The call to port
  9090 is what the design says about the map, since there is no comparison to run.
- Base and head on 135 published npm packages for the map: 6 differ. Five are ports, one is a function in front of
  Express that really answers by itself. `tool_ends`, messages, stored data and settings gave the same on the 122 packages that were
  through before my time limit, so the loop of must-fix 1 is rare in published code.
- My sixteen places, all in `client_server`. Noticed: `server/middleware.rs:230` and `:260`, `server/routers/plugins.rs:69`,
  `server/next.rs:184` and `:204`, `address.rs:105` and `:164`, `server/routers/listeners.rs:27`, `app/clients.rs:403`,
  `app/kept.rs:147`, `server/in_front.rs:126` and `:233`, `server/routers/join.rs:234`. Not noticed: the three above.
- All 267 tests of `client_server` and all tests of the crate pass at the head (4,841 passed, 5 ignored). None of them
  covers must-fix 1.
- Not run: Next.js itself, the full CI, an inspection of a whole app.
