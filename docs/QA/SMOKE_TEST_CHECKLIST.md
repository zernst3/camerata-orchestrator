# Smoke test checklist: what the double week shipped

One walk through every feature that landed on `feat/audit-report-export` from 2026-12-04 to
2026-12-12 (issue #783), in the app and on the command line. It is broad, not granular: each item
is the feature's main flow, enough to find most problems by clicking through it. Edge cases stay
with the automated tests.

**Who uses it.** The agent smoke test of Dec 13 to 19 (the liveview build in Chrome, as the #757
click-through drives it) and then the owner's own pass after Dec 20. Its other requirements are
`docs/USER_GUIDE.md` (the reference for every word on screen; where it and the screen differ, the
item names what the screen draws) and the User flow and "Smoke test:"
line of each story it cites.

**Built from** the commits on `feat/audit-report-export` up to `f68ce2da` (2026-12-12), the closed
pull requests into it, each story's proof comment ("Smoke test:" line) and each epic's posted User
flow: the Fix foundation (#252), the AI features (#384) and the agent pack (#387). Anything that had
not landed by then is under [Cannot be smoked yet](#cannot-be-smoked-yet). Lines marked "gate AD"
are for PRs 1030, 1033, 1037 and 1041, which landed on 2026-12-12 (up to `f68ce2da`).
The third review round added the pull requests that landed on 2026-12-13, up to `ab60381e`
(PR 1050): PI-20 and rows in the tables below.

## How to use it

- **Sections follow the screens**, in the order the owner uses them: Projects and Inspection,
  Review, Export, Console, Settings, Limits, Agent Pack. Then the command line, then the tier walks.
- **Each item** names the feature and its issue, the seed or fixture, the steps (screen and button
  names, or commands), what you should see, a box to tick and a line to note a problem. Item ids
  (`PI-3`, `R-2`) are stable: cite them in any issue filed from this walk.
- **Tick the box** when what you saw matches "You should see". Otherwise leave it empty and write
  on the Problem line what you saw, with a screenshot path.
- **In the agent walk:** Sonnet drives, saves a screenshot per step and does the first compare.
  Fable reviews every mismatch and a random sample of passes (default 10%, at least one per
  section), and files each confirmed bug as an issue titled `[smoke <item id>] <what is wrong>`,
  with the item id, the step, the expected line, what it saw and the screenshot. "If Fable
  overturns a sampled pass, it re-reviews the rest of that section's passes." (owner, 2026-12-11)
- **Every confirmed bug grows the gate.** Its fix adds a click-through or visual baseline that
  fails first on the bug and passes with the fix. Three or more bugs in one section or screen get
  broader click-through coverage of that area in the same week.
- **Gate gaps** (owner, 2026-12-11). When an item passes and the coverage map
  [`GATE_COVERAGE.md`](GATE_COVERAGE.md) marks it "none", note a gate gap on the item and add a
  line for it under "Gate gaps found in the walk" in that file (create the file if it is gone). A
  gap is not a bug: it gets no `[smoke ...]` issue. The map's rows are written by a read-only pass
  early in the smoke week; until an item has a row there, the walk skips this note for it.
- **Tags** on an item:
  - **Zero-token**: no model call. The agent smoke test runs only these by default.
  - **Paid**: needs a model call (API or Claude Code subscription). Needs the owner's yes first.
    A Paid item on the API backend reads the owner's stored key, so the owner runs it; the agent
    walk never sets, stores or reads a key.
  - **Mac only**: needs macOS (launchd, the keychain, a `.dmg`). The owner's pass.
  - **Owner only**: needs something the agent walk never does (setting a key or a token). The
    item says why; the agent walk skips it.
  - **Fixture missing**: the repository has no committed fixture for it yet; the item says what
    to make by hand from made-up data, and [Fixtures still missing](#fixtures-still-missing)
    proposes the fixture.
- **Data**: only the repository's own samples and seeds, or the made-up files an item lists.
  Never client data, never a real key.

## Setup

Do this once. Every later item names which seed it needs.

**S-1. Build the three programs** (from the repository root). On Linux, first install the GTK and
WebKit development packages that `scripts/ci-apt-deps.sh` lists, or the app does not compile.

```bash
cargo build -p camerata -p camerata-server --bins
```

```bash
cargo build -p camerata-ui --features liveview-review --bin camerata-ui
```

**S-2. Make a smoke folder and the five seeds.** Each seed goes into its own data folder, because
a seed refuses a folder that is not empty. `camerata seed-review` writes through the server's own
stores and makes no model call and no network call; it needs `git` on the path.

```bash
export SMOKE="$(mktemp -d)"
```

```bash
for v in base moved clean moved-clean pack; do target/debug/camerata seed-review crates/server/fixtures/review-demo --data-dir "$SMOKE/$v" --variant "$v"; done
```

Each run prints "Seeded project proj-1 into ..." and an `inspections:` line (the `moved` and
`moved-clean` seeds list two, the earlier first). Keep the output: some items need an inspection
id. Seeding a folder that is not empty is refused: "... is not empty. Seed into a new folder, or pass --force ...".

| Seed | Project on the Projects home | What it holds |
|---|---|---|
| `base` | Acme Portal (`acme/portal`) | One inspection and the reviewer's work on it, with held rows. A real git clone, so the code viewer opens real code. |
| `moved` | Acme Portal | The base, then a second inspection after the code moved: a stale decision, a stale edit, a new site. |
| `clean` | Acme Portal | The base with every held row released: the release gate refuses nothing. |
| `moved-clean` | Acme Portal | The clean seed, then the second inspection after the code moved: the earlier inspection has nothing held. |
| `pack` | Acme (`acme/agent-pack-sample`) | The agent pack's client project, on a client engagement, with one sealed and released inspection. |

**S-3. Start the server on one seed.** It listens on `127.0.0.1:8787`, where the app looks. The
server and the app must share the data folder and the state folder, or the app refuses to attach
("This app and the server on its address use different data folders"), so set both for the whole
shell. Leave every provider key out and the keychain off, so no paid call can happen by accident:

```bash
export CAMERATA_DATA_DIR="$SMOKE/base" CAMERATA_STATE_DIR="$SMOKE/base/state" CAMERATA_NO_KEYCHAIN=1
```

```bash
env -u ANTHROPIC_API_KEY -u OPENROUTER_API_KEY -u OPENAI_API_KEY target/debug/camerata-server
```

To switch seeds, stop the server and the app, export the two folders of another seed and start
both again.

**S-4. Open the app.**

- **Agent (Chrome), the whole app:** in the same shell,
  `target/debug/camerata-ui liveview --app --port 8790` prints
  `liveview listening on http://127.0.0.1:8790`; open that address. File dialogs and the clipboard
  go through the recording platform: script a folder pick with `POST /__platform/script` and read
  what the app asked with `GET /__platform/calls` (`crates/ui/src/liveview.rs`).
- **Agent (Chrome), the review mount:** `target/debug/camerata-ui liveview --project proj-1 --port 8791`
  serves the seed's review lanes and export panel at `http://127.0.0.1:8791/`; its page takes
  `?inspection=<id>`. Use it for the seed items of Review and Export: on 2026-12-11 (`5b2c0667`)
  the whole app's Inspection screen did not list a seed's inspection (the project card reads "NOT
  YET ONBOARDED"), so the seeded review is reached here.
- **Owner (desktop):** `cargo run -p camerata-ui` in the same shell.

**S-5. Copy a sample out of the checkout before you browse to it.** A folder inside the
camerata-orchestrator checkout is part of that repository, so Inspection refuses it (#788, item
PI-6). Copy the sample out, drop its answer key and make it a repository of its own:

```bash
cp -R crates/checks/tests/fixtures/acme-ai-sample "$SMOKE/acme-ai-sample" && rm -rf "$SMOKE/acme-ai-sample/planted"
```

```bash
cp -R crates/server/tests/fixtures/ai_detection/no_ai_repo "$SMOKE/no_ai_repo"
```

```bash
for r in acme-ai-sample no_ai_repo; do git -C "$SMOKE/$r" init -q && git -C "$SMOKE/$r" add . && git -C "$SMOKE/$r" -c user.name=smoke -c user.email=smoke@example.com commit -qm sample; done
```

**S-6. A zero-token inspection in the app.** On the Inspection screen, under "2. Inspect", set
**Checks to run** to **Deterministic checks only** before **Inspect code against selected rules**.
The line beside it reads "Calls no model and costs nothing." and the estimate "$0, no model
calls". The deterministic tools (ruff, osv-scanner and the others) download on first use, so the
machine needs network to github.com. The #757 click-through runs the full scan on recorded
judgments instead; by hand, deterministic only is the zero-token path.

---

## 1. Projects and Inspection

### PI-1. The whole app opens and every tab draws (#757, #749)
- **Seed:** `base`. **Tags:** Zero-token.
- **Steps:** Open the app. On the Projects home open **Acme Portal**. Click each nav tab in turn:
  **Inspection**, **Governed Development**, **Rules**, **Routines**, **Repository Workspace**,
  **Design Canvas**, **Docs**, **Settings**, then **← Projects**.
- **You should see:** the Projects home lists Acme Portal ("1 repo(s)", "NOT YET ONBOARDED") with
  **Open**; every tab draws its screen with no error toast and no endless "Loading..."; the usage
  meter sits at the right of the nav row.
- [ ] Pass
- Problem: ______

### PI-2. AI app chip in the detected stack (#370, #723)
- **Fixture:** `$SMOKE/acme-ai-sample` and `$SMOKE/no_ai_repo` (S-5). **Tags:** Zero-token.
- **Steps:** On the Projects home, under "Create a project", type a name in the project name field
  and click **Create & open**; it opens on **Inspection**. Choose **Brownfield**, click **Browse
  for a local repo folder…**, pick `$SMOKE/acme-ai-sample`, click **Propose rules**. Hover the chip. Then, in another project, do the same with `$SMOKE/no_ai_repo`.
- **You should see:** the detected stack list sits above the proposed rules; the row reads
  `non_github/acme-ai-sample` with the **AI app** chip and, under it, a "Found in:" line such as
  "js-service/package.json (@anthropic-ai/sdk); ... and N more (the figure grows as the sample gains signals)". The hover reads "Detected as an
  AI app: this repo uses an AI library or calls a model API." The no-AI row has no chip and no
  "Found in" line.
- [ ] Pass
- Problem: ______

### PI-3. Coverage names every file not read and the stacks with no rules (#855)
- **Fixture:** made up by hand (Fixture missing). In `$SMOKE/coverage-sample` make
  `contracts/Token.sol` (one line, `pragma solidity ^0.8.0;`), `notes.zzz`, `android/Main.kt`,
  `src/app.ts` and a `package.json` with `"ethers": "^6.0.0"` under dependencies; `git init` and
  commit as in S-5. **Tags:** Zero-token.
- **Steps:** Open a project, **Inspection**, add the folder, click **Propose rules**. Read the
  pre-start check. Click each "not read" row.
- **You should see:** rows "Smart contract code (outside this inspection): 1 file" and "File type
  not recognized (.zzz, 1 file)", each opening to its path; under "Read under the general rules
  only": "Kotlin: read under the general rules only; no rules written for Kotlin yet." and
  "Blockchain client (ethers): read under the general rules only; no blockchain rules yet."; the
  stack row shows "Blockchain client (ethers)"; **Inspect code against selected rules** stays on. (The export side is
  item E-3.)
- [ ] Pass
- Problem: ______

### PI-4. Binary files are their own Not read group; go.mod and pom.xml are read for the stack (#861, #862)
- **Fixture:** made up by hand (Fixture missing). In `$SMOKE/binary-sample` put `logo.png`,
  `font.woff2`, `notes.zzz`, `lib/App.dll` and a `pom.xml` naming `spring-boot-starter-web`, plus
  a `go.mod` requiring `github.com/ethereum/go-ethereum` and `github.com/gin-gonic/gin`; commit.
  **Tags:** Zero-token.
- **Steps:** Open a project, **Inspection**, add the folder, read the stack row and the pre-start
  check.
- **You should see:** the stack row shows Blockchain client (go-ethereum), Gin, Go modules and
  Spring; the pre-start check shows "Images, fonts and other binary files (not code) (.png, 1
  file)" and "(.woff2, 1 file)", then "Compiled code and packaged builds (not source code) (.dll, 1
  file)" (#996) and "File type not recognized (.zzz, 1 file)", with no `.mod` row; **Inspect code against selected rules** stays on.
- [ ] Pass
- Problem: ______

### PI-5. A zero-token inspection runs and lands on Review (#757, #829)
- **Fixture:** `$SMOKE/acme-ai-sample` (S-5), in the project of PI-2. A project made on the
  Projects home is a client engagement on the API backend (the Inspection settings summary ends
  "API, client engagement"; opened, the **Client engagement** row reads "On. Client work runs only
  on the Anthropic API with Claude models; ..."), so the run needs a spend limit. The tools need network (S-6). **Tags:**
  Zero-token.
- **Steps:** In the project of PI-2, on **Inspection**: (1) type Example Client Ltd in **Client
  name** and leave the field. (2) Keep the proposed rules ticked: with none ticked the button only
  says "Select at least one rule (tick its checkbox) to inspect against." (3) Under "2. Inspect",
  set **Checks to run** to **Deterministic checks only** (S-6). (4) Leave **Spend limit (USD)**
  empty and click **Inspect code against selected rules**. (5) Type 1 in **Spend limit (USD)**,
  click **Inspect code against selected rules** again, read the **Pre-flight** panel and click
  **Start inspection**. (6) Wait for the run to end and click **Review**.
- **You should see:** (1) "Client name saved." (3) "Calls no model and costs nothing." and
  "ESTIMATED COST $0, no model calls". (4) The **Pre-flight** panel reads "This client inspection
  did not start: it needs a spend limit. Enter a spend limit above zero in US dollars (the
  pre-flight suggests one), then start again. Nothing was read and no model was called."
  (5) It reads "Spend limit: $1.00" (it also shows a projected cost and warnings that the limit is
  under it, though the run calls no model: known: bug #1120); the run goes as a job on the live run screen and ends. (6) The
  results show the kind tabs (**Queue**, **Conventions**, **No convention**, **Not assessed**) and
  **Review** opens the lanes. The usage meter stays at $0.00 and 0 calls. The run ends complete,
  with no failed part (bug #1159 fails this today). (The old synchronous
  route is gone: item CL-14.) Without network the start stops with "this inspection did not start:
  ruff <version> could not be provisioned: ... Nothing was sent to a model."
- [ ] Pass
- Problem: ______

### PI-6. A folder inside a repository is refused; a saved folder never changes silently (#788)
- **Fixture:** a copy of any sample made a repository (S-5) with a subfolder `src/api`. Make a
  second copy of it elsewhere in `$SMOKE`. **Tags:** Zero-token.
- **Steps:** (1) **Inspection**, **Brownfield**, **Browse for a local repo folder…**, pick the
  `src/api` subfolder. (2) Click **Use <repository> instead**. (3) In a second project that lists
  the same repository, browse to the other copy; click **Cancel**.
- **You should see:** (1) under the picker, "This folder is inside the repository <name> (<root>).
  Pick the repository's own folder." with one button **Use <name> instead**; no row is added.
  (2) The row is added and the toast names the root. (3) "This changes the local folder of <name>
  for: <the other project>." (the open project is not named) with **Change for all** and
  **Cancel**; **Cancel** adds no row and leaves the saved folder as it was.
- [ ] Pass
- Problem: ______

### PI-7. Repo health flags a saved folder that is not its repository's root (#834)
- **Seed:** `base`, with `repo_paths["acme/portal"]` in `$SMOKE/base/camerata/settings.json` set
  to a subfolder of the seed's clone (`$SMOKE/base/clones/acme-portal/<some folder>`). Create a
  second project that also lists `acme/portal`. Stop the server before the edit. **Tags:** Zero-token.
- **Steps:** Start the server, open Acme Portal. Click **Link repo**, then **Select existing
  clone…** and pick the clone's root. Click **Change for all**. Open **Rules**.
- **You should see:** the project is paused and **Link repo** says the saved folder is inside the
  repository at the clone's root; the confirm names the second project; **Change for all**
  unpauses it and Rules shows every repo path resolving.
- [ ] Pass
- Problem: ______

### PI-8. Inspection refuses to start when the rule library did not load in full (#816, #628)
- **Fixture:** a copy of the rule library with one broken file (it never touches the checkout):
  `cp -R crates/rules/principles "$SMOKE/corpus" && printf 'not = [valid\n' > "$SMOKE/corpus/broken.toml"`.
  Start the server with `CAMERATA_CORPUS_PATH="$SMOKE/corpus"` added. **Tags:** Zero-token.
- **Steps:** Set up an inspection as in PI-5 steps 1 to 5 (ticked rules, **Deterministic checks
  only**, spend limit 1, **Inspect code against selected rules**). Click **Show**. Then restart the
  server without `CAMERATA_CORPUS_PATH` and start again.
- **You should see:** the **Pre-flight** panel shows "Not started: the rule library could not be
  fully loaded. <path>/broken.toml: <problem>. Fix it and start again." in place of the figures,
  with a **Show** button; **Start inspection** is switched off (aria-disabled, its hover text is the
  same sentence); **Show** opens the Rules screen at that file; no run is saved. Without the broken
  file the inspection starts.
- [ ] Pass
- Problem: ______

### PI-9. Schedule health: the scheduler entry row (#794, #1002)
- **Seed:** any. **Tags:** Zero-token. Steps 2 and 3 are Mac only.
- **Steps:** (1) **Inspection**, click **Schedule health** beside the **Guided inspection**
  switch. (2) On a Mac: click **Install scheduler entry**, read the dialog (path, label
  `com.cantusworks.camerata.scheduler`, the full text, **Copy**), click **Install**. (3) On a Mac,
  open Camerata from a mounted `.dmg` and click **Install scheduler entry**, then **Install**.
- **You should see:** (1) off macOS, the row reads "Scheduling when the app is closed is available
  on the Mac only." with no button. (2) Until #499 ships `camerata schedule run-due`, **Install**
  is refused with that reason and the row never says Installed. (3) Refused with "Camerata is
  running from a disk image or another disk under /Volumes" and the advice to move it to
  Applications. The full Install, Show entry and Remove walk waits on #499 (Cannot be smoked yet).
- [ ] Pass
- Problem: ______

### PI-10. Command line runs outside every project (#906, #968)
- **Seed:** a saved `camerata inspect` run over a repository no project holds (Paid to make; or the
  in-process seed of `crates/ui/tests/clickthrough_outside_runs.rs`). **Tags:** Paid, Fixture
  missing.
- **Steps:** Open the app. On the Projects home find "Command line runs outside every project".
  Press **Delete source**, then **Delete source code**. Then create a project holding exactly the
  run's repository, open its **Inspection** screen, press **Import into a project**, then
  **Import** (use a second such run for this half).
- **You should see:** the row with "Claude Code session files remain on this machine: N of the N
  sessions listed."; after the delete, "The Claude Code session files of run <id> were removed from
  this machine. Its findings, reports and any checkout stay." and then "No Claude Code session files
  are listed for this run." with no **Delete source** button. The import reads "Imported run <id>
  into project <name> (...) ... Open the project to review it." and the run leaves the outside
  list.
- [ ] Pass
- Problem: ______

### PI-11. Delete source reaches every session; Finish deleting (#889, #831, #902)
- **Seed:** an app inspection on the Claude Code backend, stopped mid run. **Tags:** Paid.
- **Steps:** **Repository Workspace**, the repository card, **Danger zone**, **Delete source code
  from this machine**, type the repository name, confirm. If a session file could not be removed,
  press **Finish deleting**, type the name and confirm.
- **You should see:** the card keeps the result line; the one deletion record lists the checkout
  and both attempts with their dates; no session file remains under the Claude Code projects
  folder.
- [ ] Pass
- Problem: ______

### PI-12. Delete waits for a run that holds its lock (#815)
- **Seed:** a project whose repository a `camerata inspect` is reading right now. **Tags:** Paid,
  Mac only (by hand).
- **Steps:** While the inspection runs, press **Delete source** (then, separately, **Delete project
  and all its data**) for that project. After the inspection ends, delete again.
- **You should see:** "A saved run of this repository is being worked on right now: run-...
  (process ...). ... Nothing was deleted." (with "of this project" for the project delete); the
  checkout and run folder stay; after the run ends the same delete goes through.
- [ ] Pass
- Problem: ______

### PI-13. Run what remains right after a stop (#942, #941)
- **Seed:** an app inspection on the Claude Code backend with a spend limit low enough that the
  cost checkpoint pauses it after its first piece. **Tags:** Paid.
- **Steps:** The moment the scan screen shows the stop, click **Run what remains**.
- **You should see:** the plan and estimate show at once, never "run ... is being worked on right
  now; wait for it to finish"; the resume sends only what is not stored.
- [ ] Pass
- Problem: ______

### PI-14. Start again on this build checks the spend limit (#634, #852, #635)
- **Seed:** an app inspection saved with a spend limit under its projection, started by another
  build of Camerata (start one, stop it, build Camerata from another commit, reopen the project).
  **Tags:** Paid (to make the run), then Zero-token.
- **Steps:** Open the inspection and click **Start again on this build**.
- **You should see:** the job fails with "under the projection ... Nothing was sent to a model"
  and no new run is saved. A fresh app run's saved `estimate_usd` equals the pre-flight's projected
  figure.
- [ ] Pass
- Problem: ______

### PI-15. Rescan changes can also read files that import a changed file (#791)
- **Seed:** a repository card in **Repository Workspace** whose clone has a commit newer than its
  inspection. Walk it on its own copy of the `base` seed: seed a fresh folder named `base-pi15`,
  never `base`. In that copy's clone, commit an edit to a file that two other files import
  (`$SMOKE/base-pi15/clones/acme-portal`).
  **Tags:** steps 1 and 2 Paid; step 3 Zero-token.
- **Steps:** (1) Tick **Also read files that import a changed file**, click **Rescan changes**.
  (2) Untick it and rescan. (3) In **Settings**, **This project**, **Limits**, set **Importer
  files** to 1 with two importers of the changed file, then click **Rescan changes** with the box
  ticked. Note: an unticked rescan ignores the Importer files limit by design.
- **You should see:** (1) the header reads "Delta retest of changes since <sha> (..., plus N files
  that import a changed file (L lines))". The report's message gives, per repository, how many
  files were also read and how many lines they hold. It ends with what the search does not follow. (2) No "plus". (3)
  The rescan does not start and says why.
- [ ] Pass
- Problem: ______

### PI-16. The live run screen shows true tool states (#198, bug cluster C, PR 932)
- **Fixture:** a deterministic run of the coverage sample of PI-3 (its only dependency file is a
  package.json with no lockfile).
  **Tags:** Zero-token.
- **Steps:** Watch the **Deterministic scan** panel on the live run screen while that run runs.
- **You should see:** a tool not started yet reads **queued**; the dependency audit row reads **not
  checked** with its reason and no findings count; the count line reads "N/M tools, 1 not checked"
  (one more for each tool that did not check). No row reads "done, 0 findings" for a tool that
  checked nothing.
- [ ] Pass
- Problem: ______

### PI-17. No false stall warning; one spend figure (#195, #197, bug cluster C, PR 932)
- **Fixture:** `$SMOKE/acme-ai-sample` with **Checks to run** on **All checks**, the Agent finder
  and a spend limit. **Tags:** Paid.
- **Steps:** Run the inspection to its end on the CLI backend of an internal project, then on the
  API backend.
- **You should see:** no stall warning while pieces run (on the API backend a rate limit wait over
  two minutes still shows it, #948); at the end the nav meter's dollars and calls match Actual cost
  and the cost panel's "Spent".
- [ ] Pass
- Problem: ______

### PI-18. Compiled builds are their own Not read group; LICENSE and NOTICE are docs; .csproj is read for the stack (#996, #992, PR 1029)
- **Fixture:** made up by hand (Fixture missing). In `$SMOKE/dotnet-sample` put `bin/app.exe` (any
  bytes), `LICENSE`, `NOTICE`, a `run` script and a `MyApp.csproj` that references
  `Microsoft.AspNetCore`; commit as in S-5. **Tags:** Zero-token.
- **Steps:** Open a project, **Inspection**, add the folder, click **Propose rules**, read the
  stack row and the pre-start check.
- **You should see:** `app.exe` under "Compiled code and packaged builds (not source code)", `run`
  under "File type not recognized"; LICENSE and NOTICE are not in a not read group (they count as
  docs); the stack row shows .NET and ASP.NET.
- [ ] Pass
- Problem: ______

### PI-19. Rescan importers follow workspace crate and package names (#1003, PR 1031)
- **Fixture:** made up by hand (Fixture missing). A Cargo workspace where `crates/cart` lists
  `money = { path = "../money" }` and `crates/cart/src/total.rs` has `use money::rates::rate;`,
  inspected once (PI-5). Then an npm workspace where `packages/web/src/cart.ts` imports
  `@acme/money`, whose `package.json` has `"main": "src/index.ts"`. **Tags:** Paid (a rescan reads
  with the model, as PI-15 step 1).
- **Steps:** Change `crates/money/src/rates.rs` and commit; then in **Repository Workspace** tick **Also
  read files that import a changed file** and click **Rescan changes**. Then the same in the npm
  workspace, changing a file of `@acme/money`.
- **You should see:** the header says "plus 1 file that imports a changed file"; the list names
  `crates/cart/src/total.rs` (then `packages/web/src/cart.ts`); the report's note ends with the
  sentence on what the search followed and did not follow.
- [ ] Pass
- Problem: ______

### PI-20. The estimate prices each stage and says what it leaves out (#866, #891, PR 1043)
- **Fixture:** `$SMOKE/acme-ai-sample` (S-5), in the project of PI-2, with its rules ticked. No run
  starts: the estimate shows before **Start inspection**. **Tags:** Zero-token. Covered by the
  click-through `estimate_effort` (`crates/ui/tests/clickthrough/estimate_effort.rs`).
- **Steps:** In the project of PI-2, on **Inspection**, choose **Agent finder** as the finder and read
  the box labelled **Estimated cost**. Then click **Settings**; under **Limits** (in This project)
  click **Effort**, raise one stage under "Inspection stage effort" (say **Group review** from
  medium, its default, to high) and click **Save limits**. Go back to **Inspection** and read the
  box again.
- **You should see:** the box labelled **Estimated cost** shows a figure and the line "Finder stage
  about $..., group review about $..., fix stage about $...." followed by "The rule fit judge and the
  duplicate check are extra and are not in the figure." The save says "Limits saved. They apply
  from the next run start." After the raise, the stage you raised and the total cost more and the
  other stages stay the same (in the round 3 walk on the sample, Group review to high took the total
  from about $6.61 to about $25.81 and group review from $4.32 to $23.52; finder $2.17 and fix $0.12
  stayed). If a saved limit cannot be read, the box reads "Estimate not available for the Agent finder".
- [ ] Pass
- Problem: ______

---

## 2. Review

The lanes are **Tree**, **Escalations**, **Engine Check**, **Flat view** and **Settings**. Items on a
seed open in the review mount (S-4). The new AI lane (#759) has not landed: see
[Cannot be smoked yet](#cannot-be-smoked-yet).

### R-1. The progress strip counts Tasks (#703, bug cluster D)
- **Seed:** `base`. **Tags:** Zero-token.
- **Steps:** Open the review mount (S-4). Click each lane tab.
- **You should see:** the progress strip says "4 Tasks to do: 2 critical and 2 high, covering 4
  Fixes" on every tab, never "Fixes to do".
- [ ] Pass
- Problem: ______

### R-2. The closed undo bar stays in place; Reapply keeps its reason (#779)
- **Seed:** `moved`. **Tags:** Zero-token.
- **Steps:** **Review**, **Tree**, open Injection, then `SEC-NO-RAW-SQL-CONCAT-1`, then its first
  rule group. (1) Click the row marked `stale edit` and press **Reapply** on the stale edit line;
  wait five seconds. (2) Press **Undo edit** inside the window on a fresh edit. (3) Click the row
  marked `stale: was Confirmed` and press **Reapply** on its Decision line. (4) Press
  **Confirmed** on an undecided row, then the dock's **Undo** above the columns. (5) On
  **Escalations**, press **Confirmed** on a row and then the dock's **Undo**.
- **You should see:** (1) "Edit reapplied." at the very top of the pane; after its seconds run out
  it stays, greyed, with no button; nothing below it moves. (2) It greys and reads "Undone."
  where it was. (3) The row reads Confirmed with the reason "the status comes straight from the
  query string", the stale chip goes and the bar reads "Confirmed reapplied." (4) and (5) The dock
  reads "Undone." and the detail or lane does not move.
- [ ] Pass
- Problem: ______

### R-3. A fresh decision names the stale decision it replaces; nothing moves under the pointer (#798, #799)
- **Seed:** `moved`. **Tags:** Zero-token.
- **Steps:** **Review**, **Tree**, open a row with a "stale: was Confirmed" chip and press
  **Confirmed** with the pointer resting on the button. Then Reapply a stale edit, Discard another,
  **Confirm all** on a group and **Confirmed** on a held row, the pointer resting on the decision
  button each time.
- **You should see:** "It replaces the earlier Confirmed of <date>." in the bar and "Replaces the
  earlier Confirmed of <date>: <reason>." under the buttons; nothing under the pointer moves.
- [ ] Pass
- Problem: ______

### R-4. An earlier inspection is read only (#790)
- **Seed:** `moved` (two inspections; the first id printed by seed-review is the earlier one).
  **Tags:** Zero-token.
- **Steps:** Open the review lanes on the earlier inspection: `liveview --project <project id>`
  and the page address with `?inspection=<earlier id>` (#419 will add an **Open** button). Press
  **Confirmed** on any row. Press **Open latest** and decide the row there.
- **You should see:** "This is an earlier inspection. It is read only." with **Open latest**;
  **Confirmed** shows the same sentence and records nothing; on the latest the decision is saved.
  (Export product on an earlier inspection is item E-5.)
- [ ] Pass
- Problem: ______

### R-5. Queue group headers on chorale 0.3.0 (#800)
- **Seed:** the project of PI-5 after its zero-token inspection (the Queue is on the whole app's
  results screen, which a seed does not reach). **Tags:** Zero-token.
- **Steps:** Open the results, **Queue** tab. (1) Read each rule's header. (2) Switch the order to
  **By file**, open a file group, put the cursor on a row and press `G`, then `Esc`. (3) Click
  **Option**, press `Esc`; reopen it and click outside; scroll a header to the bottom of the window
  and open **Option**. (4) Filter a column so a rule shows "2 of 3 rows shown" and click **Confirm
  all 3**. (5) Click **Rule options (n)**.
- **You should see:** (1) one header line per rule with its count and buttons. (2) Focus lands on
  that file's own rule header; `Esc` returns to the row grid. (3) The popover closes with focus on
  **Option**; the **Change** select is fully visible; near the bottom it opens above the button.
  (4) All three rows are decided. (5) Only one view button lights.
- [ ] Pass
- Problem: ______

### R-6. The code viewer and symbol search work with no git (#733, #734)
- **Seed:** `base` (it holds a real clone). **Tags:** Zero-token.
- **Steps:** Start the server with `git` taken off its `PATH`. **Review**, open a finding, read the
  code view. Put the cursor on a function name and press `S`.
- **You should see:** the code view shows the file at the inspected commit (its short sha in the
  header), not the stored snippet; the references list fills, with nothing from a submodule.
- [ ] Pass
- Problem: ______

### R-7. The convention doubt chip is only on model-found rows (#184, #983)
- **Seed:** an inspection with a model-found convention departure at medium or higher and a
  deterministic row under a rule with options. **Tags:** Paid, Fixture missing.
- **Steps:** Open the review screen, hover the "Convention rule at medium or higher" chip.
- **You should see:** the new sentence on the chip of the model-found row; the deterministic row
  has no chip.
- [ ] Pass
- Problem: ______

### R-8. The scan results panel names the repository on each note (#894)
- **Seed:** the harness seed of `coverage_note_repos` (the base project plus a saved scan of
  `acme/portal` and `acme/api`). **Tags:** Zero-token, Fixture missing (harness only).
- **Steps:** `CAMERATA_CHROME=<a Chrome or Chromium binary> scripts/clickthrough.sh coverage_note_repos`.
- **You should see:** the test passes: after "Continue where you left off" the Scan coverage rows
  read "osv-scanner acme/api ... did not run on this repo", "osv-scanner acme/portal ...
  web/package.json" and "unrouted ..." with no repository.
- [ ] Pass
- Problem: ______

### R-9. The Queue table's bar names the decision a fresh one replaces (#1007, #1012, PR 1039)
- **Seed:** the harness seed of `queue_replaced` (the `moved` seed's latest inspection saved as the
  draft). **Tags:** Zero-token, Fixture missing (harness only).
- **Steps:** `CAMERATA_CHROME=<a Chrome or Chromium binary> scripts/clickthrough.sh queue_replaced`.
  By hand on the `moved` seed in the review mount, R-3 walks the same decision on the **Tree**.
- **You should see:** the test passes: after "Continue where you left off", **Queue**,
  `SEC-NO-RAW-SQL-CONCAT-1`, `src/orders/search.rs` and **Confirmed** on the moved row, the undo
  bar reads "Confirmed 1 finding. It replaces an earlier decision." and the new record's
  `replaces` is the stale Confirmed's id; the decision is recorded, never refused as out of date.
- [ ] Pass
- Problem: ______

---

## 3. Export

### E-1. Export product and the Key terms diagram (#743, #752, #780)
- **Seed:** `clean`. **Tags:** Zero-token (needs Typst on the path for the PDF).
- **Steps:** Open the review mount (S-4). Click **Export product (ZIP: PDF + Excel + JSON)** and
  save. Open the ZIP: the PDF's Key terms page, its cover, the workbook's
  Glossary sheet and any sheet footer.
- **You should see:** "Product export saved."; the Key terms page has the small diagram (a Task
  holding its Fixes, each Fix its problems, each problem at one place) with the report's own counts
  ("This report: N Tasks covering M Fixes. It has P problems in all, not counting dependency advisories.") matching the cover; the same
  picture tops the Glossary sheet; the footer reads "Confidential, prepared for <client> on <date>"
  and the cover "Inspection started <date> <time> UTC", one date everywhere.
- [ ] Pass
- Problem: ______

### E-2. Export blocked lists held work (base seed)
- **Seed:** `base`. **Tags:** Zero-token.
- **Steps:** Open the review mount (S-4) and look at the export panel under the lanes. Click
  **Held work by Fix (7)**.
- **You should see:** "Export blocked: 7 held rows need a decision (all are in Review)." and the
  held work listed by Fix, in one tree; the export does not run.
- [ ] Pass
- Problem: ______

### E-3. Coverage in the package: Rules applied and Not checked (#855, #910, #911, #937)
- **Fixture:** the coverage sample of PI-3, inspected as in PI-5 and exported. **Tags:** Zero-token,
  Fixture missing. **Blocked:** until #1159 is fixed.
- **Steps:** Open the workbook's **Rules checked** and **Not checked** sheets.
- **You should see:** a "Rules applied" row for the repository on Rules checked; on Not checked
  the Kotlin and Blockchain client (ethers) lines under "Read under the general rules only",
  `contracts/Token.sol` with "Smart contract code (outside this inspection)", `notes.zzz` with
  "File type not recognized" and the line "File type not recognized (.zzz, 1 file)".
- [ ] Pass
- Problem: ______

### E-4. Wallet key material is found and never shipped (#856 story 3, #868, #924)
- **Not in the walk.** Its fixture is key material: any 32 random bytes is a valid wallet private
  key, so a tester would make and handle a key. Covered by tests that build the values at test
  time: `fixtures::wallet_hex_key` with `tests::key_material::a_hex_key_on_a_wallet_named_line_is_found_with_or_without_0x`
  and `tests::key_values::a_hex_key_split_across_lines_or_pieces_is_found` (camerata-secrets), and
  `crates/server/src/release_gate/key_values_tests.rs` for the export refusal. **Tags:** Owner only
  (the hand walk).
- **Steps (owner):** inspect a repository of their own that holds a wallet key in a source file
  and in `.env` as in PI-5, then **Review**. Edit one row's text to quote the key split over two
  lines and click **Export product (ZIP: PDF + Excel + JSON)**. Remove the quote and export again.
- **You should see:** one `SEC-NO-HARDCODED-SECRETS-1` row per file reading "This value is a wallet
  private key.", with only forms like `0x… (64 hex chars, private signing material)` in the
  snippet; the first export is refused naming the file and row; the second succeeds and no hex key
  is in the PDF, the workbook or `json/`.
- [ ] Pass
- Problem: ______

### E-5. No package from an earlier inspection (#790)
- **Seed:** `moved-clean` (two inspections, nothing held on the earlier one). **Tags:** Zero-token.
- **Steps:** Open the earlier inspection as in R-4 and press **Export product**.
- **You should see:** "This is an earlier inspection. It is read only." and no package recorded.
- [ ] Pass
- Problem: ______

### E-6. The dependency Fix names the parent upgrade or a lockfile refresh (#643, #827, #828, #595)
- **Fixture:** an npm sample whose `package-lock.json` has `web` 1.0.0 depending on `qs` at a
  version with an advisory fixed in 6.2.0 (Fixture missing; the tests build it in
  `xlsx_export::tests::dependency_via_fix`). **Tags:** Zero-token (the advisory feed needs the
  network). **Blocked:** until #1159 is fixed.
- **Steps:** Inspect, export, then read the advisory's Fix in the app's site detail, the
  Dependencies sheet's What to do cell, `json/dependencies.json` `action` and the PDF's Fix.
- **You should see:** with `web` asking `qs` `^6.0.0`: "Update the lockfile so it pulls in qs 6.2.0
  or later" everywhere; with `~6.0.0`: "Upgrade web from version 1.0.0 to a version that pulls in
  qs 6.2.0 or later ..."; a package only an override can fix: "Add an override for <package> to >=
  <highest version>." on the row, the Fix and its worked example.
- [ ] Pass
- Problem: ______

### E-7. Deep report export refuses a found key value (#924)
- **Not in the walk.** It needs a deep report whose text holds a key value, which is key material
  in a file. Covered by `crates/server/src/release_gate/key_values_tests.rs` and the
  `tests::key_values` tests of camerata-secrets. **Tags:** Owner only (the hand walk), needs Typst.
- **Steps (owner):** on a deep report holding a key value, click **Export deep report (Markdown)**.
- **You should see:** the refusal as an error toast naming the file and the line, with no report
  modal and no key in it.
- [ ] Pass
- Problem: ______

---

## 4. Console

The new **Console** tab (#667: coordinator chat, agents, owner queue) has not landed: see
[Cannot be smoked yet](#cannot-be-smoked-yet). What landed is on today's governed development
screen, **Governed Development**, and the client engagement refusals around it.

### C-1. A client engagement refuses the investigation run (#913)
- **Not in the walk.** **✨ New Unit of Work** (author a story) in **Governed Development** makes a
  draft unit with no work item, and a draft opens the story authoring panel: it has no
  **Investigation & Refinement** phase and no **Begin investigation** button. A unit past Authoring
  needs a work item from a code host token or a model draft. Covered by
  `uow::tests::run_hold_click_tests::begin_investigation_on_a_client_engagement_shows_the_notice`
  (camerata-ui) and `client_run_hold::tests::the_investigation_run_refuses_at_its_start`
  (camerata-server). **Tags:** Owner only (the hand walk).
- **Steps (owner):** on the `pack` seed with a unit past Authoring, **Investigation &
  Refinement**, click **Begin investigation**.
- **You should see:** "Not run. On a client engagement, the investigation waits for the governed
  path ..." under the button; the stage stays Intake; no model call and no git write.
- [ ] Pass
- Problem: ______

### C-2. A client engagement refuses push, ship and pull request controls (#785)
- **Seed:** `pack` (Acme is on a client engagement; its clone is
  `$SMOKE/pack/clones/acme-agent-pack-sample`). No token is set, so nothing could reach a remote
  even if a refusal failed. **Tags:** Zero-token.
- **Steps:** Open **Acme**. (1) **Repository Workspace**: click **Push** in the "SYNC (MAIN)" row,
  then **Ship (push + PR)**. (2) **Inspection**: click **Browse for a local repo folder…**, pick
  the clone, click **Propose rules**, then **Open governance PR** under the rules table.
- **You should see:** after each click "Not sent. On a client engagement, delivery to the client's
  repository waits for the approval step, which is not built yet. Nothing left this machine." In
  Repository Workspace it sits under the button clicked with a **What the approval step will do**
  button; with gate AD (PR 1041, #814) **Open governance PR** shows it under the button too, not as
  an error toast. Nothing else changes: the clone
  stays on main, clean.
- **Not in the walk:** **Push & open PR** (a unit's PR panel in **Governed Development**) and
  **Create mechanical-rules CI story** (a unit's CI rules panel) need a unit past Authoring, which
  takes a model draft or a code host token. Covered by
  `uow::tests::delivery_click_tests::push_and_open_pr_on_a_client_engagement_shows_the_notice_and_sends_nothing_more`
  and `uow::tests::ci_story_click_tests::the_create_story_control_on_a_client_engagement_shows_the_notice_and_sends_one_request`
  (camerata-ui). Create App has no control on any screen: see
  [Library only, covered by tests](#library-only-covered-by-tests).
- [ ] Pass
- Problem: ______

### C-3. A governed run never pushes on its own for a client (#778, #415)
- **Not in the agent walk.** Its main path needs a code host token on a client project, and no
  item asks a tester to set a key or a token; a client project with a token is also the one place
  the walk could reach a real remote. The decision is covered by
  `governed_push::tests::a_client_engagement_never_pushes_whatever_the_token` (camerata-server).
  **Tags:** Owner only, Paid: the owner sets their own token outside the walk, on a throwaway
  repository of their own.
- **Steps (owner):** Run a unit of a client project through Development to its commit.
- **You should see:** the run stops at the local commit and its history reads "Committed locally.
  This is a client engagement, so the run does not push on its own: pushing `<branch>` waits for
  the operator's approval."; on an internal project the push goes as before.
- [ ] Pass
- Problem: ______

---

## 5. Settings

### S-7. The Rule index setting (#787, #885)
- **Seed:** a new internal project (Client engagement off) on the **Agent finder**. **Tags:**
  Zero-token for the setting; Paid for the run.
- **Steps:** **Settings**, **This project**, **Inspection settings**, the Finder and models group:
  set **Rule index** to **On**. Turn **Client engagement** on and try again. Then, Paid: run an
  inspection on the CLI backend and open its `finder-rooms/room-<id>/_camerata/checklist.md`.
- **You should see:** **Rule index** shows only with the Agent finder; on a client engagement
  turning it On is refused with a message that starts "This is a client engagement"; the run's
  checklist starts `# Rule index` with one line per rule naming `_camerata/rules/<id>.md`; with it
  Off the checklist is the whole `# Rules` list.
- [ ] Pass
- Problem: ______

### S-8. Rule index on a refused resume gives one fix (#885)
- **Seed:** an internal project on the API backend with Claude models, Agent finder, Rule index
  On. **Tags:** Paid.
- **Steps:** Start an inspection, **Stop** part way. Set Rule index **Off**, turn **Client
  engagement** on, click **Run what remains**.
- **You should see:** the resume fails before any model call with the rule index sentence ending
  "Start a new inspection with Rule index Off, or turn off Client engagement if this is your own
  development and not client work." and no sentence about the backend or models.
- [ ] Pass
- Problem: ______

---

## 6. Limits

**Settings**, **This project**, **Limits** (USER_GUIDE section 17): open a project and click
**Settings**; the project's sections follow the cross-project ones on the same page, and Limits
has four buttons, **Run limits**, **Effort**, **Context per role** and **Review table**.

### L-1. Save, reload and check a limit (#673)
- **Seed:** `base`. **Tags:** Zero-token.
- **Steps:** Under **Run limits** change **Agents at once** from 3 to 2, click **Save limits**.
  Reload the app and return. Type 2000 in the same field. Type 0.
- **You should see:** "Limits saved. They apply from the next run start."; after the reload 2 with
  "Default: 3"; 2000 shows "Type a whole number from 1 to 32." and 0 shows "Type a whole number
  above 0.", with **Save limits** off; rows not read yet say "Takes effect when #N lands.", and
  **Rename limit** says "Takes effect when #394 lands." (#1013).
- [ ] Pass
- Problem: ______

### L-2. Reset to defaults and the Effort panel (#673)
- **Seed:** `base`. **Tags:** Zero-token.
- **Steps:** Click **Reset to defaults**, read the question, click **Reset**. Click **Effort**,
  untick **Automatic effort**.
- **You should see:** "Reset all limits on this project to their defaults?" with **Cancel** and
  **Reset** and the note that the engagement and per-unit budgets are cleared. Every row is back at
  its default. With Automatic effort off, one select per model tier (Haiku, Sonnet, Opus, Fable)
  appears, each at high.
- [ ] Pass
- Problem: ______

### L-3. Limits travel in a project export; budgets stay (#877, #993, #1010)
- **Seed:** `base`, and an empty data folder for the import (`$SMOKE/import`). **Tags:**
  Zero-token.
- **Steps:** Set a non-default value on each **Run limits** row and **Save limits**. On the
  Projects home click **Export** on the card. Start the server on `$SMOKE/import` and use **Import
  project (JSON)**. Then edit **Agents at once** in the file to 40 and import again.
- **You should see:** the toast lists every travelling row with its value ("Limits brought in:
  Agents at once 4 runs, ..."); in Limits each travelling row is at the exported value and
  **Engagement budget**, **Per-unit budget** and **Scheduled inspection spend limit** are blank;
  the file has no `automatic_effort`, `tier_effort` or `stage_effort`; the edited file is refused
  with "The Agents at once in this import is 40, which is outside 1 to 32. Nothing was imported.
  Fix the value in the file and import again."
- [ ] Pass
- Problem: ______

### L-4. An overwrite import names the limits it changed (#877, #993)
- **Seed:** `base`. **Tags:** Zero-token.
- **Steps:** Set **Agents at once** to 1 and save. Import, with **Overwrite**, an export of the
  same project whose limits are at their defaults. Import the same file again. Import an older
  export that still has effort fields.
- **You should see:** "Imported. Limits changed (1): Agents at once 3 runs (was 1). Resolve the repo
  paths in the Rules view."; the second import says "No limits changed."; the older export's toast
  ends "Effort settings were not brought in: this machine's effort settings apply." With gate AD
  (PR 1037, #1010): the "Limits changed" toast is still on screen after 15 seconds and closes only
  when you Tab to its × and press Enter; "No limits changed." and an import under a new name
  ("Limits brought in: ...") close by themselves after ten seconds.
- [ ] Pass
- Problem: ______

### L-5. Agents at once refuses a start past it (#673)
- **Seed:** a project with **Agents at once** at 2 and two runs already holding an agent. **Tags:**
  Paid.
- **Steps:** Start a third run (from the Run button, the chat or a resume).
- **You should see:** "Not started: 2 of 2 agents are already running, and Agents at once is 2 on
  this project. Wait for one to finish, or raise Agents at once in Settings, This project, Limits."
- [ ] Pass
- Problem: ______

---

## 7. Agent Pack

The **Agent Pack** screen (#765 to #772) has not landed: see
[Cannot be smoked yet](#cannot-be-smoked-yet). What landed is its seed and its click-through
harness (#773).

### AP-1. The pack seed opens (#773)
- **Seed:** `pack`. **Tags:** Zero-token.
- **Steps:** Start the server on `$SMOKE/pack`, open the app, open **Acme**, open the inspection
  results and the **Rules** tab.
- **You should see:** Acme with its one repository `acme/agent-pack-sample`, a sealed inspection
  (nothing held), the export button showing and **Client engagement** on in **Settings**, **This
  project**. No **Agent Pack** tab yet.
- [ ] Pass
- Problem: ______

### AP-2. The pack click-throughs pass (#773)
- **Seed:** `Seed::Pack` in the harness. **Tags:** Zero-token.
- **Steps:** `CAMERATA_CHROME=<a Chrome or Chromium binary> scripts/clickthrough.sh pack`.
- **You should see:** every pack test passes, among them
  `the_pack_mount_lists_the_nav_tabs_on_the_seeded_client_project` and
  `the_hook_advances_the_sample_with_a_client_edit_and_runs_the_check_again`.
- [ ] Pass
- Problem: ______

---

## 8. Command line

Every command runs from the repository root with the debug build (`target/debug/camerata`), in a
shell with `CAMERATA_DATA_DIR` pointed at a seed or an empty folder under `$SMOKE`.

### CL-1. Schedule a project: set, show, pause, resume (#491, #809)
- **Seed:** `clean`. Run with `CAMERATA_DATA_DIR="$SMOKE/clean"` and `CAMERATA_NO_KEYCHAIN=1`; leave
  `ANTHROPIC_API_KEY` unset. **Tags:** Zero-token for steps 1 and 2; Owner only for step 3 (`set` saves
  only with an Anthropic key stored, and no item asks a tester to set a key).
- **Steps:** (1) `camerata schedule show proj-1`. (2) `camerata schedule set proj-1 --day 3 --time 09:00`
  before E-1. (3) Owner, with their own key stored and after E-1 (its **Export product** records the
  package that makes the inspection released) and **Scheduled inspection spend limit** set to 250
  in Limits (L-1): `set` again, then `show`, `pause` and `resume`.
- **You should see:** (1) "No schedule. This project is re-inspected only when you click
  Re-inspect." and "Spend limit per run: not set. ...". (2) Exit 1 with "A schedule needs a
  released inspection first. Release this project's inspection, then set the schedule."
  (3) "Saved. Monthly on day 3 at 09:00. Next: <the next 3rd at 09:00>."; `show` prints the same
  and "Spend limit per run: 250 US dollars."; `pause` ends "Paused. Nothing runs and nothing is
  recorded as missed."; `resume` starts "Resumed.". With no key stored, `set` after E-1 reads "Not
  saved: no API key is stored." and writes no file.
- [ ] Pass
- Problem: ______

### CL-2. Schedule history (#493)
- **Fixture:** `crates/cli/tests/schedule_history/acme-shop.jsonl`, copied to
  `$SMOKE/hist/camerata/schedule-history/acme-shop.jsonl`; `CAMERATA_DATA_DIR="$SMOKE/hist"`.
  **Tags:** Zero-token.
- **Steps:** `camerata schedule history acme-shop`, then `camerata schedule history nobody`.
- **You should see:** "Schedule history for acme-shop, newest first:", the column line, then
  2026-11 Catch-up Failed, 2026-10 Monthly Missed and 2026-09 Monthly Released on 2026-09-05, each
  with its reason; "Claimed at" says UTC. `nobody` prints "Schedule history for nobody: No slot has
  come due yet."
- [ ] Pass
- Problem: ______

### CL-3. Framework mappings: due soon (#479, #480, #921)
- **Fixture:** the rule library as committed. **Tags:** Zero-token.
- **Steps:** `camerata corpus check`. Then, in a scratch copy of the checkout (never the one you
  commit from), set `eu-ai-act`'s `confirmed` in `crates/rules/FRAMEWORKS.toml` to 80 days before
  today and run it again.
- **You should see:** "Framework mappings and registry: nothing due for reconfirmation within 14
  days."; then under DUE SOON "FRAMEWORKS.toml [frameworks.eu-ai-act]: confirmed <date> (80 days
  ago, window 90). Due in 10 days; it is past its window on <date>."
- [ ] Pass
- Problem: ______

### CL-4. Count names the binary and compiled groups and go.mod (#861, #862, #996)
- **Fixture:** `$SMOKE/binary-sample` (PI-4). **Tags:** Zero-token.
- **Steps:** `camerata count "$SMOKE/binary-sample"`.
- **You should see:** "not read, Images, fonts and other binary files (not code) (2 files, by
  type: 1 .png, 1 .woff2)", "not read, Compiled code and packaged builds (not source code) (1 file,
  by type: 1 .dll)" (#996) and "not read, File type not recognized (1 file, by type: 1 .zzz)".
  `go.mod` is listed under "not read, this file type is not inspected yet; only its declared
  runtime and package versions are checked". The last line names the Blockchain client
  (go-ethereum) as read under the general rules only.
- [ ] Pass
- Problem: ______

### CL-5. A subfolder is refused as --repo (#995)
- **Fixture:** `$SMOKE/acme-ai-sample` (S-5). **Tags:** Zero-token (refused before any run).
- **Steps:** `camerata inspect --repo "$SMOKE/acme-ai-sample/web" --client "Example Client Ltd" --export "$SMOKE/out.zip"`.
- **You should see:** exit 1 with "--repo <...>/web is inside the repository at
  <...>/acme-ai-sample, not its root. Run again with --repo <...>/acme-ai-sample".
- [ ] Pass
- Problem: ______

### CL-6. A rule library that did not load in full stops the inspection (#628)
- **Fixture:** `$SMOKE/corpus` (PI-8). **Tags:** Zero-token. No key: the plan only form reads no
  credential, and a full run without a key stops at the missing key before the rule library.
- **Steps:** with `CAMERATA_NO_KEYCHAIN=1` and no `ANTHROPIC_API_KEY`:
  `CAMERATA_CORPUS_PATH="$SMOKE/corpus" camerata inspect --plan-only --repo "$SMOKE/acme-ai-sample" --export "$SMOKE/c628.zip" --client "Example Client Ltd"`.
- **You should see:** exit 1 and no ZIP, with "camerata inspect --plan-only: Not started: the rule
  library could not be fully loaded. <...>/broken.toml: it is not valid TOML: ... Fix it and start
  again."
- [ ] Pass
- Problem: ______

### CL-7. The browser AI call rule (#371, #810, #945, #839, #1001)
- **Fixture:** `$SMOKE/acme-ai-sample` (S-5) plus a made-up Vite folder `$SMOKE/vite-ask`
  (Fixture missing). Its `package.json` holds `{"name":"acme-ask","devDependencies":{"vite":"^6.0.0"}}`;
  its `index.html` has a script tag that loads `/src/lib/ask.ts`; the second line of
  `src/lib/ask.ts` fetches `https://api.openai.com/v1/chat/completions` with the header
  ``Authorization: `Bearer ${import.meta.env.VITE_KEY}` `` (a variable name, never a value).
  **Tags:** Zero-token.
- **Steps:** `cargo build -p camerata-check`, then
  `target/debug/camerata-check "$SMOKE/acme-ai-sample" --rule-id AI-APP-NO-BROWSER-PROVIDER-CALLS-1`.
  Then the same on `$SMOKE/vite-ask`; then delete its `index.html` and run it again.
- **You should see:** on the sample, exit 1 with "5 violation(s)": `web/src/components/ChatBox.tsx:7`,
  `DemoChat.tsx:8` (with the pointer to `JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1`),
  `GeminiHelper.tsx:7` (the Gemini client), `QuickAsk.tsx:7` and `AxiosAsk.tsx:10` (an axios call to a
  model API; its twin `AxiosRelay.tsx` is quiet). Nothing comes from the route
  handlers or the edge functions; one Not assessed row names `web/src/lib/acmeGemini.ts:5`. On the Vite
  folder, exit 1 with one violation at `src/lib/ask.ts:2`; without `index.html`, one Not assessed
  row at the same line and exit 0.
- [ ] Pass
- Problem: ______

### CL-8. Command line runs outside every project (#906)
- **Seed:** as PI-10. **Tags:** Paid, Fixture missing.
- **Steps:** `camerata run outside`, before and after the Delete source of PI-10.
- **You should see:** the same row the Projects home shows, then "No Claude Code session files are
  listed for this run."
- [ ] Pass
- Problem: ______

### CL-9. Run import takes a real run (#858)
- **Seed:** a held or complete run saved by `camerata inspect` on this build. A project with
  exactly its repositories and client engagement on. **Tags:** Paid.
- **Steps:** Quit the app. `camerata run import --run <run id>`, twice.
- **You should see:** "Imported run <id> into project <name> (<id>) as inspection <N> with <M>
  findings", exit 0; the second time "is already in the app ... Nothing was changed.", exit 0.
- [ ] Pass
- Problem: ______

### CL-10. Resume, stop and recheck a saved run (#576, #592, #622, #851, #617, #633, #647, #863, #939, #733 to #735)
- **Seed:** `crates/server/tests/fixtures/e2e_report_repo` copied out as in S-5. **Tags:** Paid.
- **Steps and what you should see:**
  1. `camerata inspect --repo <copy> --max-cost-usd 100` with the provider unreachable, then
     `camerata inspect --resume latest`: "estimated cost of the remaining work: up to $X
     (projected at API prices from the run's own pre-flight estimate ...)", never "up to $0.00".
  2. With a newer held run and an older interrupted run, `--resume latest` resumes the older; with
     only the held run it refuses "run <id> is held: every part is done; decide the held rows in
     the app, then export there".
  3. `kill -HUP <pid>` during a batch inspection: exit 129, the stop note names SIGHUP and the
     failure report lists each batch by id; under `nohup` the run keeps going.
  4. Started with a relative `--repo` from one folder and resumed from another: it resumes on the
     original absolute folder; with that folder moved away: "run <id> read the repository folder
     <...>, which is not there now, so the run cannot be resumed ...".
  5. `--recheck-saved <run> --dry-run --judge-rule-fits` on a run with one finder-named id: "no
     failed clone check part" and "1 to ask the judge about"; the real recheck's first line says
     the API key is read now for the rule fit calls; with `CAMERATA_CORPUS_PATH` on a copy where
     one rule title changed, the workbook keeps the run's own title.
  6. With `git` off the `PATH`, `--resume latest` on an unchanged tree resumes; after editing a
     tracked file it refuses naming the file.
  7. `camerata inspect --resume <a repeatability pass id>` refuses, names the pass and says to run
     `camerata repeatability` again or `camerata inspect`.
- [ ] Pass
- Problem: ______

### CL-11. Plan only names a stale exclude (#592)
- **Fixture:** `$SMOKE/acme-ai-sample`. **Tags:** Zero-token.
- **Steps:** From inside the folder, with no `ANTHROPIC_API_KEY` (the plan reads no credential): `camerata inspect --plan-only --internal --repo . --exclude "repo/src/**" --export "$SMOKE/out.zip" --client "Example Client Ltd"`.
  Then with `--exclude "acme-ai-sample/web/**"`.
- **You should see:** the first exits 1 with "Cannot start: Excluded by agreement holds a pattern
  that matches no file: "repo/src/**". Fix or remove it, then start again. ... Write it as
  "acme-ai-sample/src/**""; the second prints the plan ("figures only. No model call, no network,
  no credential read, nothing saved.", then "API key: not checked (a real run refuses without
  one)." and the files admitted) and exits 0.
- [ ] Pass
- Problem: ______

### CL-12. Seed review (WO15, used by #757 and #773)
- **Seed:** none. **Tags:** Zero-token.
- **Steps:** Run S-2 again into a folder that already has a seed, without `--force`.
- **You should see:** S-2 printed "Seeded project proj-1 into ..." for each variant; the second run
  into a full folder is refused ("... is not empty. Seed into a new folder, or pass --force ...")
  and nothing is deleted.
- [ ] Pass
- Problem: ______

### CL-13. Repeatability keeps a saved run per pass (#907)
- **Seed:** a fixture repository and a stand-in `claude` on the `PATH`, as
  `crates/cli/tests/repeatability_sessions_e2e.rs` sets up. **Tags:** Zero-token with the stand-in.
- **Steps:** From the fixture's parent folder: `camerata repeatability --internal --backend cli --max-cost-usd 100 --format json --repo <folder name>`.
  Then `camerata run delete-source --run <id>` for each run id.
- **You should see:** two `run_id`s, each `runs/<id>/run.json` naming the absolute folder and each
  `model-sessions.jsonl` naming exactly its pass's session files; the deletes remove all of them.
- [ ] Pass
- Problem: ______

### CL-14. The synchronous audit route is gone (#829)
- **Seed:** `base`, server running (S-3). **Tags:** Zero-token.
- **Steps:** `curl -s -o /dev/null -w '%{http_code}\n' -X POST -H 'content-type: application/json' -d '{"repos":["acme/app"],"rules":[]}' http://127.0.0.1:8787/api/onboard/audit`
- **You should see:** `404`; an inspection from the scan screen still runs as a job (PI-5).
- [ ] Pass
- Problem: ______

---

## 9. The tier walks

Comment of 2026-12-05 on #783: the milestone is Inspection, Fix and Governance each clickable end to
end on sample repositories, and this checklist grows to cover each tier as it lands.

- **Inspection:** sections 1 to 3 and 6 above.
- **Fix:** not in the app yet (USER_GUIDE, "Fixing a client's code"). The walk exists as a ratchet
  (#789): `scripts/clickthrough.sh the_owner_clicks_the_fix_tier_from_a_sealed_inspection_to_a_closed_engagement`,
  seed `Seed::ShopPlanted`. **You should see** today: the test passes as the ratchet, stopping with
  "The Fix tier walk stopped at step 1 (Start): "Fix engagement" is not on the screen" after the
  sealed results open. Its eleven steps become this section as each lands.
  - [ ] Pass
  - Problem: ______
- **Governance:** not in the app yet; its walk (#795) is not built. See below.

---

## Cannot be smoked yet

Each line is a feature that shipped (or is in review) with no way to click or run it yet, and why.

### Screens not built or not landed

| Feature | Issue | Why it cannot be smoked |
|---|---|---|
| AI lane in Review: Call sites view and detail | #759 (PR 1057) | Not landed. Its smoke needs `seed-review --variant ai` and `--variant no-ai`, which come with it. |
| AI inventory, AI coverage statement, framework references in the package | #463, #725, #488 (PRs 1057, 1056, 1060) | Not landed. |
| AI call map in the inspection | #786, #835 (PR 1044), #458, #872, #836, #998 | The map is built, tested and wired into the rule registry (#835, PR 1044), but the inspection does not run it yet (#1132). |
| Chat answers through the router (part 2 open) | #1136 (PR 1138, part 1) | The router, one registry, a directory and a budget, has landed; part 2 is open. The chat items are added when it closes. Any hand walk of chat is Paid (on the API backend the owner runs it). |
| Console tab: coordinator chat, agents, owner queue | #667, #665 | Not built. |
| Agent Pack screen | #765 to #772 | Not built; the seed and harness are AP-1 and AP-2. |
| Fix tier screens (Fix engagement panel, Readiness, Families) | #396 to #406, #668, #671 | Not built; the ratchet is in section 9. |
| Governance tier walk | #795 | Not built. |
| Earlier inspection's **Open** button and the chain strip | #419 | Not built; R-4 reaches the page by its address. |
| Scheduler entry: Install, Show entry and Remove on a Mac | #794, #1002 | Install is refused until #499 ships `camerata schedule run-due`. |
| Review table By Task view | #936 (PR 1018) | Not landed. |
| Limits rows that say "Takes effect when #N lands." | #659, #661, #394 and others | Saved only; nothing reads them yet. |

### Library only, covered by tests

| Feature | Issue | Covered by |
|---|---|---|
| Fix states, Fix work counts, Fix families planner | #404, #412, #668 | `fix_state_tests`, `fix_work_counts_tests`, `fix_family_tests` |
| Fix verification start and fix record agreement | #792, #793 | `fix_verification_start`, `fix_record_agreement` |
| One governed run engine: run context and prepare step | #658 | `run_engine::context_tests`, `run_engine::shared_prepare_tests` |
| Container check runner and its copy rules | #671, #909, #935, #1004 | `container_runner` tests |
| One retry policy and loop for model calls | #284 | `retry::policy::tests`, `one_retry_loop_pin` |
| Capability band table for spend rules | #469 | `cargo nextest run -p camerata-rules --test model_bands` |
| Framework mappings on a rule and the registry | #479, #480 | `framework_mappings.rs`, `framework_registry.rs` (the command line part is CL-3) |
| Re-inspection diff map and its sample repository | #426, #427, #896 | `reinspection::` and `test_support::` tests |
| Scheduled inspections due once per slot | #492 | the due-slot tests |
| One definition of places, the class and to do | #285 | `count_surfaces_drift_tests` |
| Release gate: own grouping and to do names; compiled PDF key check | #850, #832, #281 | `release_gate::own_grouping_tests`, `evasion_tests` |
| Dependency audit and other osv-scanner notes name their repository | #591, #893 | `dep_note_repo_tests`, `other_osv_note_repo_tests` |
| Provisioning stop and outage rows; tool rules ran only when invoked | #849, #888, #910, #911 | `outage_tool_rows`, `provisioning_stop_tool_rows` |
| Run store and session list locks | #644, #940, #923 | `lock_order`, `list_lock_race_tests`, `session_id_fallback_tests` |
| Session ids for deletion (stage 2, development console steps) | #831, #890, #902 | `stage2_sessions_tests`, `dev_console_sessions_tests` |
| Tool version probes have a deadline | #801 | `probe_deadline_tests` |
| Status codes read only in the status position | #684 | `status_code_tests` |
| A fresh app run gets its pre-flight checkpoint plan | #635 | `app_preflight_plan_tests` (seen through PI-14) |
| The forced stop exit cancels live batches | #697 | the stop listener tests; the real batch run needs a key |
| Agent finder comparison note pairing | #534 | the run pairing tests |
| Engine finder removal ledger | #523 | `engine_finder_removal_ledger` |
| Fitted and made-up rule ids in the export | #742 | `minors_tests` (by hand it needs a Paid run with a fitted id) |
| Resume keeps a raised spend limit | #753 | the app route rehearsal tests (by hand it needs a Paid outage) |
| One word per concept: grouping terms | #744, #614 | the vocabulary tests; the words are checked on every screen of this walk |
| Create App refuses a client engagement; with no project it makes an internal one | #785 | `client_delivery::tests::run_create_app_on_a_client_engagement_sends_nothing_creates_nothing` and the other `create_app` tests there (camerata-server). It is the `POST /api/apps` route; no screen has a Create App control. |
| A one-Fix Task takes its ticket's title; the gate refuses a title that differs or reads All | #1024 (PR 1051) | `cargo nextest run -p camerata-server --lib -E 'test(task_title_tests)'` (10 tests) |
| AI call map: an unlisted function of a listed SDK module fails closed | #1025 (PR 1034) | `cargo test -p camerata-checks --lib model_calls::tests::unlisted_functions` (14 tests); the map is not in the inspection yet (#1132) |
| AI call map: the registry builds call sites through the map, and the saved maps tests (library only) | #835 (PR 1044) | `model_calls::tests::registry_wiring`, `model_calls::tests::sample_twins` and `ai_app::inventory::saved_maps_tests` (camerata-checks). There is no screen yet. |
| AI rules calibration: every AI rule over the sample apps and the no-AI sample, pinned (zero-token) | #754 (PR 1074) | `cargo test -p camerata-checks --test ai_rules_calibration` (its pinned result is `crates/checks/tests/fixtures/ai-calibration/expected.json`); no model is called |
| The `@ai-sdk/rsc` row in the AI call map (library only; the map is not in the scan) | #1069 (PR 1116) | `model_calls::tests::rsc_package` (camerata-checks) |
| Tools and vector stores extracted into the AI call map, schema version 6 (library only) | #460 (PR 1050) | `cargo test -p camerata-checks --lib ai_app::extractors::tools_and_stores` |
| Resume refusal: a refused resume shows its refusal and the **Start: run only these parts** switched off (click-through) | #892 (PR 1092) | `crates/ui/tests/clickthrough_resume_refusal.rs`, `saved_inspections::resume_refusal_tests` and `scan::resume_button_tests` (camerata-ui), plus `test_support::resume_refusal` (camerata-server). By hand it needs a saved run, which needs a model call (Paid). |
| The changed-limits toast after an overwrite import stays until dismissed (gate AD) | #1010 (PR 1037) | `cockpit::import_toast_tests` (camerata-ui) and the click-through `import_overwrite_toast`; by hand in L-4 |
| The container copy leaves out six more key or token names, env copies and names with joined digits; when the build breaks it names the source file it left out (gate AD) | #1026 (PR 1033) | `cargo nextest run -p camerata-checks -E 'test(/name_gap_tests\|source_break_tests/)'` (23 tests) |
| Resume and restart run on 2 MiB workers; a TOML file nested more than 32 levels is not read (gate AD) | #991, #990 (PR 1030) | `cockpit_stop_resume_tests`, `app_job_stack_tests` and `crates/server/tests/toml_depth_guard_parity.rs` (camerata-server); by hand a `Cargo.toml` nested 40 levels is listed as "nested more than 32 levels deep, too deep to read safely" |
| A pass that did not run says why in the Not checked sheet | #999 (PR 1029) | `crates/server/src/tests/pass_not_run_reason.rs`; by hand it needs a tool that cannot install, so no network for the tooling folder |

### Developer tooling (no product surface)

Click-through harness waits and settling (#749), click-through presses and the visual gate's ready wait (#917, PR 959; #608 is still open), rehearsal hardening (#745, #748, #631, #632),
clone lints (#825), Mac-only test fixes (#741), test-ignore allowlist (#361), child process reaping
(#82), stack boxing (#738), load-proof timing tests (#629, #704, #994, #1009), dead API address for
tests (#887, #914), test hygiene (#922, #901, #830, #848, #637), the disk guard keeping kept builds
(#873), the visual test's Chrome launch (#870), CI on more branch kinds, apt retries (#989), the
incremental cache turned off, the lighter CI set on cloud builder branches (#1047, PR 1052) and the
Script tests job that runs every `scripts/test-*.sh` (#1022, PR 1032). Each pull request names its own command; none has a screen.

The "by Cantus Works" branding (#751) is in `README.md` and `LICENSE`, not in the app.

---

## Fixtures still missing

Sections that cannot use a committed sample today, and a proposal for each. Zero-token scans can
run in the catch-up week as they are; the paid runs need the owner's yes.

| For items | Missing | Proposal |
|---|---|---|
| PI-3, PI-4, E-3, CL-4 | A coverage sample: binary files, an unknown file type, `go.mod`, `pom.xml`, a Solidity file, Kotlin, an `ethers` dependency | Commit `crates/server/tests/fixtures/coverage_sample` with the files the proof comments list. Zero-token inspection of it in the catch-up week. |
| E-4 | A chain-app sample with wallet keys | Test only: the camerata-secrets fixtures build the values at test time (E-4). No hand fixture: a key-shaped value is key material. |
| E-6 | An npm sample with a via-parent advisory and an override | Commit a small `package.json` and `package-lock.json` pair; zero-token, but the advisory feed needs the network. |
| R-7 | A run with a model-found convention departure | Paid run on `acme-ai-sample` or `e2e_report_repo`; then add the row to the review-demo fixture so `seed-review` carries it. |
| R-8, PI-10, CL-8 | Seeds that only the click-through harness makes (`coverage_note_repos`, a run outside every project) | Expose both as `seed-review --variant` values, as `moved-clean` already is. |
| CL-7 | A Vite app whose browser code calls a model API | Add the CL-7 folder as a planted case of `acme-ai-sample` (its `vite-app` holds the runtime cases only). Zero-token. |
| E-7 | A deep report holding a key value | Test only (E-7), for the same reason. |
| AI lane (#759) | `--variant ai` and `--variant no-ai` | Land with PR 1057. |
| CL-9, CL-10, PI-10 to PI-14, S-8, L-5 | Saved runs (held, interrupted, outage-stopped, Claude Code sessions) | One Paid agent finder run on `e2e_report_repo` with a low spend limit gives the stopped and held states for most of them. Owner's yes. |

---

## Proposal for the week after (Dec 13 to 19)

The owner decides. Rulings already made on #783: the agent smoke test runs this checklist Dec 13 to
19 through the liveview build in Chrome on sample repositories and seeds only, with Sonnet clicking
and doing the first compare, and Fable reviewing the mismatches plus a sample of passes and writing
the issues (2026-12-11), inside the click-through's fixed daily share (2026-12-08);
a pilot of one section on Dec 13 sets the sections per day; bugs it finds get a failing click-through
test with their fix. The proposal for the rest:

1. **No new feature work (owner, 2026-12-08).** Dec 13 to 19 is only the agent smoke test and
   fixing what it finds. Unused capacity goes to the owner as a question. A short opening slot to
   land leftover pull requests first is allowed (owner, 2026-12-11).
2. **Order of the walk:** setup, then the Zero-token items in section order (sections 1, 2, 3, 6,
   then 7 and 8), then the harness items (R-8, AP-2, section 9). Paid and Mac only items wait for
   the owner.
3. **Spare tokens:** the zero-token fixture inspections in [Fixtures still missing](#fixtures-still-missing)
   first. Then, with the owner's yes, the one paid agent finder run that makes the saved runs most
   Paid items need.
4. **The development console:** walk section 4 and the existing **Governed Development** screen on
   the `pack` seed (client) and an internal project, since the Console tab is not built. Test the
   console stories as each lands, adding its items to section 4.
5. **Checkpoint Dec 18:** the PO shows each tier against section 9 and the measured pilot figure.
