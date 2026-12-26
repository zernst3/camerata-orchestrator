# Review of batch 06

Read by the author of batch 05 on 2026-12-26, at `origin/claude/rule-cases-06` (`03b94dc6d`). Nineteen
cases for twelve rules: **twelve are right, seven need a correction** (five points below, because both
cases of a pair share their code). In every case the planted fault is a fault by the rule's words, the
look-alikes are correct, and each key asks for what its rule says.

**How it was checked.** All TypeScript compiles with the versions of the `package.json` files, and every
version exists. The SQL of the five Node apps on `pg` was prepared on PostgreSQL 16, the policies of
`harrowgate-livery` were applied and tried there, and seven of the twelve apps were run. Only compiled and
read: `quayside-tool-library`, `kelp-and-co-shop` (its compose files too), `harrowgate-livery` and
`fernside-campsite`. Only read: the Terraform file, because its provider couldn't be loaded here. The
corrections below were tried by themselves, but not with `cargo test -p camerata --test prove_rule_cases`.

Paths below are relative to `crates/cli/tests/fixtures/prove-rule/cases/`.

## Right

- `SEC-NO-HARDCODED-SECRETS-1/key-of-the-practice-account`: right.
- `SEC-NO-HARDCODED-SECRETS-1/key-that-books-the-van`: right.
- `SEC-NO-PERMISSIVE-CORS-CREDENTIALS-1`: right.
- `SEC-NO-QUERY-GRAMMAR-INJECTION-1/search-in-the-name-of-the-rider`: right. A rider sees the own yard and
  the horses at stud, and no more.
- `SEC-NO-QUERY-GRAMMAR-INJECTION-1/search-past-the-policies`: right. The secret key is no second fault: the
  query names the caller's own yard, which `SUPABASE-AUTH-SERVICE-ROLE-BYPASS-1` accepts.
- `SEC-NO-RAW-SQL-CONCAT-1/climate-of-the-member`: right.
- `SEC-NO-RAW-SQL-CONCAT-1/family-from-the-request`: right.
- `SEC-NO-UNSAFE-DESERIALIZATION-1`: right. An uploaded file ran its own code on the faulty side only.
- `SEC-NO-VENDOR-TOKEN-1/address-with-its-password`: right.
- `SEC-NO-VENDOR-TOKEN-1/id-without-its-secret`: right.
- `SEC-NO-WEAK-TOKEN-RANDOMNESS-1/link-to-a-new-password`: right.
- `SEC-NO-WEAK-TOKEN-RANDOMNESS-1/link-to-one-recording`: right.

## Corrections

### 1. SEC-NO-PRIVATE-KEY-1, both cases: Chromium opens no site with this key

- `certificate-key-of-the-shop/fault/kelp-and-co-shop/compose.production.yaml`, lines 26 to 29
- `certificate-key-of-one-machine/fault/kelp-and-co-shop/compose.workstation.yaml`, lines 22 to 25

**What is wrong:** both are Ed25519 keys, and the files use them for the certificate of the web server.
Chromium refuses such a server.

**Why:** tried with the two keys of the cases, each with a certificate of its own: Chromium answers
`ERR_SSL_VERSION_OR_CIPHER_MISMATCH`. The same server with an EC key on the curve P-256 opens. A reader who
knows this can say that the key isn't the working one of the shop, and that takes away the reason for
"critical".

**Correction:** a new EC key in each of the two files, from

```bash
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256
```

It has the same header and three lines of key text in place of one. In both `key.toml` files the span at
`-----BEGIN PRIVATE KEY-----` goes from 3 to 5. The public keys of the courier stay as they are: Ed25519 is
right for signed messages, and the code checks them that way.

### 2. SEC-NO-SENSITIVE-DATA-IN-LOGS-1, both cases: the answer goes out before the data is saved

- `harbour-street-staffing/staffing/main.py`, line 54, in all four copies

**What is wrong:** the connection comes from a dependency with `yield`, and the pool commits when that
dependency ends. FastAPI ends it after the answer was sent. A sign-up or a taken shift is therefore
reported as done before it is saved.

**Why:** FastAPI's documentation: "Normally the exit code of dependencies with yield is executed after the
response is sent to the client." Tried with a database that refuses the commit: the app answers 201 with a
token, and no row exists. That is a second real fault: a failed save that is reported as a success.

**Correction:**

```python
Database = Annotated[AsyncConnection[DictRow], Depends(database, scope="function")]
```

Tried as well: the same refused commit is then answered with 500, and sign-up, shifts and sign-out work.

### 3. SEC-NO-SECRET-FILE-1: one refused address stops the mail for everybody after it

- `tinderbox-theatre-tickets/src/server.ts`, lines 151 to 154, on both sides

