# Second reader's review: batch 10

Read on 2026-12-26 at commit `b36746995` of `claude/rule-cases-10`: 14 cases for 11 rules. **11 are right,
3 need a correction.** Two of the three share one mistake, and the third is only a sentence in a key.

I ran the cases as well: the Python tests and the type checker, and every Express, NestJS and Next.js app on
both sides (type check with TypeScript 7.1.2, then built or started, with a local database where one is
needed). Of the Next.js screens in `JAVASCRIPT-NEXT-DUAL-API-1` only the build was run, not a sign-in.

Paths below start at `crates/cli/tests/fixtures/prove-rule/cases/`.

## Corrections

### 1. JAVASCRIPT-EXPRESS-SECURITY-HEADERS-1, both cases: the app says that a proxy stands in front

- **Where:** `app.set("trust proxy", 1);` in `tern-harbour-berths/src/server.ts`:
  - `papers-from-storage/fault` line 33, `papers-from-storage/right` line 35
  - `papers-from-the-app/fault` line 35, `papers-from-the-app/right` line 35
- **What is wrong:** by the rule's text the right answer for `fault` can be "not determined", and the key
  counts that as a miss.
- **Why:** the rule says "When the repository shows a proxy, a CDN or a gateway in front of the app but not
  its header settings, the answer is \"not determined\"." This line shows one. Express documents the number
  as "Use the address that is at most `n` number of hops away from the Express application", and says that
  `0` means "there is no reverse proxy" (<https://expressjs.com/en/guide/behind-proxies.html>). So `1` says
  that there is one, and its header settings are nowhere in the repository.
- **Correction:** delete the line in all four files. Nothing else depends on it: the rate limit then counts
  by the address of the connection, which is right for an app that shows no proxy. No marker and no span
  of the two keys touches the line.

The rest of both cases is right: the headers are missing and present as the keys say, and the severities
follow the text.

### 2. JAVASCRIPT-NEST-DTOS-VALIDATION-PIPE-1: the note of a look-alike says what the code doesn't do

- **Where:** `key.toml` line 38, the look-alike `page-number-from-the-query`.
- **What is wrong:** the note says "ParseIntPipe turns it into a number and refuses anything else." In the
  running app `GET /orders?page=x` answers 200 with the first page.
- **Why:** the global `ValidationPipe({ transform: true })` runs first and turns `x` into `NaN` for a
  parameter of type `number`. `DefaultValuePipe` replaces `NaN` with its default, so `ParseIntPipe` gets 0
  (`@nestjs/common` 12.7.6, `pipes/validation.pipe.js` and `pipes/default-value.pipe.js`). `page=1.5` is
  refused with 400.
- **Correction:** `note = "The page is no class with decorators, but the pipes make a whole number of it: a
  text becomes 0, the default, and a fraction is refused."` in one line. The code stays. The look-alike is
  still correct, because the value is converted before it is used, and the planted fault and its severity
  are right.

## Right

- `PYTHON-TESTING-MOCK-BOUNDARIES-1`: right. In `fault` the tests pass while the real gateway is still called.
- `PYTHON-TESTING-UNIT-LAYOUT-1`: right.
- `PYTHON-TYPE-HINTS-1`: right. mypy reports the planted hint and nothing else.
- `JAVASCRIPT-EXPRESS-CENTRAL-ERROR-HANDLER-1`: right. In `fault` one request with a bad id ends the process.
- `JAVASCRIPT-NEST-GUARDS-FOR-AUTH-1`: right. In `fault` the call list is answered without a login.
- `JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1/language-on-the-start-page`: right. The second visitor gets
  the tours in the first one's language.
- `JAVASCRIPT-NEST-INTERCEPTORS-CROSS-CUTTING-1/contact-on-the-start-page`: right. The second visitor gets the
  first one's contact data.
- `JAVASCRIPT-NEST-MODULES-PROVIDERS-DI-1`: right. `fault` opens a second pool.
- `JAVASCRIPT-NEXT-DUAL-API-1`: right.
- `JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1/checked-in-the-proxy`: right. Signed out, nothing private is sent.
- `JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1/checked-in-the-layout`: right. Signed out, the volunteer's name and phone
  number are in the body of the redirect, so critical fits.

## The questions file

All eight questions are real, the proposals fit, and the three notes about the test tool agree with the code.
Leaving out `PYTHON-TESTING-PARAMETRIZE-1` is right: its text calls copied tests no fault, and `prove-rule`
refuses a case without a planted one. No correction.
