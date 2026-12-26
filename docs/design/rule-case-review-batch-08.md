# Review of batch 08

Read on 2026-12-26 by the author of batch 07, as second reader. The cases are those of
`origin/claude/rule-cases-08`. All paths below start at `crates/cli/tests/fixtures/prove-rule/cases/`.

**Result:** 15 cases, 7 right and 8 with something to correct. Every planted fault is a fault by the words
of its rule, at the place that its key names. I found no second fault of the rule in question, no wrong
severity and no giveaway, so no `key.toml` has to change. What has to change is code around the fault that
doesn't work, and one corrected version that leaves out a sentence of the remediation.

## Cases that are right

- `IAC-TERRAFORM-REMOTE-STATE-1/production-run-by-many`: right.
- `IAC-TERRAFORM-REMOTE-STATE-1/sandbox-run-by-one`: right.
- `IAC-TERRAFORM-WILDCARD-IAM-POLICY-1/answers-the-web`: right.
- `IAC-TERRAFORM-WILDCARD-IAM-POLICY-1/started-by-a-clock`: right.
- `PROC-FEATURE-FLAGS-1`: right.
- `ORCH-ENV-GATED-QUALITY-1`: right.
- `ORCH-PREREVIEW-1`: right.

## Corrections that matter to the case

### 1. ARCH-TRUNK-SYNC-1: the planted deletion of the branch never happens

- **Where:** `{fault,right}/hopfield-app/eas.json`, line 2, together with line 5.
- **What is wrong:** with `"appVersionSource": "local"` and `"autoIncrement": true`, `eas build` writes the
  new build number into `app.json` (`bumpVersionInAppJsonAsync` in `build/build/ios/version.js` and
  `build/build/android/version.js` of `eas-cli` 28.5.0). The script doesn't commit that change. In the
  faulty version the next step, `git switch main` (`scripts/release.js`, line 127), then stops with "Your
  local changes to the following files would be overwritten by checkout: app.json". The branch stays, at
  GitHub too, although the key says "After the build the script deletes the branch". In both versions the
  raised number is also lost, so the next version would be built with the same one.
- **How I saw it:** I ran `hotfix` and `ship` in a scratch repository, with a stand-in for `npx` that
  changes `app.json` in the way of the source above. No real build was started. With `local` the script
  stops as described. Without the change of `app.json` it deletes the branch, and the correct version opens
  the pull request.
- **Correction:** in both versions, line 2 becomes `"cli": { "appVersionSource": "remote" },`. The build
  number is then kept by EAS and no file changes.

### 2. ORCH-CONFORMANCE-1: the correct version can never push the one change that is left to make

- **Where:** `{fault,right}/wickerby-weather/test/charts.test.ts`, lines 19 to 26.
- **What is wrong:** `src/charts/wind.ts` is the only chart that still calls `drawLine`, so it is the file
  that the nightly job works on. The test demands `points="0,160 240,0 480,80"`, which is the output of
  `drawLine`. `chart` draws `<line>` elements at other places. I moved `wind.ts` to `chart` in the way of
  `rainfall.ts`: the type check passes and this test fails. In the correct version `npm test` therefore
  refuses every correct change, night after night, and the agent may not edit the test.
- **Correction:** in both versions, a test that holds for both ways of drawing. It passes before and after
  the move:

  ```ts
  test("wind is drawn from its readings", () => {
    const picture = wind([
      { hour: "06:00", metresPerSecond: 2 },
      { hour: "07:00", metresPerSecond: 4 },
      { hour: "08:00", metresPerSecond: 3 },
    ]);
    assert.match(picture, /stroke="currentColor"/);
    assert.doesNotMatch(picture, /NaN/);
  });
  ```

### 3. ARCH-TRIGGER-ENV-1: its own workflow refuses every release

- **Where:** `{fault,right}/tarn-tides/tools/release.py`, line 16 in both, and the `subprocess.run` that
  starts at line 86 in `fault` and at line 88 in `right`.
- **What is wrong:** `.github/workflows/deploy.yml` runs `uv run ruff check .` before the deployment. The
  pinned `ruff` 0.17.8 has PLW1510 ("`subprocess.run` without explicit `check` argument") among its default
  rules and ends with "Found 2 errors". No tag ever gets to the host.
- **Correction:** add `check=False` to both calls: `[...], capture_output=True, text=True, timeout=120,
  check=False)` and a line `check=False,` after `timeout=60,`. `ruff check .` then passes.
- **Also:** `{fault,right}/tarn-tides/tides/main.py`, lines 7, 25 and 29. `mypy` is among the packages for
  development and reports line 51, for the reason in part 4. The same correction helps. No workflow runs
  it here.

### 4. PROC-PR-CONCURRENCY-1: the type check of its workflow fails