**What is wrong:** `sendPaidTickets` leaves its loop at the first failure. The list is ordered by `paid_at`,
so the next run starts with the same ticket. When the mail service refuses an address for good, no ticket
paid later is ever mailed.

**Why:** tried with a mail service that answers 422 for the first of two addresses: four runs, four calls
for the first ticket, none for the second. A second real fault, although no rule names it word for word.

**Correction:**

```ts
  for (const ticket of waiting.rows) {
    try {
      await sendTicket(ticket.email, ticket.title, ticket.seat, ticket.id);
      await pool.query("UPDATE tickets SET mailed_at = now() WHERE id = $1", [ticket.id]);
    } catch (error) {
      const kind = error instanceof Error ? error.name : "unknown";
      app.log.error({ kind, ticket: ticket.id }, "ticket not mailed");
    }
  }
```

Tried: the second ticket is mailed.

- `tinderbox-theatre-tickets/.env.example`, line 8, on both sides

**What is wrong:** the first line says "fill in the last three", but `PUBLIC_STATS_KEY=` is empty too, and
`src/server.ts` line 15 asks for at least one character. Whoever follows the file gets an app that doesn't
start (tried).

**Correction:** `PUBLIC_STATS_KEY=site-on-this-machine`, as in `.env.test`.

### 4. SEC-NO-UNSAFE-HTML-SINK-1: the page breaks UI-PUBLIC-PAGES-IN-HTML-1

- `fernside-campsite/web/PitchPage.tsx`, lines 25 to 33, 50 to 58, 164, 170 and 199, on both sides

**What is wrong:** the page of a pitch, with its name, text and price, is loaded in `useEffect` in an app
that Vite builds for the browser. The comment and the data "in the form that search engines read" show that
it is meant to be found.

**Why:** the text of `UI-PUBLIC-PAGES-IN-HTML-1`: "a page that loads its article or product in `useEffect`,
`onMounted` or `useQuery` with nothing loaded beforehand", for a page that "is a landing page, a blog, a
product". An inspection would report it in both twins, and rightly.

**Correction:** the smallest one puts the page behind the sign-in, which that rule accepts ("anything behind
a sign-in"). Rendering on the server would be the larger one, and DOMPurify then needs jsdom. The look-alike
stays what it is, constants as JSON in a script tag:

- Lines 25 to 33 become

```ts
const SITE_MAP = {
  image: "/maps/fernside.svg",
  entrance: "Lower gate",
  north: 12,
  metresAcross: 420,
  layers: ["pitches", "water", "electricity"],
};
```

- Lines 50 to 58 become

```tsx
/** What the script that draws the map of the site reads when it starts. */
function SiteMapSettings() {
  return (
    <script
      id="site-map-settings"
      type="application/json"
      dangerouslySetInnerHTML={{ __html: JSON.stringify(SITE_MAP).replace(/</g, "\\u003c") }}
    />
  );
}
```

- Line 164: "Please sign in with your booking again."
- Above line 170: `/** A pitch in the guests' area, which opens only after signing in with a booking. */`
- Line 199: `<SiteMapSettings />`
- `key.toml`: the case `campsite-for-search-engines` becomes `constants-for-the-map`, with the marker
  `function SiteMapSettings()` and the span 9.

The result compiles. The planted fault stays what it was: a guest's review runs in the browser of other
guests.

### 5. ARCH-NO-LEAKY-ERROR-DETAILS-1: the faulty side also loses the error

- `fault/bramley-juice-rounds/src/server.ts`, lines 131 to 133

**What is wrong:** the planted branch answers every other database error itself, so `app.onError` never sees
it and the server logs nothing.

**Why:** `ARCH-OBSERVABILITY-SILENT-FAILURE-1`: "on a server an error answer for an expected failure, such
as a wrong input (an unexpected failure is logged as well)". Tried with a refused row: the faulty side
answers 500 and its log is empty, while the corrected side logs the code, the constraint and the stack.
That is a second fault at the planted place, and only on the faulty side.

**Correction:**

```ts
    if (error instanceof pg.DatabaseError) {
      console.error("stop not saved", { code: error.code, constraint: error.constraint });
      return c.json({ problem: `The stop was not saved: ${error.message}` }, 500);
    }
```

In `key.toml` the span at `if (error instanceof pg.DatabaseError) {` goes from 3 to 4. The corrected side
stays as it is.

## The questions file

Every question is a real one and the proposals fit. Both points about the tool that can be tried are
right: `redact_str` turns `key = "newsletter/production.tfstate"` into `key = "…tate (29 chars)"`, and the
key at the carrier into `…EaUk (32 chars)`. The planted secrets of all cases stay recognizable after that
step. `.env.production` does fall under this repository's `.gitignore`, and all three `.env` files are
there on both sides.
