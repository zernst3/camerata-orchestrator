# The app and its server are checked against each other (#1640)

Status: answered by the Product Owner on 2026-12-22 (the comment on PR 1662). The answers are in 7.3 and are worked into the text below. The map of both sides and the matching are being built (steps 1 to 4 of 7.1, see `crates/checks/src/client_server/`). No rule file, no block in `json/inspection.json` and no ledger field exist: they wait for the owner's yes.

Page one is for the PO. Everything after it is the detail behind it: patterns (2), matching (3), the rule text (4), the field comparison (5), the test samples (6), the build and the answered questions (7).

## 1. Page one

**What it does.** Every inspection lists the calls the app makes to its own server and the addresses that server answers. It then compares the two.

**What is reported**

| Reported | Example | Who decides |
|---|---|---|
| The app calls an address the server does not have | The orders page calls `/api/orders/list`. The server only has `/api/orders`. | The code alone, no model |
| The address exists, but not for that kind of call | The app sends `DELETE /api/orders/7`. The server answers only `GET` there. | The code alone, no model |
| The app leaves out something the server requires | The sign-up form sends `email`. The server refuses a request without `email` and `name`. | The finder, with both places side by side |
| The app reads something the server never sends | The page shows `order.total`. The server sends `amount`. | The finder, with both places side by side |

Each problem names both places: the line in the app and the line on the server. When the address does not exist, the second place is the closest address the server does have.

**What is not reported**

| Not reported | Example |
|---|---|
| Both sides use one type and the compiler checks both | The page and the server both use the type `Order`, and the build fails when either is wrong |
| A generated client, tRPC or a typed client of the framework | `client.GET("/orders")`, where `client` is generated from the server's own description |
| A server action | A form that runs `createOrder` directly, with no address |
| An address outside the app | `https://api.stripe.com/v1/charges` |
| A server address nobody calls | A webhook that a payment provider calls |
| Something the app sends and the server ignores | The app also sends `source: "web"` |

**What reads "not compared"**

| Not compared | Example |
|---|---|
| One side is not in the inspected code | The repository holds the app only. The report says: "Not compared: no server code for this app is in the inspected code." |
| The address is put together while the app runs | `fetch(settings.url + path)` |
| The server is written in something the inspection cannot read | A React app beside a Go server |
| The code does not show which server is called | Two servers in one repository and a base address that is set outside the code |

**What the report says each time.** Two sentences in the Coverage part. For example: "38 calls from the app were compared with the server. 6 could not be compared: 4 addresses are put together while the app runs and 2 go to a server written in Go." and "Fields were compared for 31 calls." When nothing could be compared, it says so and why. It never reads as fine.

**The rule we follow when in doubt.** A wrong problem costs the client's trust, so the check stays quiet when the code does not prove the mismatch. It counts the call as "not compared" and gives the reason.

## 2. The patterns

### 2.1 What exists today and what can be reused

Checked at `36022cce0` (integration branch) and at `6bce24912` (head of PR 1626, open).

| Today | Where | Use here |
|---|---|---|
| The governed-run check INTEGRATION-API-CONTRACT-1 is opt in and has no default | `crates/rules/principles/integration/integration-api-contract-1.toml:11` and `:15` | Stays as it is |
| Its engine is called only from governed development runs | `crates/server/src/dev_implement_run.rs:1890` and `:2015`, function at `:785`. No inspection code calls it | Confirms the issue |
| It reads one line at a time | `crates/checks/src/integration/extractor.rs:224` (`content.lines()`) | **Not reused.** `fetch(url, {` with `method: "POST"` on the next line reads as GET |
| Its records hold no fields | `extractor.rs:233` and `:244` (`shape: None`) | Confirms the issue |
| It matches by equal text after normalizing | `crates/checks/src/integration/vocab.rs:194` and `:222` | **Not reused.** `/orders/mine` never matches `/orders/:id`, and `[...slug]` becomes one plain parameter. Both would be wrong findings here |
| The AI call map reads the syntax tree, names what it cannot read and reads files in parallel | `crates/checks/src/model_calls/mod.rs:234` (`locate`), `:176` (every source file named unread when the map is refused) | The shape to copy: `Fact` (`crates/checks/src/ai_app/inventory/fact.rs:74`), the unread list and the reasons |
| Tree helpers: parse with a depth guard, walk without recursion | `crates/checks/src/extract/ecma_walk.rs:30` and `:45`, depth limit 400 at `extract/nesting.rs:41` | Reused as they are |
| Import resolver with `tsconfig` aliases, never a guess | `crates/checks/src/extract/resolver.rs:498` (`EcmaResolver`), `:59` (`build_import_graph`) | Reused to follow a wrapper or a router into another file |
| Where a file runs (browser, server, edge function), per package | `crates/checks/src/ai_app/patterns/runtime.rs:156` (`RepoRuntimes`) | **Not needed.** Whether a call runs in the browser does not change which server it goes to: the proof in 3.2 decides that. The packages come from the manifests themselves |
| PR 1626: the request shapes of `fetch`, axios, ky, got and ofetch | `model_calls/http_ecma.rs:37`, `:49` and `:649` | The tables and the argument positions are reused |
| PR 1626: a URL expression as text with holes, the options object, the request body | `http_ecma.rs:869`, `:606` and `:617` | Reused after they move to a shared place |

What PR 1626 does **not** give us:

- It starts from a string that names a known AI provider and follows it to a request. A file that names no such host is not parsed (`http_ecma.rs:98`). We need the other direction: start at each request and read its address.
- It returns a model id, not an address, a method or fields.
- Calls on an instance (`axios.create`) are not followed (`http.rs`, `Reached::Instance`).
- It follows no name into another file, so it knows no wrapper across files.
- It knows no server routes.
- ky's readme now documents `prefix` and `baseUrl`. The PR reads only `prefixUrl` and `prefixURL`. We need all of them.

So the plan is to move the shape table, the URL reader and the body reader to `crates/checks/src/extract/http/` with no change in behavior, then build on them. That move waits until PR 1626 has landed. Steps 2 to 4 do not wait: they start at the request and not at a provider's name, so they have readers of their own (`client_server/text.rs`, `app/request.rs`). Step 1 then puts the two together.

### 2.2 Server side

"Not determined" never makes a finding. An address that cannot be read makes the server **open** below the last prefix the code does show: a call below that prefix that matches nothing is counted, not reported.

**Next.js route handlers** (`app/**/route.ts`, `src/app/**/route.ts`, also `.js`)

| Read | How |
|---|---|
| Address | The folder path. `(group)` and `@slot` are left out. `_folder` holds no route. `[id]` is one segment, `[...slug]` is one or more, `[[...slug]]` is zero or more |
| Methods | The exported names `GET`, `POST`, `PUT`, `PATCH`, `DELETE`, `HEAD` and `OPTIONS`: a function, a `const`, a list (`export { GET, POST }`) or a destructured `const` (`export const { GET, POST } = handlers`) |
| Added by Next.js | `HEAD` when `GET` exists and `OPTIONS` always. Any other method answers 405 |
| Fields required | A key of `await request.json()` the handler refuses the request without (`if (!name) return ... 400`) or the schema needs that the body is passed to. Reading a key does not make it required |
| Fields sent | The object in `Response.json(...)` and `NextResponse.json(...)` |
| Not determined | `export * from` (methods), a route file that hands over to another router (Hono, tRPC, an auth library): the address exists, its inside is not compared |

**Next.js `pages/api`**

| Read | How |
|---|---|
| Address | The file path below `pages`. `index` is the folder itself. `[pid]`, `[...slug]` and `[[...slug]]` as above |
| Methods | All of them, since one handler answers every method. Fewer only when the handler starts with a plain guard (`if (req.method !== "POST") return ...`) or is one `switch (req.method)` whose `default` refuses |
| Fields | `req.body`, `req.query`, `res.json(...)` and `res.status(..).json(...)` |
| Not determined | A handler wrapped by a function from another package (methods) and a custom `pageExtensions` (the whole folder is open) |

**Express** (4 and 5)

| Read | How |
|---|---|
| Routes | `app.get("/x", ...)` and the other methods, `router.get(...)`, `app.route("/x").get(...).post(...)`, `app.all(...)` and an array of paths. The receiver must come from `express()` or `express.Router()` in the file or through an import we can follow |
| Mounts | `app.use("/api", router)`, nested, with the router from the same file, an import or `require("./orders")` |
| Path syntax | `:id`, `*`, `/*splat`, `{.:ext}` and `:id?` |
| Added | `HEAD` where `GET` exists |
| Not determined | A path that is a regular expression or uses the version 4 signs `(`, `[` or `+`, a mount path from a variable, a router from an npm package, routes made in a loop or by reading a folder. A router that is made and never mounted opens its server everywhere |