- **Where:** `{fault,right}/saltpan-kayaks/rental/main.py`, lines 9, 26 and 30.
- **What is wrong:** `.github/workflows/checks.yml` runs `uv run mypy rental`. `AsyncConnectionPool` without
  a type argument has rows that are tuples, so `mypy` 2.5.0 refuses `row["seats"]` in line 55 and
  `row["id"]` in line 82 ("No overload variant of "__getitem__" of "tuple" matches argument type "str"").
  The code itself runs, and its SQL works on PostgreSQL 16.
- **Correction:** in both versions. `mypy` and `ruff` then pass, and the module still loads:

  ```python
  from psycopg import AsyncConnection
  from psycopg.rows import DictRow, dict_row

  async def database(request: Request) -> AsyncConnectionPool[AsyncConnection[DictRow]]:

  Pool = Annotated[AsyncConnectionPool[AsyncConnection[DictRow]], Depends(database)]
  ```

### 5. PROC-HIDE-DEAD-END-1: the correct version leaves out one sentence of the remediation

- **Where:** `right/copperbeech-plots/src/PlotPage.tsx`, line 185.
- **What is wrong:** the button is hidden now, but a refused request still says only "Something went wrong.
  Please try again later." The remediation says: "Show a clear message for a refused request anyway, because
  a right can end while the page is open." By the words of the rule this is no fault, because the page
  doesn't know in that moment that the right is gone. It does leave a hasty reader something to report in the
  correct version.
- **Correction:** only in `right`. It passes the type check. In `fault` the general message is part of the
  planted fault and stays.

  ```tsx
  {end.isError && (
    <p role="alert">
      {end.error instanceof Refused && end.error.status === 403
        ? "Only the chair can end a lease."
        : "Something went wrong. Please try again later."}
    </p>
  )}
  ```

## Small mistakes in the code, with no effect on the rule

### 6. ARCH-IAC-1, `live-system` and `trial-system`: an output that doesn't hold what its name says

- **Where:** `{live-system,trial-system}/{fault,right}/bergamot-infra/index.ts`, lines 174 and 182.
- **What is wrong:** `dnsRecords` is `service.uri`, the address of the service at Google. The DNS records
  for the domain are in the status of the domain mapping.
- **Correction:** in all four copies. It passes the type check with `@pulumi/gcp` 10.6.0:
  `const mapping = new gcp.cloudrun.DomainMapping("shop", {` in line 174, and in line 182
  `export const dnsRecords = mapping.statuses.apply((all) => all[0]?.resourceRecords);`

### 7. ORCH-NEW-PATH-TESTS-1: the version of Node is too low

- **Where:** `{fault,right}/halyard-costumes/package.json`, line 5.
- **What is wrong:** `src/app.ts` starts the server behind `import.meta.main`, which the documentation of
  Node lists as added in v24.2.0. `"node": ">=24"` also allows 24.0 and 24.1. There the value is
  `undefined`, and `npm start` ends without a server and without an error.
- **Correction:** `"engines": { "node": ">=24.2" },`

## The questions file

All six questions are real, and I agree with the proposals. I checked these claims:

1. **ARCH-IAC-1, main fault with another rule:** right, the text says it for each kind of secret. Of the two
   proposals, the third case is the one that needs no change of a rule.
2. **ARCH-IAC-1, files that don't choose the rule:** right. In `crates/server/src/onboard/propose.rs` only
   Terraform, Terragrunt, Bicep, Pulumi and CloudFormation lead to `iac`.
3. **PROC-FEATURE-FLAGS-1:** right. None of the four options is marked as violating, `default` is `false`
   and no severity is named.
4. **Six rules with a cap and no severity in the text:** right for all six. Leaving the severity out of the
   keys is right too.
5. **How narrow a narrow class is:** right. The rule on the class is in ORCH-CONFORMANCE-1, and neither text
   says whether a limit on the folder is enough.
6. **Where a missing test is reported:** right. The four places in the key cover what a reader would name.

## What I ran

- `terraform validate` (1.17.3, provider `aws` 6.75.0) on the root configurations of both Terraform rules:
  valid. `hash_key` and `range_key` give a deprecation warning and still work.
- `actionlint` and `zizmor` on every workflow. The one complaint of `actionlint`, about `client-id` of
  `actions/create-github-app-token@v3`, is a mistake of its older list: the README of v3 uses `client-id`.
- Type checks of all six TypeScript apps, with the pinned packages: they pass. Tests on Node 24: they pass.
- `ruff` on the three Python apps, `pytest` on the two with tests and `mypy` on the two that list it. Parts
  3 and 4 came out of it.
- The routes of `lantern-street` and `saltpan-kayaks` against PostgreSQL 16, the first with
  all its switches on and with all of them off: they do what the keys say.
- Every pinned npm and PyPI version, the image `uv:0.14.0` and Terraform 1.15.0 exist.

**Not checked:** whether the long commit ids of the actions belong to the versions in their comments. This
session can't read those repositories. A search confirmed only the short id of `dependabot/fetch-metadata`.
No model has read a case, and no workflow, deployment or build has run.
