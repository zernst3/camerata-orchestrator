Cloud review (Missing tests client_server)
Head: 421391ff5b4cbe641a61c3bfb4ff39d5e1696a38
VERDICT: APPROVE

**All three must-fixes are closed. The comparison of AI tools says the same again as before the whole piece, a service gets
only the ports where its own app listens and wrong rows stand under "Wrong today" or are repaired. Two things under
"Later" are worth a step soon: the new search for the port has no limit on its work, and it no longer finds the port of an app
that a class holds.**

Read: `2cea6cf53`, `c3e43feb8` and `421391ff5`, which are the answer to my first review. The other ten commits since
`34231ce77` belong to "Missing tests comparisons" and get their own review.

Paths are in `crates/checks/src/client_server`. The examples are short and made-up code. No model was run.

## My must-fixes

**1. The loop: closed.** I compared 22 small apps with AI tools or messages on the state before the whole piece and on this one: the same result to the
last line, for descriptions, lists, runs and the final sentences. 18 of them have a loop with `var` or with a name from before it. In `client_server` the older name
isn't known any more after such a loop, now also with `var`, in a function that has the name as a parameter and with `in`. A loop with
its own `const` changes nothing outside.

**2. The port: closed.** `Bun.serve`, `net` and `http` with a function of their own give no port beside a Hono or Express app. The
port of the app itself is found in 14 of 18 usual forms that I tried, among them `https`, `http2`, socket.io around the server, an app from
another file, an async `build()`, Fastify with `await app.listen(...)` and a server of its own around Next.js. For the others
see "Later" 2.

**3. The rows: closed.** Three readings are repaired. The handler of Hono without an address is right against the real
package: alone it answers only `/`, below `/x` only `/x`, with a base only the base, and a mounted app before it changes nothing. When
anything with an address stands before it, the map stays careful. The other rows have what is true in the line above them.

The three breakages that no test noticed are noticed now.

## Must fix

None.

## Later

1. **The search for the port has no limit on its work** (`server/routers/listens.rs`, `answers`). It follows every call in
   the function that a server gets, eight steps deep, and looks at the same function again each time. Ten functions that each
   call seven of the others took 12 seconds in a test build, before it was under 0.1. With more it grows by the seventh power. `limits.rs` says that the
   map is bounded on any input. I count it as "Later" because I had to build such code: none of 88 published packages got slower, and a made-up
   parser with 25 functions behind a server took under 0.1 seconds. The repair is small: remember which functions were looked at, or count the
   steps like `MAX_ROUTER_USES`.
2. **Ports that were found and are not any more.** No port is the careful answer, so nothing wrong comes of it. But a call with
   `http://localhost:3000` finds no service then. The likely ones first:
   - An app that a class holds: `const one = new App(); one.app.listen(3000)`, also with `http.createServer(one.app)`. One of the
     88 packages lost its own port that way.
   - `let app; function start() { app = express(); app.listen(3000); }`.
   - A server that is made in a helper and given back: `make().listen(4000)`.
   - `const server = http.createServer(); server.on('request', app)`, or a server that a condition chooses.

   The report names only the settings object with a name and `export default` of Bun. These four belong beside them.
3. **Three conditions that no test holds.** An app that is handed to code that isn't read counts as one with an address before
   the handler (`server/routers/effects.rs`, `sets_address`). A server counts only when it comes from Node or `spdy`, and a
   helper around the app only when it is a known one (both in `listens.rs`). One row each.

## For the owner

Nothing.

## How this was checked

- The first head and this one side by side on 56 small apps for the map and on 88 published npm packages. Five
  packages differ, all in ports: port 0 is gone in two, ports of other servers are gone in two and one lost its own (see "Later" 2).
- I switched off 19 conditions of the new code, three of them the gaps from my first review. 16 were noticed.
- Hono without an address was run with the real package in six forms.
- All tests of the crate pass at this head (4,864 passed, 5 ignored).
- The checks on GitHub had not started yet when I wrote this.
- Not run: a whole inspection.