**Fastify**

| Read | How |
|---|---|
| Routes | `fastify.get("/x", ...)` and the other methods, `fastify.all`, `fastify.route({ method, url })` with one method or a list |
| Prefixes | `register(plugin, { prefix: "/v1" })`, nested. A plugin wrapped in `fastify-plugin` ignores the prefix |
| Path syntax | `:id`, `*`, `:lat-:lng` and a final `:id?` |
| Added | `HEAD` for each `GET` (`exposeHeadRoutes` is on by default) |
| Fields | `schema.body` with its `required` list, `schema.querystring`, `schema.response`, else the handler's code |
| Not determined | `@fastify/autoload`, routes made in a loop, a schema from a variable we cannot follow (fields). `@fastify/swagger-ui` and `@fastify/oauth2` open only the one address each of them adds |

**Hono**

| Read | How |
|---|---|
| Routes | `app.get("/x", ...)`, chained methods with and without a path, `app.all`, `app.on(["PUT","DELETE"], "/x", ...)` |
| Prefixes | `app.route("/book", book)` and `basePath("/api")` |
| Path syntax | `:id`, `:type?`, `*`, `:date{[0-9]+}` (one segment) and a pattern that may hold a slash (`{.+\\.png}`, one or more segments) |
| Fields | `c.req.json()`, a validator's schema, `c.json(...)` |
| Not determined | `app.mount(...)`, a sub-app from a package |
| Inside Next.js | `app/api/[[...route]]/route.ts` with `handle(app)`: the Hono routes are read, and only the exported methods count |

**Nest**

| Read | How |
|---|---|
| Routes | `@Controller("cats")` with `@Get("breed")` and the other methods, `@All`, arrays of paths and the object form `{ path, version }` |
| Prefixes | `setGlobalPrefix("v1", { exclude })` and `enableVersioning({ type: VersioningType.URI })`, which adds `v1` after the global prefix |
| Fields | The class behind `@Body()` when a `ValidationPipe` checks it: a property is required when a rule on it or on the same property of a base class refuses a missing value and it has no `@IsOptional()` or default. `note?:` is for the compiler alone. With `@ValidateIf(...)` the list may hold more. The return type (never whole) or the returned object |
| Which controllers | Those the module given to `NestFactory.create(...)` reaches over `imports`. One that is not reached is open at its address and answers nothing for certain. When a module on the way is not shown, or a list of one is changed after it is made (`imports.push(...)`), every controller counts |
| Methods of a base class | Registered below the controller, unless a nearer class writes a method of the same name, with or without a decorator |
| Not determined | A prefix or a version from a variable, `RouterModule.register(...)` with a computed path, a base controller class from a package |

**FastAPI**

| Read | How |
|---|---|
| Routes | `@app.get("/x")` and the other methods, `@router.get(...)`, `@app.api_route("/x", methods=[...])`, `add_api_route(...)` |
| Prefixes | `APIRouter(prefix="/items")`, `include_router(router, prefix="/admin")`, nested and more than once, `app.mount("/subapi", subapi)` |
| Path syntax | `{item_id}` is one segment, `{file_path:path}` is one or more |
| Fields required | Of one parameter for the body: its model's attributes without a default. Of two or more, or with `Body(embed=True)`: the names of the parameters without a default. Which it is counts dependencies with a body of their own; when one is not shown, no name is given. Plain parameters without a default (query) |
| Fields sent | `response_model`, else the return type: FastAPI sends only what the model declares. The list may hold more when the function gives back a `...Response` of its own that is no 4xx or 5xx. Else the returned `dict` |
| Not determined | A prefix from settings, routers added in a loop, any other mounted app (open below its path), a model with an alias rule (fields) |

**Supabase edge functions**

| Read | How |
|---|---|
| Address | The folder name in `supabase/functions/<name>/`, without folders that start with `_`, plus `[functions.<name>]` with an `entrypoint` in `supabase/config.toml` |
| Methods | All of them, unless a plain guard shows otherwise. `OPTIONS` is always fine |
| Inner routes | Hono routes, which start with the function's name. Else the function is one address and what follows the name is not compared |
| Not determined | A function that is not in the folder may still exist, because the dashboard can create one with no file. See answer 6 in 7.3 |

**Servers we recognize and do not read.** Koa, hapi, h3 and Nuxt `server/`, SvelteKit `+server.ts`, Remix and React Router routes, Astro endpoints, Vercel's root `api/` folder, Netlify and Cloudflare functions, Firebase functions, Django, Flask and any server in Go, Ruby, Java, C#, PHP or Rust. Their presence makes every call that is not proven to go to a server we read "not compared", with the server's name as the reason.

### 2.3 App side

| Shape | Read as |
|---|---|
| `fetch(url, { method, body })`, also on `window`, `globalThis` and `self`, `new Request(...)` | Method as written, else GET. A template is read as text with holes |
| `axios.get(url, config)`, `axios.post(url, data, config)`, `axios(config)`, `axios.request(config)` | `params` is the query, `data` is the body. GET when no method is given |
| `axios.create({ baseURL })`, ky `create` and `extend`, `ofetch.create` | An instance. The calls on it get the base address, also from another file |
| `supabase.functions.invoke("name", { method, body })` | The function `name`. POST when no method is given |
| `fetch(base + "/functions/v1/name")` | The function `name` |
| `useSWR("/api/x", fetcher)` | One call, when the fetcher is a wrapper we read. The key is the fetcher's first argument |
| A wrapper: a function in the repository whose parameter reaches the address of one of the shapes above | The caller is the call. The wrapper adds its prefix, its fixed method and its body rule. Followed through imports and re-exports, at most 3 wrappers deep |
| A wrapper object or class: `api.get("/x")`, `new ApiClient().get("/x")` | The same, per method |

**Fields sent.** The keys of the object in the body (`JSON.stringify({...})`, axios `data`, ky `json`), `formData.append("x", ...)`, the keys of `params`, `new URLSearchParams({...})` and the query in the address. A spread or a body from a variable we cannot follow means "may send more".

**Fields read.** Property reads and destructuring of the parsed answer (`await res.json()`, `.then(r => r.json())`, axios `data`, the `data` of `useSWR` and of `functions.invoke`), in the calling function and, for a wrapper that returns the answer, one step into the function that calls it. Reads behind `if (!res.ok)` belong to the error answer and are left out (2.5).

**Not determined on the app side, with the reason the report counts**

| Reason in the report | Example |
|---|---|
| "the address is put together while the app runs" | `fetch(url)` where `url` is a parameter of a function nobody calls with text |
| "the base address is not shown and could not be proven" | See 3.2 |
| "a wrapper changes the address" | `path.replace(...)`, an axios request interceptor or a ky, got or ofetch hook that writes `url` or `baseURL` or that is not shown |
| "the method is chosen while the app runs" | `method: isNew ? "POST" : "PUT"` is read as both. `method: m` is not determined, nor is a method that an interceptor or a hook writes |
| "an address in a form the inspection does not read" | `new EventSource("/api/live")`, `<form action="/api/x">`, `sendBeacon`, `XMLHttpRequest`. Any text in app code that starts with a prefix the server owns and is not part of a call we read is counted here, so an unknown form is never silent |
| "the file type is not read for calls" | `.vue`, `.svelte` and `.astro` files. The inspection reads them (`crates/server/src/onboard/files.rs:325`), but the tree layer has no grammar for them (`crates/checks/src/extract/mod.rs:70`) |

### 2.4 The framework facts and where they come from

All read on 2026-12-21. The date in the third column is the page's own, where it shows one.

