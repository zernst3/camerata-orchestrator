# Missing tests of the comparisons in `crates/checks`

Started from `436a2a49b`.

## How the gaps were found

A copy of the seven folders was changed in about 23,200 small ways, one at a time: a condition is always true or never
true, a limit is off by one, a branch of a `match` is left out, a function gives nothing back, a line is left out. Each
change ran against the tests that reach it. What no test noticed is a gap, and only such a change was the reason for a
new test. The new cases ran against the same changes, so each file of cases is known to notice some that nothing noticed
before.

Not every unnoticed change is a gap. Many change nothing that can be seen (a counter of steps, a check that a later one
repeats), so the numbers below say where to look and are no goal.

## How the new tests look

The cases stand in text files beside the tests: a line of code and what the comparison must say of it, or a small app and
its whole result. A test runs a whole file and shows every line that differs at once. A new form of code is one more line.
`ends_shared.rs` holds the two readers of such files and their own tests.

## 1. `client_server`

7,086 changes that a test could notice, 2,973 not noticed before. The new cases notice 766 of them.

What no test held before, with a change that nobody noticed:

- **Addresses.** An address with an IPv6 host and a port (`!port.ends_with(']')` left out), an empty host, `//host/a`,
  a base that is empty or `null`, a query in the middle, letters written as numbers (`\u00fc`).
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

Still open. None of them calls a right address wrong:

- `const b = await read(req)` and `await save(request)`: the list of needed fields says that it is complete, although
  the whole request went to code that isn't shown. `save(req.body)` says that there may be more. No check for clients
  reads these fields today; whoever starts to use them should repair this first.
- FastAPI isn't among the servers that are recognized and not read, while Flask, Django and Starlette are.
- `HTTP://LOCALHOST:3001` counts as another host.
- `ky.create().extend().extend()` gives no call and no word about it, `api[method]("/a")` neither when the address has
  one short part.
- Silent for the whole server although only a part is unclear: `req.app.get("db")` in a middleware of Express,
  `export default auth(…)` of NextAuth, `matcher: [{ source }]` of Next.js.
- Settings of SWR behind a name, `useRef(options)`, `fetch(url.href)` and a list element (`L[0]`) are "not known".
- Not looked at again: what an app reads from an answer (`app/answer/asked*`, 208 of 433 changes unnoticed) and
  `handler/needs.rs`. Both are about fields, which no check for clients reads yet.
