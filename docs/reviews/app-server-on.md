# Cloud review (app and server comparison on)

Head: e32bcbbce7a5602016e90a5336ac5f12d6e04a1b

VERDICT: CHANGES

Read: `git diff 1e162fe2d e32bcbbce`, all 43 files. Run with made-up code: 18 whole inspections with a
scripted agent, the pairing and the texts on their own, the signs on 60 ways to write a server or a call.
No model was asked. The core holds: a comparison that fails never takes the findings of the parts with
it. Four things have to change before it is on for everybody. The first and the third let the report read
clean where nothing was compared, the second sends a reader to the wrong field and the fourth lets a
refused comparison lock a paid inspection.

## Must-fix

### 1. A server the signs do not know switches the comparison off and the rule reads clean

**Where:** `crates/server/src/app_server/signs.rs` (`OTHER_SERVER`, `SCRIPT_SERVER`,
`SERVER_IN_AN_APP_LANGUAGE`, `CALL`) and `onboard.rs` line 2908.

**Input:** an app with ``fetch(`/orders/${id}`)`` that reads `due_date`, and a Go server:

```go
r := gin.Default()
r.GET("/orders/:id", func(c *gin.Context) { c.JSON(200, gin.H{"id": 1, "total": 2}) })
```

**What happens:** no list is asked for and nothing is compared. The estimate holds nothing for it, the
report has no `app_server` block and ARCH-APP-SERVER-AGREE-1 reads **clean** for the repository. Only the
operator gets the line "nothing to compare". When I add an `openapi.yaml` to the same repository and change
nothing else, the same scripted agent gives the high row "The app reads what the server does not send". So
one true difference is lost. The head before found it whenever the comparison was switched on.

It is no rare case. With a plain `fetch` in the app, no server is seen in any of these:

- Go: gin, echo, fiber
- Java and Kotlin: JAX-RS (`@Path` with `@GET`), Micronaut, Javalin
- Python: bottle, a lambda handler
- PHP: Slim, a plain script, WordPress `wp_ajax_`
- Ruby: Grape
- Rust: warp, poem
- C#: FastEndpoints
- Swift and Dart: Hummingbird, dart_frog
- JavaScript: `export async function handler(event)`, `module.exports.orders = async (event)`,
  `serverless.yml`, routing-controllers, tsoa, AdonisJS 5, Strapi, a hapi route file, a Remix loader
- Scala: Play `conf/routes`
- GraphQL resolvers without one of the listed packages

Calls that are not seen with an Express server next to them: `jQuery.ajax`, `$('#x').load`,
`this.api.get('/orders')`, ofetch, wretch, alova, needle, `useFetcher`, `HttpURLConnection`, Volley, a
Retrofit interface in a file of its own, a Rails form helper, `session.get` in Python, `client.Do` in Go.

The same happens when the only server file is one the inspection leaves out. With `server.js` marked as
generated the comparison is off and the rule reads clean. `not_listed.rs` has a gap for exactly this case
("they say that they are generated", too large, excluded by agreement, a submodule that was not fetched),
but the signs run first and look only at the type of a file that is not read.

**What it needs:** in doubt the signs have to say yes. That costs one list for each part and the estimate
says so. Two ways, best both:

- Say no only on proof. A repository with code in a language of servers (Go, Java, Python, PHP, Ruby, Rust,
  C#, Scala, Elixir) counts as a server unless nothing in it can answer. Only repositories of app code alone
  need a sign. A file that is left out and may hold a server counts too.
- When the signs say no, the rule must not read clean. It should read as not assessed with the reason "no
  call to a server of this inspection was seen", in the report and in the client's package, not in a line
  for the operator alone.

### 2. A row names the wrong field with certainty

**Where:** `crates/server/src/app_server/rows/level.rs`, `shift()`, with `at_another_level` in `fields.rs`.

**Input:** the app reads `id` and `total` of an order. The server answers `total`, `customer.id` and
`customer.name`.

**What happens:** the row says "The answer holds `id` one level deeper, as `customer.id`" and the fix says
that the code should read `customer.id`. That is the customer's number, not the order's. Whoever follows it
shows or saves the wrong record and nothing fails. The head before said that the answer does not hold `id`,
which is right.

The same in the other directions, all with the certain text:

| The app wants | The server has | The fix says |
|---|---|---|
| `customer.id`, `customer.name` | the order's `id`, `name` | read `id`, `name` |
| `owner.name` | the order's `name` | read `name` |
| `total` | `orders.total` of a list | read `orders.total` |
| the server asks for `id` | the app sends `customer.id` | the server reads `customer.id` |

The design (section 8) asks for the careful text here: "the row says what each side has and asks for a look
at one real answer first." The careful text exists and is right. It is only not chosen.

**What it needs:** `shift()` is certain only when the whole answer moved. A name of the call that stands at
its own level on the other side shows that it did not: in the example `total` matches, so there is no
wrapper around the answer. For one moved name alone, certain only for a known wrapper (`data`, `result`,
`payload`, `body`) or when all names the app reads moved the same way and there are at least two of
them. Everything else gets the careful text. A row of the table above has to say that the name is not there
at that level, with the place of the like-named field as a hint.

### 3. An empty list of the server reads clean

**Where:** `crates/server/src/app_server/stage.rs`, the new `is_open` with `NO_SERVER`.

**Input:** an app that calls `/orders/{id}` and a `server.js` with `app.get('/orders/:id', ..)`. The agent of
the part writes a whole list with the app's call and no address of a server.

**What happens:** the operator's line says "1 calls listed, 0 compared, 1 not compared" and "addresses 1
missing in the lists". So code read the address and knows that the list is short. All the same the rule
reads **clean**: the call has the reason `NO_SERVER` and the list counts as whole. The head before kept the
rule open here. The new exception is meant for a call to a server outside the inspection. The server is
inside.

**What it needs:** `NO_SERVER` leaves nothing open only when the map read by code has no address either
(`map_check.rs` knows it already) and no code file is a gap. Otherwise the call stays open as before.

### 4. A refused comparison locks the export for a client and no way leads out

**Where:** `crates/server/src/ai_audit/agent_finder/run/compare.rs` (`failed_pass`) with
`hold_compare_app_and_server` in `run_store.rs`.

**Input:** an inspection for a client in which every part ends well. The one call that checks the
difference again is refused by the model, each time.

**What happens:** the findings are all there, but the export says "This inspection did not run to
completion, so it cannot be exported for a client: 1 part failed (.., agent finder, the app compared with
its server). Run it again; nothing was written." A resume asks the same question again and gets the same
refusal. A resume with `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER=false` does so too, because the run keeps
what it started with. So the only way out is a second paid inspection with the comparison off. An
answer that cannot be read has a milder end than a refusal: it leaves the rule open and the export works.

The design says that a failed step makes the inspection incomplete "like any failed part". That was fair
for something an operator had switched on. On by default, the same inspection without the comparison would
have been delivered.

**What it needs:** a refusal or a failure that stays after a resume leaves the differences "not
confirmed" and the rule open, with the reason in the report and without the lock. Or a resume with the
comparison switched off drops the second look and its failed part and keeps the lists already paid for. A
stop at the spend limit or an outage may stay as it is, because a resume does finish it.