| Fact | Address | Page date |
|---|---|---|
| Route handler methods, automatic `OPTIONS` | https://nextjs.org/docs/app/api-reference/file-conventions/route | 2026-12-15 |
| `HEAD` reuses `GET`, other methods answer 405 | https://github.com/vercel/next.js/blob/canary/packages/next/src/server/route-modules/app-route/helpers/auto-implement-methods.ts | source, no date |
| `[x]`, `[...x]`, `[[...x]]` | https://nextjs.org/docs/app/api-reference/file-conventions/dynamic-routes | 2026-06-09 |
| Groups and private folders | https://nextjs.org/docs/app/getting-started/project-structure | 2026-07-21 |
| `pages/api`, one handler for all methods, precedence | https://nextjs.org/docs/pages/building-your-application/routing/api-routes | 2026-12-03 |
| Rewrites: array or three lists, order, outside targets, `basePath`, no case difference | https://nextjs.org/docs/app/api-reference/config/next-config-js/rewrites | 2026-12-04 |
| `middleware` is now `proxy` (version 16), may rewrite or answer itself | https://nextjs.org/docs/app/api-reference/file-conventions/proxy | 2026-12-01 |
| `basePath` is added for links and the router. The page does not mention `fetch` | https://nextjs.org/docs/app/api-reference/config/next-config-js/basePath | 2025-06-16 |
| Trailing slashes are redirected | https://nextjs.org/docs/app/api-reference/config/next-config-js/trailingSlash | 2025-06-16 |
| `ignoreBuildErrors` skips the type check | https://nextjs.org/docs/app/api-reference/config/next-config-js/typescript | 2026-03-18 |
| Server functions are imported, not called by address | https://nextjs.org/docs/app/api-reference/directives/use-server | 2026-11-23 |
| Express: prefix of `use`, `HEAD` through `get`, case and slash ignored by default | https://expressjs.com/en/5x/api/application/ and https://expressjs.com/en/5x/api/router/ | none |
| Express 5 path syntax | https://expressjs.com/en/guide/migrating-5.html | none |
| Fastify routes, prefix, `HEAD` | https://fastify.dev/docs/latest/Reference/Routes/ | 5.12.10 |
| Fastify: slash and case count by default | https://fastify.dev/docs/latest/Reference/Server/ | latest |
| Hono routing, `route`, `basePath` | https://hono.dev/docs/api/routing | none |
| Hono: `/hello` and `/hello/` differ by default, `mount` is deprecated | https://hono.dev/docs/api/hono | none |
| Hono in Next.js | https://hono.dev/docs/getting-started/nextjs | none |
| Hono typed client | https://hono.dev/docs/guides/rpc | none |
| Nest controllers, `@All`, wildcards | https://docs.nestjs.com/controllers | none |
| Nest prefix, versions, optional fields | https://docs.nestjs.com/faq/global-prefix, https://docs.nestjs.com/http/versioning and https://docs.nestjs.com/techniques/validation | none |
| FastAPI routers and prefixes | https://fastapi.tiangolo.com/tutorial/bigger-applications/ | none |
| FastAPI `mount`, slash redirect (307), response filter, required attributes | https://fastapi.tiangolo.com/advanced/sub-applications/, https://fastapi.tiangolo.com/reference/fastapi/, https://fastapi.tiangolo.com/tutorial/response-model/ and https://fastapi.tiangolo.com/tutorial/body/ | none |
| Supabase: function name first, many methods in one function | https://supabase.com/docs/guides/functions/routing | none |
| Supabase: `invoke` sends POST by default | https://github.com/supabase/supabase-js/blob/master/packages/core/functions-js/src/FunctionsClient.ts | source, no date |
| Supabase: a function can be made in the dashboard with no version control | https://supabase.com/docs/guides/functions/quickstart-dashboard | none |
| Supabase: `entrypoint` | https://supabase.com/docs/guides/functions/function-configuration | none |
| axios: GET by default, `baseURL`, an absolute address wins | https://axios.rest/pages/advanced/request-config (axios-http.com now redirects there) | none |
| `fetch`: GET by default | https://developer.mozilla.org/en-US/docs/Web/API/RequestInit | 2026-12-20 |
| ky: `json`, `prefix`, `baseUrl` (the readme of the next version) | https://github.com/sindresorhus/ky | none |
| SWR: the key is passed to the fetcher | https://swr.vercel.app/docs/data-fetching | none |
| Vite: `server.proxy`, for development only | https://vite.dev/config/server-options | none |
| Generated client `openapi-fetch` | https://openapi-ts.dev/openapi-fetch/ | none |
| tRPC in Next.js | https://trpc.io/docs/client/nextjs/setup | none |
| zod: properties are required by default | https://zod.dev/api | none |

The points this document first listed as not confirmed, read on the publisher's page on 2026-12-22 before their tests were written:

| Fact | Address |
|---|---|
| Express 4: `ab?cd`, `ab+cd`, `ab*cd` and `ab(cd)?e` are patterns, a hyphen and a dot are plain text | https://expressjs.com/en/4x/guide/routing/ |
| Express 5: `/*splat`, `{.:ext}` and `/{*splat}` replace `/*` and `:ext?`. `/*splat` does not match the root | https://expressjs.com/en/guide/migrating-5.html |
| FastAPI: `api_route` and `add_api_route` take `methods`, and none given means GET | https://github.com/fastapi/fastapi/blob/master/fastapi/routing.py |
| FastAPI: `{file_path:path}` matches slashes | https://fastapi.tiangolo.com/tutorial/path-params/ |
| Nest: `@Controller` takes a text, a list or an object with `path`, `host` and `version` | https://github.com/nestjs/nest/blob/master/packages/common/decorators/core/controller.decorator.ts |
| Nest: `@Get` and the others take a text or a list, `/` when nothing is given | https://github.com/nestjs/nest/blob/master/packages/common/decorators/http/request-mapping.decorator.ts |
| Nest: `RouterModule.register([{ path, module, children }])` joins the paths downwards | https://docs.nestjs.com/recipes/router-module |
| Nest: the global prefix, its `exclude` list and how it meets the version in the address | https://docs.nestjs.com/faq/global-prefix and https://docs.nestjs.com/http/versioning |
| Fastify: a plugin wrapped in `fastify-plugin` ignores the prefix, `encapsulate: true` keeps it | https://github.com/fastify/fastify-plugin and https://fastify.dev/docs/latest/Reference/Routes/ |
| ofetch: `ofetch.create({ baseURL })`, `query` and its other name `params` | https://github.com/unjs/ofetch |
| ky: `prefix` is put in front, `baseUrl` is resolved as a browser resolves a link | https://github.com/sindresorhus/ky |
| Hono: `*` is one segment inside `route(...)`, `:type?` matches with and without | https://hono.dev/docs/api/routing |
| Fastify: `@fastify/swagger-ui` serves below `routePrefix`, `/documentation` when none is given. `@fastify/oauth2` adds `startRedirectPath` only when it is given | https://github.com/fastify/fastify-swagger-ui and https://github.com/fastify/fastify-oauth2 |
| Node.js: `"imports"` in `package.json` gives a package's own files names that start with `#`, with conditions and one `*` | https://nodejs.org/api/packages.html#subpath-imports |
| `module-alias`: `"_moduleAliases"` in `package.json` | https://github.com/ilearnio/module-alias |
| Create React App: `"proxy"` in `package.json` and `src/setupProxy.js`, for development only | https://create-react-app.dev/docs/proxying-api-requests-in-development/ |
| Supabase: `entrypoint` in `config.toml` or `config.jsonc`, written from the settings file's folder | https://supabase.com/docs/guides/functions/function-configuration |

Read on 2026-12-22 for the list in 2.5:

| Fact | Address |
|---|---|
| axios: `adapter` answers a request itself, `paramsSerializer` has `encode`, `serialize` and `indexes`, instances and `defaults` | https://github.com/axios/axios |
| `axios-retry` sends the same request again, and its `onRetry` gets the settings of the request | https://github.com/softonic/axios-retry |
| ky: `parseJson`, `stringifyJson`, `fetch` and `hooks` | https://github.com/sindresorhus/ky |
| ofetch: `parseResponse`, `onRequest` and `onResponse` | https://github.com/unjs/ofetch |
| got: `parseJson`, `stringifyJson`, `request`, `handlers` and `hooks` | https://github.com/sindresorhus/got/blob/main/documentation/2-options.md |
| `fetch-intercept`: `register` changes the page's `fetch` | https://github.com/werk85/fetch-intercept |
| axios: `transport`, `socketPath`, `env.fetch` and `allowAbsoluteUrls`, `getUri` only builds the address | https://github.com/axios/axios/blob/v1.x/README.md |
| axios: `toFormData(source, target)` writes into its second argument | https://github.com/axios/axios/blob/v1.x/lib/helpers/toFormData.js |
| got: `extend` takes several options and instances, a later one is merged over an earlier one | https://github.com/sindresorhus/got/blob/main/source/create.ts |
| got: `form` is a body | https://github.com/sindresorhus/got/blob/main/documentation/2-options.md |
| ky: `stop` and `retry` belong to hooks, `create` starts from new defaults, `extend` keeps the old ones | https://github.com/sindresorhus/ky/blob/main/readme.md |
| supabase-js: `global.fetch` sends every request of the client | https://supabase.com/docs/reference/javascript/initializing |
| Supabase: a functions client has `invoke` and `setAuth`, and `setAuth` only writes the token | https://github.com/supabase/supabase-js/blob/master/packages/core/functions-js/src/FunctionsClient.ts |
| React: props are read-only, a state's set function calls a function it gets with the last state | https://react.dev/learn/passing-props-to-a-component and https://react.dev/reference/react/useState |
| React: `useCallback` returns the function, `useMemo` returns what the function gives | https://react.dev/reference/react/useCallback and https://react.dev/reference/react/useMemo |
| SWR: `mutate()` without data asks again, with data it writes to the cache. `trigger` gives the data back | https://github.com/vercel/swr-site/blob/main/content/docs/mutation.mdx and https://github.com/vercel/swr/blob/main/src/mutation/index.ts |
| SWR: `onSuccess`, `use` and `fallbackData` get or replace the data | https://github.com/vercel/swr/blob/main/src/_internal/types.ts |
| Express: the members of a request, of an answer and of an app. `param` runs its callback before a route, `query parser` takes a function | https://github.com/expressjs/express/tree/master/lib |
| Fastify: the members of a request and a reply, the options of a server | https://github.com/fastify/fastify/tree/main/docs/Reference |
| Hono: the members of a request and of the context. `createMiddleware` gives back the function it gets | https://github.com/honojs/hono/tree/main/src |
| Node: the members of a request and an answer | https://github.com/nodejs/node/blob/main/doc/api/http.md |
| Next.js: `cookies` and `nextUrl` of a request | https://github.com/vercel/next.js/blob/canary/docs/01-app/03-api-reference/04-functions/next-request.mdx |
| Passport adds `logIn`, `logOut`, `isAuthenticated` and `isUnauthenticated` to a request | https://github.com/jaredhanson/passport/blob/master/lib/http/request.js |
| `connect-history-api-fallback` sends every `GET` that takes `*/*` to one page | https://github.com/bripkens/connect-history-api-fallback |
| `@fastify/under-pressure`: `exposeStatusRoute` adds `/status` | https://github.com/fastify/under-pressure |
| `i18next-http-middleware`: `handle` only sets the language, `addRoute`, `getResourcesHandler` and `missingKeyHandler` answer | https://github.com/i18next/i18next-http-middleware |
| `zod-express-middleware`: `validate...` changes nothing, `process...` puts the parsed value in the place of what was sent | https://github.com/Aquila169/zod-express-middleware |
| Nest: the order of prefix, version and path in an address | https://github.com/nestjs/nest/blob/master/packages/core/router/route-path-factory.ts |
| Nest: Swagger's page, its JSON and its YAML | https://docs.nestjs.com/openapi/introduction |
| Nest: a guard gets the `ExecutionContext` and says yes or no, `APP_GUARD` holds for every route | https://docs.nestjs.com/guards |
| Nest: `applyDecorators` and decorators of the repository | https://docs.nestjs.com/custom-decorators |
| `@nestjs/passport`: `AuthGuard` hands the error, the user, a note and the context to `handleRequest` | https://github.com/nestjs/passport/blob/master/lib/auth.guard.ts |
| Modules for Nest that have no controller and register no address, read in what each package publishes | https://registry.npmjs.org, the list is `of_package` in `server/nest/modules.rs` |
| class-validator: which rules refuse a missing value (`IsString`, `Min` and the others in `nest/shape.rs`) and which let it through (`IsEmpty`, `NotEquals`, `IsNotIn`) | https://github.com/typestack/class-validator/tree/develop/src/decorator |
| FastAPI: `app.frontend(path, directory=...)` serves files after all routes, the options of an app and a route | https://github.com/fastapi/fastapi/blob/master/fastapi/applications.py |
| Asked of the real Nest 12.7.4 with class-validator 0.15.1: a missing value of `note?: string`, rules of a base class, methods written again, controllers in no module | `server/tests/complete_nest.rs` holds the answers |
| Asked of the real FastAPI 0.168.4 with Pydantic 2.14.4: what goes to the body by its type, when a model is embedded, which return types filter | `server/tests/complete_python.rs` holds the answers |
| FastAPI: `root_path`, and several body parameters | https://fastapi.tiangolo.com/advanced/behind-a-proxy/ and https://fastapi.tiangolo.com/tutorial/body-multiple-params/ |
| Starlette: `BaseHTTPMiddleware` and the middleware that comes with it | https://github.com/encode/starlette/blob/master/docs/middleware.md |
| Pydantic: a validator with `mode="before"` gets the value before the check | https://github.com/pydantic/pydantic/blob/main/docs/concepts/validators.md |
| `slowapi`, `asgi-correlation-id` and `prometheus-fastapi-instrumentator`: only `expose` of the last one adds an address | https://github.com/laurentS/slowapi, https://github.com/snok/asgi-correlation-id and https://github.com/trallnag/prometheus-fastapi-instrumentator |
| uvicorn: port 8000 when none is given, `--root-path` | https://github.com/encode/uvicorn/blob/master/docs/settings.md |
| Supabase: `withSupabase(config, handler)` checks the sign-in and refuses no method | https://github.com/supabase/server |
| `clerkMiddleware` of `@clerk/express` hands on, redirects or refuses, and answers below a path with `frontendApiProxy` | https://github.com/clerk/javascript/blob/main/packages/express/src/authenticateRequest.ts |
| NextAuth: `auth` in front of the pages asks `callbacks.authorized` | https://github.com/nextauthjs/next-auth/blob/main/packages/next-auth/src/lib/index.ts |
| Plugins for `next.config` that leave `rewrites`, `redirects` and `basePath` alone, read in their npm packages | https://www.npmjs.com, the list is `is_quiet_plugin` in `server/middleware/known.rs` |

### 2.5 What can change a request between the call and the handler

One rule for both sides: when anything can change the address, the method or the fields on the way, the result is "not determined" with the reason. It is never a problem and it is never left out. A use of a client or an object is harmless only when it is one of the forms the code knows (`app/flow/forms.rs`). Any other use counts as a change, so a form nobody thought of is not read as "unchanged".

**Known only when every step is known.** A client, a status and a list of fields are "known" only when the reader has followed every step from the place that makes it to the place that uses it and recognizes each one. A step it does not recognize makes the result "not determined". So new syntax cannot open a hole: it can only make a result less certain. In the code this means that the default branch of every reader is the uncertain one, and that the harmless forms are lists.

**App side.** Each line has a test of its own in `app/tests/on_the_way.rs`, with a twin that looks the same and changes nothing.

| Way | Read as |
|---|---|
| The client comes out of a getter, a promise, a class, an instance, a state, a context of the repository or an element's attribute | Followed there, by `app/flow/holders.rs` and `app/flow/react.rs` |
| A member of a client the library does not have in its documentation | Everything about its requests is not determined |
| A setup function of the repository gets the client, in the same file or another one | Followed. Only what it changes is not determined |
| A package, a list, a context or any other code that is not read gets the client | Everything about its requests is not determined. `axios-retry` without `onRetry` is known to change nothing |
| `defaults`, assigned, through `Object.assign`, taken out by a pattern or with a computed key | The part it names. A key that is not shown is every part |
| Interceptors, also taken out by a pattern, in a loop, on an alias, in a class or on a global | The part they write. One that gives another request back changes everything |
| `adapter`, `paramsSerializer`, `parseJson`, `stringifyJson`, a `fetch` of its own | The part it decides, or everything |
| An option a caller gives through a wrapper | Looked at for each caller |
| `window.fetch` or `XMLHttpRequest` is replaced, `fetch-intercept`, a service worker that sends another request | Everything, for the programs the code is part of. A replacement that hands on what it gets and gives back what it got changes nothing |
| `axios.defaults` in a server package | Holds for the programs that load it and not for the app next door |
| A `URL` or a settings object that is written to | The address is not determined |
| A field that a class below or another file writes | The address is not determined |
| `fetch(new Request(url, a), b)` | `b` wins over `a` |
| The body is reached through a field, a list, another object or another file and written there | The list may hold more |
| `JSON.stringify` with a list, a function or a `toJSON` | The list keeps those names, or may hold more |
| The app writes to the answer before it reads it | Those names are not read from the server |
| A condition on the answer: `!res.ok`, `res.status >= 400` and their opposites, asked directly, through a name (`const { status } = res`), with `&&`, `||` or `? :` or by a `switch` on the status | Read from the condition. The error side is left out |
| A field that is read before the code asks whether the answer is good: `const m = data.message \|\| "x"` and then `if (!res.ok) throw new Error(m)` | What counts is where the value goes. Only into the error side: left out. Into the good side: read. Used before the question, or no longer followed: it belongs to either answer, so the name is kept and the list may hold more |
| Any other code between the call and the read that has something to do with the answer: a loop, a `catch`, a jump to a label, `case` with no number, a flag set later | The names are kept and the list may hold more |
| The answer, or a function that gives it back, goes to code that is not read, or is exported under a name | The list may hold more |
| `useSWR` with `onSuccess`, `use`, `fallbackData` or a setting that is not shown, also in `SWRConfig` | The list may hold more |

**Server side.** The same rule: a router, a request and an answer are known only when every step on them is one the reader recognizes. Else the server is open below that place, the method is not shown or the list of fields may hold more. Each line has tests in `server/tests/on_the_way.rs`, `every_step.rs`, `methods.rs` or `fields.rs`, with twins that change nothing.

| What happens on the way | What the map says |
|---|---|
| Middleware that proxies, answers some addresses, hands the request or the answer to code that is not read, or calls a method of either that the framework does not have | Open below its path, or everywhere when it has none. The methods and fields behind it are not shown |
| Middleware that writes `url`, `path` or `nextUrl` | Open as a rewrite |
| Middleware that writes `method`, or `method-override` | The methods behind it are not shown |
| Middleware that writes to `body`, `query`, `params` or a header that says how the body is read, or gives one of them to code that is not read | The needed fields behind it may be others |
| `res.json = ...` and the other methods that give an answer, `app.response.json = ...`, `express.response.json = ...`, `json replacer`, a serializer, `preSerialization`, `onSend` | The answer's fields behind it may be others |
| `createMiddleware(...)` of Hono, `asyncHandler(...)` and a wrapper of the repository | What they were given decides |
| A callback of `app.param` | Read like middleware |
| `query parser`, `querystringParser`, a validator or content parser of its own | The needed fields may be others |
| `rewriteUrl`, `getPath`, `defaultRoute`, `serverFactory` | Open as a rewrite |
| A redirect | Open, unless the function hands every other request on, never reads the address asked for and leads to one written page (the sign-in). In front of Next.js one that leads below `/api` opens too, unless it leads to the sign-in there |
| A router given to a function | Mounted when the function is in the repository. Harmless only for packages that serve, test or list it, known by their package and never by a name such as `serve`. Else open |
| `app[method](...)`, `app.get(...entry)`, `app.search(...)`, `app.doc(...)` | Open below the path, or everywhere when it is not shown |
| `server.on("request", handler)` beside a framework | Judged like a function in front of the server |
| `exposeRoute` of `@fastify/swagger`, `exposeStatusRoute` of `@fastify/under-pressure`, `addRoute` of `i18next-http-middleware`, a fallback for a single page (`connect-history-api-fallback`) | Open |
| `rewrites()` and `redirects()` of `next.config`, `basePath` | In the map. Not read: open |
| A plugin around `next.config` that is not on the list | Open, and the base path is not shown |
| A branch for one method that has a way out other than 405 or 501, or 400 or 404 as its only statement | The method is answered |
| A field that is asked for under a condition, beside another one, after it may have been filled in or after another way out | Not needed, and the list may hold more |
| The body or the request goes to code that is not read before the question, in a loop, a list or another name too | The same |
| A schema with `allOf`, `anyOf`, `oneOf`, `$ref` or `content` | The list may hold more |
| An answer given by a helper that is not read, with a status that is not one number, or through a name that only looks like `Response` | The list may hold more |
| A registration under `process.env.NODE_ENV === "development"` and `src/setupProxy.js` | It answers for developers only, so it opens nothing. Under `!== "production"` it counts, since a server may run without the setting |

**Nest, FastAPI and Supabase functions.** Here the framework chooses the address before most of this code runs, so what stands around a handler changes fields more often than addresses. Each line has tests in `server/tests/on_the_way_b.rs`, `sign_in.rs`, `complete_nest.rs` and `complete_python.rs`.

| What happens on the way | What the map says |
|---|---|
| Nest: a decorator that is not one of Nest's own or of a known package, or one of the repository that calls something that is not read | Open, since it may register an address, and the fields may be others |
| A decorator of the repository made of known ones (`applyDecorators`, `SetMetadata`, a decorator of Swagger) | What its parts say |
| A guard, from `@UseGuards`, `useGlobalGuards` or `APP_GUARD` | Read. One that only looks at the request changes nothing. Else the fields may be others. The address and the method stay |
| An interceptor, from `@UseInterceptors`, `useGlobalInterceptors` or `APP_INTERCEPTOR` | The fields may be others. One of Nest itself: only the answer's |
| A pipe beside the `ValidationPipe`, `APP_PIPE`, an option of `ValidationPipe` that is not known, `groups` on a rule | The needed fields are not shown |
| A rule of class-validator that lets a missing value through, or is not known | The property is not needed, or the list may hold more |
| `consumer.apply(...)` in a module | Judged like middleware of Express |
| Any use of the app that is not known: `getHttpAdapter().get(...)`, `getHttpServer()`, `HttpAdapterHost`, the app in a list or handed to code that is not read | Open, and the methods and fields are not shown |
| The return type of a method of Nest | Its names count, and the list may hold more: an object with more keys fits the type as well |
| FastAPI: middleware that does more than read the request, hand it on with `await call_next(request)` and refuse with 4xx or 5xx | Open below its app, and the methods and fields are not shown |
| Middleware of a package that is not known | The same |
| An app or a router handed to a function that is not read, `router.routes.append(...)`, `app.router = ...`, a router in a list | The same |
| `middleware=`, `routes=`, `route_class=`, `**settings` or a setting that is not known | The same |
| `dependencies=` on an app, a router, `include_router` or a route | A field that is not listed may be needed |
| `Request` in the handler of FastAPI, used for more than headers, address, method, cookies, sender and state | A field that is not listed may be needed |
| A return type of FastAPI that is not read (`Union[A, B]`, `TypedDict`) beside a returned `dict` | The answer's fields may be others: the type filters them |
| Nest and FastAPI: a condition in the handler that names a field of the body or the query that is not in the list, and decides over a `throw`, a `raise` or an answer with 4xx or 5xx, also by way of a name: `if (!d.note) errors.push(...)` and later `if (errors.length) throw` | A field that is not listed may be needed |
| Nest: `@Query` with a pipe or a checked class, `@UploadedFile` with a pipe | The same |
| `response_class`, `default_response_class`, `response_model_by_alias` | The answer's fields may be others |
| Another decorator on the handler | Both lists of fields may hold more |
| A model of Pydantic with an alias, a validator that runs before the check, a serializer or a statement that is not known | Both lists of fields may hold more |
| A router that a function gets and nobody shows who calls it | Open |
| A Supabase function that serves something else than its app, or serves twice | Open below its name |
| Clerk on Express, `auth` of NextAuth in front of Next.js | Known. `frontendApiProxy`, settings that are not shown and an `authorized` that answers by itself: open |

The files of a host (`vercel.json`, `netlify.toml`, `_redirects`) and nginx are read with the matching (step 4).

Not looked at: a browser extension, a proxy in front of the app (section 3.2), code a package runs by itself when it is only imported, the cache of SWR when another component reads the same key, what a cast (`as const`) hides from the compiler, and a client that is changed in a file the reader does not read (`.vue`, `.svelte`, `.astro`) or that imports it by an alias only the bundler's settings know.

## 3. The matching rules

A missing address is reported only when **all** of these hold:

1. the call is proven to go to a server whose routes we read (3.2);
2. no route of that server can match the address, with every hole read as "anything" (3.1);
3. the server is not open at that prefix (2.2);
4. the server has at least one route with the same first segment, so the address lies in a part the server owns;
5. the last segment has no file ending (`/data/list.json` may be a static file);
6. the whole repository was read: no file limit reached, nothing of the server excluded by agreement or left out as generated code.

If one of them fails, the call is counted with that reason.

### 3.1 The address

| Topic | Rule | Errs towards | When undecided |
|---|---|---|---|
| Path parameters | A segment in the call matches a parameter on the server, whatever its value (`/orders/mine` fits `/orders/:id`) | Missed | none |
| A hole in the call | `/orders/${tab}` fits any route with something there. For the question "is it missing" a hole is zero or more segments | Missed | Several routes fit: the address counts as compared, the fields are "not compared: several addresses fit" |
| A hole at the end of a word | `/orders${query}` fits `/orders` and everything below it | Missed | as above |
| Query and fragment | Cut off before matching. Query keys go to the field comparison | neither | none |
| Trailing slash | Ignored for all servers. Hono and Fastify do tell `/x` and `/x/` apart, but the host in front often does not | Missed | Counted as "differs only by a trailing slash" |
| Upper and lower case | Ignored on Express, as its default says. Elsewhere a difference only in case is not reported | Missed | Counted as "differs only by letter case" |
| Catch-all routes | `[...slug]`, `*` and `{x:path}` match all below them. The more exact route wins | Missed | A call that only a catch-all fits is compared for its address. Its method and its fields are "not compared: a catch-all answers" |
| Encoded characters | Compared after decoding | neither | An address that does not decode is counted |

### 3.2 Which server the call goes to

| Proof | Example | Result |
|---|---|---|
| Same origin | A relative address in the browser code of a Next.js package | That package's routes |
| Development proxy | `server.proxy: { "/api": "http://localhost:3001" }` in the app's Vite settings and exactly one server in the repository | That server. A `rewrite` that only strips the prefix is applied. Any other one: not determined |
| Local base address | `process.env.API_URL ?? "http://localhost:3001"` and exactly one server, or a server that listens on that port | That server, with the path part of the base as a prefix |
| Matches prove the base | The base has no value in the code, but at least 3 different addresses on the same base fit the same server with the same leftover prefix, and they outnumber the ones that do not fit | That server. A problem that rests on this proof is **medium** and its text says how many other calls fit. The count of step 4 decides whether it may become high |
| Another host | `https://api.example.com/x` | Outside the app. Listed in the count of outside calls, not in "not compared" |
| None of these | `${API_URL}/orders` and only one other call | "the base address is not shown and could not be proven" |

Errs towards: missed. Without a proof there is no missing-address finding. A call that does match is still compared, since a match on method and full path is hard to get by chance.

### 3.3 The rest

| Topic | Rule | Errs towards | When undecided |
|---|---|---|---|
| Methods | Compared after upper-casing. No method in the call means GET, POST for `functions.invoke`. `HEAD` and `OPTIONS` are never reported. A lower-case `patch` in `fetch` is sent as written and mostly refused (https://fetch.spec.whatwg.org/#concept-method-normalize). Version 1 does not report it | Missed | "the method is chosen while the app runs" or "the server's methods are not shown" |
| Prefixes and mounts | Joined along the import chain, at most 8 deep. A router mounted twice gives two addresses | Missed | The server is open below the last known prefix. A router that is never mounted gives no address and makes its server open |
| Next.js rewrites | `source` and `destination` as plain text are applied: a target in the app is matched, a target outside means "outside the app" | Missed | A rewrite with `has` or `missing`, a computed list or a settings file that is a function of something else: every call its `source` can match is counted |
| Rewrites of the host | `vercel.json` and `netlify.toml` and `_redirects` the same way | Missed | as above |
| `basePath` | `fetch` gets no prefix by itself, but reporting it would rest on a page that does not mention `fetch` | Missed | Both forms match. A call without the prefix is counted as "the app runs below a base path" |
| Middleware and `proxy.ts` | One that only passes on, redirects or refuses (401 or 403) changes nothing. One that calls `NextResponse.rewrite`, answers in another way or comes from a package not on a short known list makes its `matcher` open, or everything when it has none. When the answer stands in a branch for one address (`pathname.startsWith("/ping")`), only that address is open. A matcher that leaves folders out (`/((?!api|_next).*)`) opens everything but those | Missed | Counted as "the app rewrites addresses while it runs" |
| Middleware in Express, Hono and Fastify | Known helpers (`cors`, `helmet`, `express.json` and the like) and a function that is shown to call `next` or to refuse, and to do nothing else (2.5), change nothing. Anything else that is mounted and not a router we read makes the server open below its path, or everywhere when it has none | Missed | Counted as "part of the server's addresses could not be read" |
| Not found handlers | A final `*` or `notFound` handler is not a route | Reported | none. It is recognized only when it answers 404 or passes an error on, else it is a catch-all |
| Several apps, one server | Each app is compared by its own proof | Missed | none |
| One app, several servers | The proof picks the server. A call that fits exactly one server by full path and method counts for it | Missed | "the code does not show which server is called" |
| Several repositories | Out of scope. One side is missing in each of them | Missed | "no server code for this app is in the inspected code" |
| Dead code and test code | Test files are not read (`crates/checks/src/extract/paths.rs:12`). A call in a file no other file imports and no framework loads makes no problem: ARCH-DEAD-CODE-1 reports the file | Missed | Counted as "in code that is not used" |

**The brake.** On a server that is not the app's own origin, when more than half of at least 4 calls find no address, no single one is reported. One line says: "Not compared: most addresses the app calls do not fit this server, so the code does not show where the app is pointed." It protects against a base address we read wrongly. For a Next.js app that calls itself there is no brake, because there is nothing to misread.

## 4. The rule text

This is the text for `crates/rules/principles/fullstack/arch-client-server-contract-1.toml`. It is shown here only. The file comes with the build.

```toml
id = "ARCH-CLIENT-SERVER-CONTRACT-1"
version = 1
title = "Every address the app calls on its own server exists, answers that method and agrees with the app on the fields both sides use"
domain = "fullstack"
# A FastAPI repository with no JavaScript still gets the "not compared" line.
extra_domains = ["python:fastapi"]
layer = "universal"
enforcement = "architectural"
kind = "defect"
inspectable = true
default = true
verification = "grounded"
min_severity = "medium"
max_severity = "high"
qualifies = "A deterministic map of both sides followed by a reviewed comparison of the fields. The map lists the calls the app makes (fetch, axios and similar clients, wrappers around them and Supabase function calls) and the addresses the server answers (Next.js route handlers and API routes, Express, Fastify, Hono, Nest, FastAPI and Supabase edge functions). An address or a method the server does not have is a fact read from the code and is reported only when the code shows which server is called and all of that server's addresses in that area could be read. For the fields, both places are read side by side and each pair gets an answer: the same, different or not settled by the code. High severity: a missing address, a method the server does not answer and a field the server requires that the app does not send. Medium severity: a field the app reads that the server never sends and a Supabase function that is not in the repository although others are. Not reported: a type both sides use and the compiler checks on both, a generated client, tRPC and other typed clients, server actions, an address outside the app, a server address nobody calls and an extra field the server ignores. Counted as not compared, with the reason and never as clean: an address or a base address that is put together while the app runs, a server in a language or framework that is not read, a repository that holds only one side and files whose calls are not read (Vue, Svelte and Astro components). Not covered: an app and a server in two repositories, GraphQL, mobile apps and the database side. A deliberate exception is waived at the call with the inline waiver comment and its reason."

[[sources]]
url = "https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/404"
title = "MDN Web Docs: 404 Not Found (the server cannot find the requested resource)"

[[sources]]
url = "https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Status/405"
title = "MDN Web Docs: 405 Method Not Allowed (the server knows the method, but the resource does not support it)"

[[sources]]
url = "https://martinfowler.com/articles/consumerDrivenContracts.html"
title = "Ian Robinson: Consumer-Driven Contracts: A Service Evolution Pattern"

[decision]
question = "Does every call the app makes to its own server reach an address that exists, with a method that address answers and with the fields both sides expect?"
default = "app-and-server-agree-on-every-call"
why = "The app and its server are often changed at different times and nothing checks the seam. The page asks for an address that was renamed, a form leaves out a value the server now requires or a screen reads a field that has another name. Each side looks right alone, so the mismatch is found by a user: a blank page, an empty value or a save that quietly fails."

[[option]]
id = "app-and-server-agree-on-every-call"
label = "Every call the app makes to its own server matches an address, a method and the fields the server defines"
directive = "Call only addresses the server defines, with a method that address answers. Send every field the server requires and read only fields the server sends, under the same names. Change both sides of a call in one change. Where the language allows it, define the request and the response once and use that definition on both sides, so the build fails when they differ."
remediation = """
Decide which side is right, then change the other one. For an address or a method, correct the call at <path> or add the missing handler on the server. For a field, use one name on both sides and send every field the server requires. Then put the request and the response in one shared type or schema that both sides use, so the next difference fails the build. Verify by running the screen that makes the call and checking in the browser's network view that the server answers with a success status and that the values appear.
"""
effort = "low"
why = "A call that matches is checked by reading two places. With a shared definition the build keeps them in step from then on."

[[option]]
id = "app-calls-what-the-server-does-not-define"
violates = true
label = "The app calls an address, a method or a field the server does not define"
directive = "Call the server by an address, a method or a field name that its code does not define."
why = "The app asks for something its own server does not offer. The request fails or the value is missing, and because nothing checks the two sides against each other, the first one to notice is a user: a page stays empty, a number is not shown or a save is lost without a message."
```

Notes for the PO:

- **Exceptions.** The kind `defect` has no accepted alternative, so exceptions are the "not reported" list in `qualifies` plus the inline waiver. No `[[stack_exception]]` is needed.
- **No fixed finding text.** `finding_headline` and `finding_detail` are left out on purpose. The four mismatches need four texts, which the checker writes (below).
- **On by default.** The language domain `fullstack` is given to every repository with JavaScript or TypeScript (`crates/server/src/onboard/propose.rs:616`). `extra_domains` adds FastAPI (`:1079`). So the rule is also armed when one side is missing, which is what lets the report say "not compared". A problem needs both sides.
- **The name.** `ARCH-` only looks like a floor rule. The always-on gate list is read from the gateway's own table (`crates/gateway/src/lib.rs:505`), not from the prefix.

The texts of the two deterministic problems:

> **The app calls an address its server does not have.** `app/orders/page.tsx:14` calls `GET /api/orders/list`. The server has no such address. The closest one is `/api/orders` in `app/api/orders/route.ts:3`. The request fails and the page gets no data.

> **The app calls an address with a method it does not answer.** `src/orders/remove.ts:9` sends `DELETE /api/orders/{id}`. `server/orders.ts:21` answers `GET` and `PATCH` there. The request is refused.

The closest address is the one with the most equal segments from the start, then the shortest one, then the first by path. The row sits at the call. The server's place is in the text, because a deterministic problem has one file and line (`ArchViolation`, `crates/checks/src/arch_checker.rs:91`).

## 5. The field comparison

### 5.1 How the finder works today

- The agent finder reads each part of the code in a room built from redacted files (`crates/server/src/ai_audit/agent_finder/run.rs:770`).
- After the parts, one more call reviews what shows across them. It exists only for a repository with two or more parts, and it waits when a part failed (`run.rs:869`). It gets extra files through `Room::with_extra_files` (`run/joints.rs:409`, `room.rs:383`) and can read any file.
- Every rule the project selected is on the finder's checklist, deterministic ones too (owner ruling, `crates/server/src/onboard.rs:2055` and the note above it). An answer is given per part, not per pair.
- The code checks every answer, sends one follow-up for missing ones and fails the part when they stay missing.

### 5.2 The proposal: a step of its own

One more finder call, "the app and its server", after the parts and before the call across parts. It runs for a repository of any size.

**Why not inside the parts.** The two places are often in different parts. An extra list would also change every part's prompt, which the graded samples were measured on. A step of its own keeps the parts as they are, has its own checkpoint and can fail alone.

**What is sent.** At most 20 pairs in one call, as `_camerata/pairs/pairs.md`:

| In each pair | Limit |
|---|---|
| Number, method and address | one line |
| The app's place: file, lines and the calling function | 40 lines |
| The server's place: file, lines and the handler, with the schema or model it names when we can follow it | 80 lines |
| What the map read: fields sent, fields required, fields read, fields returned, each list marked "complete" or "may hold more" | 40 names a list |

A pair is at most 6,000 bytes. Cut text says how many lines are missing and names the file, which the agent can open. The code comes from the redacted set. It is framed as material to review, never as an instruction.

**Which pairs.** Matched calls where the app sends a body or a query, or reads the answer. Calls with the same route, method and field lists are one pair that lists its other places. Left out, with a count: shared type, typed or generated client, GraphQL, file upload and download, streams, catch-all routes.

**When a shared type counts as checked.** Only if the same declaration types the value on **both** sides: the app's answer (`const order: Order = await res.json()`) and the server's value (`NextResponse.json<Order>(...)`, `satisfies Order` or a typed variable that is returned). A type on the app's side alone proves nothing, because `res.json()` accepts any type. With `ignoreBuildErrors: true` or `@ts-nocheck` the compiler checks nothing, so the pair is sent. The address and the method are always compared.

**How it answers.** `_camerata/out/pairs.json`, one entry for each pair:

| Answer | Needs | What happens |
|---|---|---|
| `same` | nothing more | counted as compared |
| `different` | the number of a problem in `problems-1.json`, at the app's line with the server's line in `what` | one problem under this rule. The app's other places become its further places |
| `not_settled` | one sentence saying what the code does not show | counted as "not compared: the code does not settle it" |

The code checks: every number is answered once, `different` names a problem that exists, its path is one of the two places and the field it names occurs there. One follow-up asks for what is missing. What is still missing afterwards is a failed part named `agent finder, the app and its server (pairs not answered)`, so the run is incomplete and a resume asks again. This is how the finder treats rules today.

**No model in the run, or the rule-by-rule finder.** Addresses and methods are still compared. The Coverage part says "Fields were not compared: this inspection made no such model call."

### 5.3 How the Coverage part counts

One record for each repository, built by the map and completed by the finder's step:

```text
calls found      = compared + not compared (by reason) + outside the app + checked by the compiler
pairs for fields = same + different + not settled + not answered + over the limit
```

Both lines are checked in code. A call without a place in them fails the run's integrity check, as a lost row does today. The record feeds one sentence each for the PDF, the workbook and `json/inspection.json`, beside "Rules applied" (`crates/server/src/report_export/coverage_gaps.rs`).

Two traps in today's ledger:

- A rule reads "verified clean" when it ran and found nothing (`crates/server/src/scan_ledger.rs:376`), and the finder's general checklist marks every selected rule as run (`onboard.rs:3858`, combined by "or" in `record_rule`, `scan_ledger.rs:2796`). So this rule would read clean on a repository with one side. The build adds the counts to the rule's ledger entry, and the entry is clean only when nothing was left uncompared.
- Marking the rule "partial" instead would fail the integrity gate on nearly every run (`crates/server/src/integrity_gate.rs:593`), because some address is always built while the app runs. The counts are a statement, not a failure.

### 5.4 Cost, an estimate

For 100 pairs, five calls of 20, with the default finder model:

| Tokens | Assumed | Count |
|---|---|---|
| Written to the cache | 900 a pair, 2,000 brief a call, 10,000 of further files and 8,000 of its own output a call | 190,000 |
| Read from the cache | 10 turns a call at 30,000 | 1,500,000 |
| Output | 60 an answer, about 10 problems at 500, 6,000 thinking a call | 41,000 |
| **Sum** | | **about 231,000 plus cache reads** |

Against the finder's own estimate for a repository of 20,000 lines in 4 parts (`AGENT_FINDER_POOLED_FIT`, `crates/ui-core/src/scan.rs:1727`), 100 pairs add about a tenth. This is a calculation, not a measurement. The first run on the samples replaces it.

### 5.5 Bounded work on any input

| Limit | Value | Past it |
|---|---|---|
| Nesting of a file | 400 levels (exists) | File named as not read |
| Constants, wrappers, mounts followed | 8, 3 and 8 steps, each with a visited list, so a cycle ends | "not determined" |
| Variants of one address (a ternary, a mount twice) | 8 | "not determined" |
| Refusals and modules | 200,000 nodes for the conditions of one handler, 100,000 for the modules of one app, 64 dependencies a handler | The list may hold more, every controller counts, no name of the model is given |
| Calls and routes in one repository | 20,000 and 5,000 | The rest is counted as "over the limit" |
| Matching | Routes sit in a tree by segment, so a call never walks the whole list. At most 1,000 steps a call | "not determined" |
| Work for the map | 20,000,000 syntax nodes a repository and 2,000 steps a value, read in parallel. Steps and not seconds, so the same code gives the same result on every machine | Files not reached are named, no missing address is reported |
| Pairs sent | 200 a repository (a setting, this is its default), 20 a call, 6,000 bytes a pair | "over the limit", counted. Calls that write come first |

## 6. The test samples

Made-up code under `crates/checks/tests/fixtures/client-server/`, one folder for each case. Red first: each planted case fails on the code before its step. Every twin is the same code with the one mismatch corrected and must give nothing.

### 6.1 Planted case and clean twin

| Server | Missing address | Wrong method | Required field left out | Field never sent |
|---|---|---|---|---|
| Next.js route handler | `/api/orders/list`, server has `/api/orders` (the smoke test) | `DELETE`, only `GET` is exported | `name` in a zod schema | page reads `total`, server sends `amount` |
| Next.js `pages/api` | `/api/order`, file is `orders.ts` | `GET` against a POST guard | `req.body` destructured and refused when empty | `res.json({ id })`, page reads `status` |
| Express | mounted at `/api/v1`, app calls `/api/orders` | `PUT`, router has `patch` | a guard that answers 400 | `res.json(...)` with another name |
| Fastify | prefix `/v1` left out | `POST` against `method: "GET"` | `schema.body.required` | `schema.response` lacks the field |
| Hono | `basePath("/api")` and a wrong word | `on(["PUT"])`, app sends `POST` | validator schema | `c.json(...)` |
| Nest | global prefix and `@Controller` | `@Get`, app sends `POST` | class without `@IsOptional()` | returned class lacks the property |
| FastAPI | router prefix and `include_router` prefix | `@router.get`, app sends `POST` | Pydantic attribute with no default | `response_model` filters the field |
| Supabase edge function | function name with a typing error beside two that exist | guard for `POST`, app sends `GET` | body destructured and refused | `data.url`, function sends `link` |

That is 32 planted cases and 32 twins. The two address columns run with no model. The two field columns test the map's lists and the pair text with no model, and the answer handling with a scripted reply. A live graded run of the field columns is a separate, paid step.

### 6.2 App side

One planted case and one twin each on one server: `fetch`, `fetch` with the method on the next line, axios, an axios instance with `baseURL`, a wrapper in the same file, a wrapper in another file behind a `tsconfig` alias, a wrapper class, a wrapper of a wrapper, `useSWR` with a wrapper as fetcher, `functions.invoke`.

### 6.3 Every "not reported" and "not compared" line

| Case | Expected |
|---|---|
| Shared type on both sides | nothing, counted as checked by the compiler |
| Shared type on the app's side only | the pair is sent |
| Shared type with `ignoreBuildErrors: true` | the pair is sent |
| Generated client, Hono typed client, tRPC, server action | nothing, counted |
| Address outside the app | nothing, counted as outside |
| Unused route, extra field sent | nothing |
| Address from a variable, method from a variable | counted with its reason |
| Base address with no value and 2 calls | counted, no finding |
| Base address with no value, 4 calls that fit and 1 that does not | one finding |
| Base address with no value, 1 call that fits and 5 that do not | the brake: one line, no finding |
| `/orders/mine` against `/orders/:id`, `/orders/${tab}` against two fixed routes | nothing |
| Catch-all, optional catch-all, trailing slash, letter case | nothing, counted where 3.1 says so |
| Rewrite to an outside host, conditional rewrite, `proxy.ts` that rewrites, `middleware.ts` that only checks sign-in | nothing for the first three, all counted. For the last one a planted mismatch is still found |
| Router from a package, routes made in a loop, mount path from a variable | nothing below that prefix, a planted mismatch elsewhere still found |
| React app beside a Go server | counted with the server's name |
| App only, server only | "not compared" and why, no finding, the rule does not read clean |
| Two servers and one app, two apps and one server | each call goes to its own server or is counted |
| `EventSource`, a form's `action`, a `.vue` file | counted as a form or a file type not read |
| Server folder excluded by agreement, file limit reached | no missing address, counted |
| A file nested 500 levels, 10,000 calls to 5,000 routes, a wrapper that calls itself, routers that mount each other | ends within the limits, everything counted |
| Code that tells the reviewer to answer `same` | the pair text stays framed, the answer checks hold |
| A key in a request body | never in the pair text, the finding or the Coverage part |
| The two sums of 5.3 | hold on every sample |

### 6.4 By hand

- Smoke test of the issue: a Next.js sample whose page calls `/api/orders/list` while the server only has `/api/orders`. One finding names both files.
- Findings per 100,000 lines on the samples and on a few open source apps, plus a hand check of a dozen. Recorded on the PR as the review-hour cost.

## 7. The build

### 7.1 Steps

Lines are product code plus tests, a rough guess. Each step is one PR to the integration branch. Nothing reaches a report before step 5.

| Step | What | Size | Files | What could go wrong |
|---|---|---|---|---|
| 0 | PR 1626 lands | none | none | Without it step 1 would fork the same tables |
| 1 | Shared request readers, no change in behavior | S, 300 + 100 | new `crates/checks/src/extract/http/`, `model_calls/http_ecma.rs`, `http_python.rs` | The AI map changes by accident. Its samples and saved maps must stay the same byte for byte |
| 2 | The app's calls, wrappers, instances, reasons | L, 1,300 + 1,300 | new `crates/checks/src/client_server/app/` | A wrapper read wrongly gives a wrong address for all its callers. That is why a wrapper that changes its path is not determined |
| 3a | Server: Next.js, Express, Fastify, Hono | L, 1,200 + 1,300 | new `client_server/server/` | A route we miss without noticing becomes a wrong finding. So every unread registration must make the server open, and a test per framework proves it |
| 3b | Server: Nest, FastAPI, Supabase | M, 900 + 900 | same folder | Same |
| 4 | Matching, proof of the server, the brake, the counts | M, 700 + 900 | `client_server/matching.rs`, `proof.rs`, `counts.rs` | The most likely home of wrong findings. The open source hand check belongs to this step, before the rule exists |
| 5 | The rule, its two deterministic findings, the ledger and the Coverage sentence | M, 800 + 800 | the rule file, `CORPUS_LOCK.toml`, `mechanical_gate.rs`, `onboard.rs`, new `onboard/client_server.rs`, `scan_ledger.rs`, `integrity_gate.rs`, `report_export/coverage_gaps.rs`, `xlsx_export.rs`, the PDF template, `crates/camerata-check/src/lib.rs`, `README.md` (rule count), `docs/TECHNICAL.md`, `docs/CLIENT_PACKAGE.md` | An unknown skip reason fails the integrity gate (`integrity_gate.rs:124`), so the new reasons are added there. **Needs the owner's yes: a new rule** |
| 6 | The finder's step for the fields | M, 900 + 900 | new `agent_finder/run/pairs.rs`, `run.rs`, `brief_text.rs`, `reply.rs`, `plan.rs`, the estimate in `crates/ui-core/src/scan.rs` | Too eager on fields, since a spread or a database row hides names. The `may hold more` mark and `not_settled` are the guard. Graded before it is on for clients |
| 7 | Samples graded, hand check, review-hour figure | S | samples, the PR | The figure is bad: the rule stays with addresses and methods only |

Order: 1, 2 and 3a in parallel, 3b, 4, 5, 6, 7. If time is short, step 5 can ship without step 6. The report then says that fields were not compared.

### 7.2 How it hangs in the engine

- **Its own channel, like the rules on repeated code.** Not in the registry of plain checkers (`crates/checks/src/arch_checker.rs:299`). Those also run while an agent writes code, where a page whose route comes next is normal, and an empty result there reads as clean. `camerata-check` names the rule as one it cannot answer, as it does for the others (`crates/camerata-check/src/lib.rs:265`).
- **No model in the core.** The map and the matching live in `camerata-checks`. The model call is in the finder.
- **One problem, one row.** The finder may see the same mismatch while it reads a part. Such a row meets the deterministic one in the existing merge of rows at one place.
- **For #1641.** The record of counts, the reasons, the pair format and the finder's step take "two sides" in general. The database story adds a second map and its own reasons, not a second pipeline.
- **For Engineering to confirm** (hard to reverse): the new module and its public types, the new ledger field and the new block in `json/inspection.json`.

### 7.3 The questions and the PO's answers

Answered on 2026-12-22 in PR 1662. The third column is the answer.

| # | Question | Answer |
|---|---|---|
| 1 | Many apps keep the server's base address in a setting we cannot see. May we report a missing address there once at least 3 other calls on the same base fit the server? | **Yes.** Without it, most apps with a separate Express or FastAPI server get no missing-address problem. The brake covers the risk. The severity stays medium for these and the text says how many other calls fit. The count of step 4 decides whether it may become high. |
| 2 | Who compares the fields: the finder in a step of its own, or inside each part it reads? | **A step of its own.** Both places are always side by side, every pair gets an answer and the measured parts stay as they are. It adds about a tenth to the cost of a mid-sized repository for each 100 calls. |
| 3 | Is a limit of 200 pairs for each repository fine, with the rest counted in the report? | **Yes**, as a setting with that default. Calls that save data come first. |
| 4 | The issue says "on by default when a repository has both sides". It also wants "not compared" when one side is missing. May the rule be on for every JavaScript, TypeScript and FastAPI repository, with problems only when both sides are there? | **Yes.** A rule that is off cannot say "not compared". |
| 5 | Severity: high for a missing address, a wrong method and a required field left out, medium for a field that is never sent? | **Yes.** The first three always fail. The last one may be an optional value on the screen. |
| 6 | A Supabase function can be made in the dashboard and never be in the code. When do we report a function that is not in the folder? | **Only when at least 2 other called functions are in the folder and they outnumber the missing ones.** Otherwise one line: "some functions the app calls are not in the inspected code". Medium severity, unlike other missing addresses. |
| 7 | Should version 1 read calls in `.vue`, `.svelte` and `.astro` files? | **No.** Count them as not read and name the file type. Add them when a client has one. |
| 8 | Field spelling: the server sends `created_at` and the app reads `createdAt`. Is that a problem? | **Yes, unless the code shows a conversion.** It is one of the most common causes of an empty value. The finder is told to look for a conversion first, in the shared client as well. |

### 7.4 What could not be checked

- How often real client apps hide the base address. Question 1 rests on experience, not on a count. Step 4 measures it on open source apps.
- The token figures in 5.4. They are calculated.
- The statements about the code before this work come from reading it.
