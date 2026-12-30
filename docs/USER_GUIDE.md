# Camerata: end-to-end user guide

This is the "I have a repo new to Camerata: where do I start and how do I take it all
the way through?" walkthrough, and the canonical source the **in-app assistant** (the chat bubble) answers from. Keep it accurate to what's actually shipped; an
assistant that describes a feature that doesn't exist undercuts the whole point.

> Status (updated 2026-11-18): the Codebase Inspection (the audit of an existing repository, ending
> in a client package) and the governed development flow are both built and live. A new project is a
> **client engagement**: it runs only on the Anthropic API with first-party Anthropic models, and it
> refuses the **CLI** backend and any OpenRouter model before any file is read or any model is called.
> The client's own build tooling (the `cargo clippy` scan preview and the dev loop's layer-2 checks)
> runs only when the operator opts in for that engagement. The operator turns **Client engagement**
> off per project for the operator's own development. Credentials are an **Anthropic API key** and a **GitHub
> token**, both set in Settings (keychain-backed, shown masked); an OpenRouter key is for the
> operator's own development only. An inspection has two finders: the **engine finder** (the
> rule by rule scan, the current default) and the **agent finder** (one model reviews each part of
> the code, section 3b). Both feed the same review stage (a tree, an escalation queue, an Engine
> Check and a group reviewer, section 3a) and the same client package (PDF, Excel workbook,
> `json/inspection.json` and `csv/tickets.csv`). Each feature is described in the section where it applies.
> Sections 19 to 22 and the appendix are reference material: the keyboard shortcuts, a glossary of
> the words on screen, a "how do I" index and troubleshooting.

### Contents

| Section | What it covers |
|---|---|
| 0 | Credentials, the backend (CLI or API), launching the app |
| 1, 2 | Projects, the nav and its pages |
| 2a | The guided inspection (walkthrough) |
| 3 | The Inspection screen (onboarding a repo): stack, rules, the scan, triage, apply, CI wiring |
| 3a | The one table of an inspection: its buttons, filters, decisions and settings |
| 3b | The finder: agent or engine, and how to run Opus 5.5 as finder and group reviewer |
| 3c | Running a scan: estimate, spend limit, live cost, approve and continue, run to completion |
| 3d | Review a command line inspection in the app (`camerata run import`) |
| 3e | Schedule health: install, show and remove the scheduler entry |
| 4 to 5a | The Rules view, repo paths, deleting a client's source |
| 6 to 6b | Governed development, L3 code review, Design Canvas |
| 7 to 10 | The rules that govern it, the assistant, updates, single-rule editing |
| 11, 11a | Deep report, the Codebase Inspection package, saved runs and resume |
| 12 to 18 | Feature flags, rule types, CI gates, version pinning, usage meter, Settings, Routines |
| 19 | Keyboard shortcut reference |
| 20 | Glossary of on-screen terms |
| 21 | How do I... (task index) |
| 22 | Troubleshooting: what a message means and what to do |
| Appendix | Screen, control and the section that covers it |

---

## Parts that are switched off

This version has one path: rules, checks, AI review, one result file, one table for triage and the client package. The other parts are switched off. Nothing is removed and no saved data changes. Sections of this guide about them apply only when they are on.

| Flag | What it switches off |
|---|---|
| `governed_development` | Units of work, issues, agent runs that write code, remediation runs, the proposed integration contract across repositories, and the demo commands (`camerata live-demo`, `build-demo`, `po-demo`, `worktracker-demo`, `maintenance-demo`, `deploy-demo`, `worktracker-live`, `projects-live`) |
| `design_canvas` | The design canvas |
| `routines` | Routines, their escalations and their scheduler |
| `scheduled_inspections` | Schedules, Schedule health and `camerata schedule` |
| `create_app` | A new app from a template |
| `repo_git_writes` | Commit, create a branch, cherry-pick, push and pull requests from the app. Switching to a branch the clone already has stays on, in the project's workspace. The branch list is there once onboarding is complete, so the first inspection of a new project reads the branch the clone is on. A switch or a pull is refused while an inspection reads the clone |
| `emit_rules_to_repos` | Writing rules into a repository. Adopting a convention stays on: it saves the rule to the project |
| `deep_security_review` | The advisory extra security report |
| `walkthrough` | The guided walkthrough |
| `rule_updates` | Rule updates and drift |
| `ci_gate_setup` | Setting up checks in a repository's CI |
| `compare_app_and_database` | Comparing the queries an app makes with supabase-js with the tables, columns and functions its SQL files make. Reading both sides calls no model. With the AI review on, a reviewer reads each difference again (at least one more paid call when there are differences), and what it confirms is a finding. What could not be compared is in the notes of the run |
| `compare_messages` | Comparing the messages an app sends (queues, web sockets) with the code that receives them, across all repositories of the project. This and the next four call no model and write only notes of the run for you: no finding, and nothing in the client package |
| `compare_settings` | Comparing the settings the code reads with the example files |
| `compare_schedules` | Comparing schedules that call an address with the routes of the app |
| `compare_ai_tools` | Comparing the tools an app describes to an AI model with the code that runs them |
| `count_stored_data` | Counting stored data that is only written or only read |
| `trace_open_questions` | Following the questions a reviewer left open back to whatever supplies the value (paid, see below) |
| `parked_languages` | The rules written for .NET, Go, Java, Ruby and Rust, in inspections (see below) |
| `inspection_after_fixes` | The groundwork for the inspection after the fixes. A released client package keeps its rows as they were delivered, so that a later inspection can check each fix. The app has no screen for it yet |
| `inspect_changed_code` | Reviewing only the files that changed since an earlier inspection. It is being built: no screen or command uses it yet |

**One comparison is on: the app with its server.** Every inspection with the agent finder compares the calls an app makes with the addresses its server answers, also when they are two repositories. A difference is reported only after the code at both places was read again. What could not be compared is counted, and the rule then never reads as clean. It reads as "not reviewed", with the reason, also when there was nothing to compare or when the check of a difference failed again after a resume. It makes the inspection a little more expensive, and the estimate before the run holds that. An app is not compared, and pays nothing for it, only when the inspected code shows no call or nothing that could be a server. Code in a server's language (Go, Java, Python, PHP, Ruby, Rust, C#, Scala) counts as one unless it plainly is not, such as a script, a test or an app on a phone, and so does a file that is left out and may hold a server. To switch it off, set `CAMERATA_FEATURE_COMPARE_APP_AND_SERVER=false` before you start Camerata. An inspection that was stopped and is continued keeps the setting it started with.

**Open questions can be traced (off by default).** Each reviewer reads one part of a repository, so some findings end with "it depends on who starts this job". With `CAMERATA_FEATURE_TRACE_OPEN_QUESTIONS=true`, an agent that can read every repository of the project follows such a value back to every place that supplies it, before the findings are grouped. Camerata checks its answer against the code, and one of three things happens:

- **It is a fault.** The finding loses its "unsure" mark, gets a severity by what an outsider can really do, and says where the value comes from.
- **It is no fault.** Every place that supplies the value builds it itself or checks it. The finding moves to "Thrown out by the engine" with the reason and the places. **Put it back into review** undoes it. The notes of the run say how many were settled this way.
- **The code doesn't tell.** The finding says what it depends on: "This is high if ..., because ... It is no problem if ... To find out, look at ..."

The step also takes in the "open question" rows, the places one reviewer noted for another and nobody looked at. When a finding already reports the problem, that finding gets the new facts and the question moves to "Thrown out by the engine". A finding with several places gets an answer for each.

"No fault" and a lower severity never rest on one answer. A second agent, which doesn't see the first answer, looks for a way in which the problem can still happen. If it finds one, or can't rule it out, the question stays open. A severity falls only when the code shows that the harm it was given for can't happen.

When a check of the answer fails, the question stays open and the finding stays as it was. The checks are strict: Camerata has to follow the value to its start itself, and it has to read the code of every check on the way. A value or a check it can't follow leaves the question open for you. When a repository or another part of the inspection is missing, no question is traced, and the notes of the run say so. The same holds for a call that fails or that the spend limit stops, and "Run what remains" asks it again. The estimate before the run holds the calls of both agents. To see what the step does with a finished inspection, without a new one, run `camerata trace-questions --run <run id>`. It prints the estimate, and with `--max-cost-usd` also every question, the places found, the answer and the old and new severity. The saved inspection is not changed.

**Complete onboarding saves the rules to the project.** It saves every rule you ticked with the option you picked. A rule you unticked is removed. A rule the project already has, such as an adopted convention, stays unless you unticked it. A project keeps one option per rule: if a rule has different options in different repositories, nothing is saved yet and the screen asks which one to use everywhere. Adopting a convention and **Accept alternatives** ask the same question when their option would change the rule for another repository, and **Accept alternatives** also when it would replace an option you picked. An export uses the options the inspection was made with, so you can export before you complete onboarding. A new scan of the same project opens with the saved rules ticked at their saved option.

To switch one on, set `CAMERATA_FEATURE_<NAME>=true` (for example `CAMERATA_FEATURE_ROUTINES=true`) in the environment before you start Camerata. Only the exact word `true` switches a part on; any other value means off. No config file can switch a part on.

### Languages with rules of their own

This version applies the rules written for **TypeScript, JavaScript and Python**. The rules written for .NET, Go, Java, Ruby and Rust are switched off until they have been checked one by one.

Code in one of those five languages is still inspected:

- The general rules and the security rules run on it. A key left in a Go file is found.
- Its own rules are not suggested, not in the list of rules, and not run by a linter or the AI review.
- The report says so. **Not checked** has a line such as "Go: read under the general rules only; the rules for Go were not applied in this inspection." The PDF, the workbook and `json/inspection.json` use the same words. The start screen and `camerata count` show the line too.
- In an app with several languages, only the languages whose rules were off are named.

**Your saved choices stay.** A project that has saved such a rule keeps it. The Rules screen marks it "saved, not run". The next inspection does not run it, and the report names it under **Selected rules not applied**: "Go: 1 selected rule was not run, because the rules for Go were not applied in this inspection: ...". This line is also there for a repository that has no Go code. An inspection you made earlier opens and exports as it was, with its findings.

**Known gap.** The general rules do not cover every good practice that a language's own rules cover. Issue #1791 lists what is missing.

To switch one language on, set its own variable to `true` before you start Camerata: `CAMERATA_FEATURE_PARKED_LANGUAGES_CSHARP`, `..._GO`, `..._JAVA`, `..._RUBY` or `..._RUST`. `CAMERATA_FEATURE_PARKED_LANGUAGES=true` switches all five on. An inspection that was stopped and is continued keeps the setting it started with.

## 0. Credentials (the only setup)

Credentials live in **Settings** (the dedicated nav item, not the old gear popup). They are stored
in the system keychain and shown masked in the UI. Two credentials, both optional depending on which
paths the operator uses:

1. **GitHub token**: for push/PR operations and Issues read/write. One token serves every repo it
   can reach. The operator can also set it via environment variable for scripted launches:
   ```bash
   export CAMERATA_GITHUB_TOKEN=github_pat_xxx
   ```
2. **Model provider**: the credentials behind each access path, both optional depending on which
   path a project uses:
   - **Claude CLI (subscription):** the `claude` CLI on the PATH, logged in. Camerata drives it as
     a subprocess (`ClaudeCliDriver`). No key needed. Set `CAMERATA_LIVE_BUILD=1` to activate the
     live fleet.
   - **API path (OpenRouter or Anthropic API):** set an **OpenRouter API key** in Settings, or an
     **Anthropic API key** in Settings (the Anthropic API Key row, always shown). The Anthropic key saved in the app is
     the one every model call uses, in the app and in the `camerata` command line, and a key the operator saves or replaces
     takes effect on the next call with no restart. The `ANTHROPIC_API_KEY`
     environment variable is only a fallback (for CI and existing `.env` setups) and is used only
     when no key has been saved in the app. A `.env` file in the folder a command is started in, or
     in a folder above it, sets only the names `.env.example` lists: that folder can be a client's.
     Any other name in it is left out and stderr says how many were. Set those in the environment
     itself. The `ApiAgentDriver` owns the MCP tool-use loop
     in-process and works with any provider the model registry discovers (Claude, and every
     OpenRouter-listed model flagged for tool use).

   Each saved credential row has a **Remove** button. A value saved in the app takes precedence
   over its environment variable, so remove it there to hand the credential back to the
   environment. A GitHub token saved or removed in Settings is used immediately, with no restart.

   **macOS Keychain prompt.** The first time Camerata reads a saved credential after the operator launches
   it, macOS may ask whether the app may use the operator's confidential information. Choose **Always
   Allow** so it does not ask again. The app reads the Keychain once per launch and then keeps
   the values in memory (saving or removing a credential updates both). A build that is not
   code-signed looks like a new app to macOS after every rebuild, so the prompt returns after
   each rebuild; a signed build avoids that.

   These credentials are global (one keychain entry each, shared by every project); which path is
   actually **active** is a separate choice made **per project**, described in the next section.

Launch:
```bash
cargo run -p camerata-ui
```
The desktop app opens with its embedded server; the topbar shows the live connection status.

### Where saved runs are kept

Saved runs live in the app data folder, `~/Library/Application Support/camerata` on macOS and
`$XDG_DATA_HOME/camerata` (or `~/.local/share/camerata`) on other systems. macOS may empty its cache
folder when the disk fills, so runs are no longer kept there. When you set `CAMERATA_STATE_DIR`
(see below), that folder is used instead and nothing moves.

The first start after an update moves everything an earlier version kept in the cache folder
(`~/Library/Caches/camerata`) into the app data folder: saved runs, scan caches, ledgers and
project lists. If the app data folder already has saved runs, the two sets are merged: each run
moves whole and nothing is ever overwritten. Your runs still appear under **Resume**, and for a week
after a move the scan screen says how many saved runs were moved.

Nothing moves while a run is in progress or another copy of Camerata is still using the old folder.
A move that cannot finish leaves every run whole in one folder or the other and is tried again on
the next start. If the same run is in both folders with different contents, neither copy is touched:
the scan screen lists it under "Saved runs that need attention" with both locations. To settle it,
quit Camerata first, then delete only the other copy of that run: the folder named after the run id
at the location you do not want to keep (for example `~/Library/Caches/camerata/runs/<run id>`).
Never delete a whole `camerata` folder. On the next start the run you kept is used, and a copy left
in the cache folder moves to the app data folder. The per call prompt files in the cache folder are
temporary and are not moved.

### Run an inspection in its own folders

Each client inspection can keep its projects and its saved runs in a folder of its own, apart from
every other inspection and from any development server. Start the app with:

```bash
CAMERATA_DATA_DIR=/Users/auditor/inspections/acme-2026 CAMERATA_STATE_DIR=/Users/auditor/inspections/acme-2026/state CAMERATA_SERVER_ADDR=127.0.0.1:8790 cargo run -p camerata-ui
```

- `CAMERATA_DATA_DIR` holds the projects and the inspection results (under `camerata/`).
- `CAMERATA_STATE_DIR` holds the saved runs (under `camerata/runs`). **Resume** lists and finds
  only the runs in this folder, so the inspection never resumes another one's run.
- `CAMERATA_SERVER_ADDR` is the address the app starts its server on. Use one no other server
  holds; the default is `127.0.0.1:8787`. The server answers the app, the command line and the MCP
  server, never a page in a browser. It has no login, so keep it on `127.0.0.1`.

The server the app starts inherits all three, so it runs on those folders. Start the app the same
way each time for the same inspection.

**The app never attaches to another server.** Before it uses a server already on its address, the
app checks the build the server comes from and the two folders the server runs on. A server from
another build, or on another data or state folder (a development server left running, say), is
refused: the app does not attach to it and does not stop it. The screen **This app and the server
on its address use different data folders** (or **state folders**, or **This app and its server
come from different builds**) names both sides. Quit the other server, or start the app on its
own address and folders with the command above.

**What the app does when its address is not free.** A line at the bottom of the window says what is
going on:

- **Another program uses the address.** The line names it. The app never stops another program: quit
  it, then press **Start again**, or start the app on another address with `CAMERATA_SERVER_ADDR`.
- **A Camerata server is there and does not answer.** It may be busy with an inspection, so the app
  waits. It stops that server by itself only when it was silent and did nothing for a whole minute.
- **Another Camerata server uses the same data folder** on another address. A data folder has one
  server at a time. Quit the other one, then press **Start again**.

**When the server stops while the app is open.** Keep the window open: what you decided and the
server has not stored is only kept there, and it is sent when a server answers again. While no
server of this app is there, the screen sends nothing, and **Start over** clears nothing and says so.
Drafts, decisions and the review name the data folder of the window. So do **Reset onboarding**,
**Remove from list**, **Complete onboarding**, opening and importing a project, and everything that
deletes or replaces something, stops a run or starts paid work, **Rescan changes** included. A server
on another folder refuses them, so they never land in another data folder and nothing paid starts
there.
When the refusal stays although only your own server runs, the file `folder-id` in the data folder
was replaced: close the window and open it again. What the screen shows as not saved is lost then,
so write it down first.

**When the saved draft cannot be read.** The server may be away for a moment just when a project or
its results open. The screen then says that the saved draft could not be loaded, shows no results and
saves nothing, so the draft stays as it was. It reads again every few seconds and goes on by itself.
An inspection that runs meanwhile stays on the screen, with **Stop inspection**.

**The command line names no data folder.** A command that works with a running server (`stories`,
`uows`, `assign`, `start-run`, `rescan-changes` and the like) is served by whichever server answers
on its address, on the folder that server uses. With two data folders, name the address of the right
one with `--bff-url` or `CAMERATA_BFF_URL`.

**Complete onboarding** and **Accept alternatives** wait for the saved draft and say so after ten
seconds. The line at the bottom of the window says what happens:

- **The server crashed.** The app starts it again by itself, on the same data folder and address. It
  tries five times with growing pauses, and at most ten times within an hour. If the server still does
  not stay up, the line says so and has the button **Start again**.
- **The server does not answer but still runs.** It may be busy with an inspection, so the app waits
  for it. The line names its process. A server that you started by hand is never stopped by the open
  app: quit it yourself, then press **Start again**.
- **The server program was replaced by another version while the app was open.** The app stops the
  new server at once and sends it nothing. Put the server program of the app's version back, then
  press **Start again**. If you cannot, write down the decisions the screen shows as not stored,
  then close the app and open it again.
- **Two copies of the app are open and you close the one that started the server.** The other copy
  starts the next server within a few seconds.
- **Someone stopped the server, or it was started by hand and is gone.** The app does not start it by
  itself. Press **Start again**.

An inspection that was running when the server stopped is interrupted, as after a restart of the app.
It is saved, and the app never goes on with it by itself: once the server is back, the Inspection
screen offers "This inspection was interrupted" with **Run what remains** (§3, step 6a).

### Backend: CLI vs API (per project)

Every project-scoped AI call, including the brownfield scan, the alternative-recommendation pass,
the disagreement rescan, and the governed dev loop, is driven by that **project's own Backend
setting**, not a global switch. Set it per project in that project's **Settings**:

| Option | How it works | API key needed? |
|--------|-------------|-----------------|
| **CLI** (development only) | Spawns the `claude` CLI using the operator's logged-in Claude Code subscription | No |
| **API** | Calls the Anthropic Messages API directly | Yes |

A new project starts on **API** as a client engagement, and a client engagement refuses **CLI**.
The operator picks **CLI** only for the operator's own development, after turning off **Client engagement**.
API is the backend for client work because it is metered, single-party and nameable in a contract,
which a subscription running on the operator's own machine is not.

If a project is set to **API** and no Anthropic API key is configured, AI steps on that project
(scan, decomposition, clarification questions, story and design authoring, diagrams, mockups,
escalation chat, code review) do not run and report why; they never fall back to the Claude Code
subscription: the scan/audit page shows an **"AI review did not run"** banner explaining why, and
the deterministic security floor still runs on its own. This applies to a run that asked for the AI
review. An inspection set to **Deterministic checks only** asks for none, so a project with no key
still runs it, the run ends **complete** with no failed part and no banner, and **Export product**
builds its package; the report says the AI review was not requested. To unblock it, add an **Anthropic API
Key** in **Settings** (the row is always there, whatever the Chat backend is; the pre-flight links
to it when the key is missing; the key is stored in the OS keychain, never in files or the repo; it
takes effect on the next run, no restart needed) or switch that project's backend back to **CLI**.

**Chat backend (a separate, global setting).** One global toggle in **Settings**, labeled **Chat
backend**, controls only the project-less chat assistant (the chatbox that lives outside any
project). It does not affect any project's scan, recommendations, rescans or dev loop: those
always resolve from that project's own Backend setting above, never from the chat setting. While a
project is open, the chat follows that project's own Backend too, the rule its inspection follows, so
a client engagement's chat runs only on the API.

**macOS: stop the Keychain dialog after every rebuild (one-time setup).** macOS remembers
"Always Allow" per program, and a freshly built `camerata` is a new program each time. Camerata
therefore reads the Anthropic key through a small separate reader that rarely changes:

1. Install it once: `scripts/install-key-reader.sh` (it puts `camerata-key-reader` in
   `~/.camerata/bin/`).
2. Approve it once, by running it yourself: `~/.camerata/bin/camerata-key-reader >/dev/null`,
   enter your login password and choose **Always Allow**. Do this in a terminal, not through the
   app: the app stops waiting after 5 seconds.
3. From then on, rebuilding Camerata does not ask again. If the reader is locked out, denied or
   missing a key, the run stops with "no API key is configured" instead of hanging.

The reader asks again only when the reader itself is rebuilt differently (a Rust or dependency
update, or a different build mode); run step 2 again then. Setting `CAMERATA_NO_KEYCHAIN=1`
turns all of this off.

### Container tool (for a client's tests)

Not in the app yet: the container runner is built, and the run settings that select it are being
built. When they land, a client's code is never built or tested on your machine directly: when a
client Fix run checks its work, the client's install, build and tests run in a container. Install
one Docker-compatible tool: **OrbStack**, **Colima** and **Docker Desktop** each give you the
`docker` command; **Podman** and **nerdctl** work too. Start it before the run. If you use Podman
or nerdctl, set the container command to `podman` or `nerdctl`.

What the container gets: a copy of the repository (not your checkout itself; the copy is deleted
afterwards) without its git data and none of your environment variables. Files that are secret by
convention stay out of the copy: `.env` files, keys and certificates, private SSH keys,
`.git-credentials`, `.netrc`, `.pypirc`, the registry configs `.npmrc` and `.yarnrc.yml` (they
often hold a registry token) and any file with "secret", "credential" or "credentials" in its
name unless it has a source code extension (`config/secrets.yml`, `secrets.tfvars`,
`credentials.json`, `gcp-credential.json` and a bare `secrets` stay out; `secrets_manager.rs` and `credentials.spec.ts` are copied). Shell and
other script files are not source code for this rule, so `credentials.sh` and `secrets.sh` stay out
(`deploy.sh` is copied). A name with a dotted `secret`, `secrets` or `credentials` part stays out
whatever its extension (`prod.secret.exs`, `config.secrets.js`, `aws.credentials.js`). A name the
rule cannot tell from code stays out too, and the run record says the rule was unsure, so you can
opt it in if it is code: a dotted part that only holds one of the words (`prod.secret_key.exs`),
or a name whose first part is exactly one of the words, followed by a part that does not mark code
in a role (`secrets.prod.js`; `secrets.service.ts`, `secrets.spec.ts` and `secrets.d.ts` are copied).
The middle part `d` counts as code only on a type declaration file (`.d.ts`, `.d.mts`, `.d.cts`),
so `secrets.d.js` stays out.

The other forms a secret takes stay out as well:

- **Secret folders.** Every file below `.ssh`, `.gnupg` or `.aws` (with a joined digit read as
  the same name), below a folder named `secret`, `secrets`, `credential` or `credentials`, below
  a dot folder holding one of those words (`.secrets`), below a folder whose name ends in one
  (`k8s-secrets`; a copy marker or number at the end does not count, so `secrets_backup` and
  `credentials_2024` are secret folders too) or pairs one with an environment name
  (`secrets-prod`, `secrets-prod2`) and below a dot folder named for a key or token (`.keys`,
  `.api-keys`), whatever the file is called. Below any other folder whose name holds "secret" or
  "credential" (`secrets.d`, `secret_files`, `secret-store`), files with no source code extension
  stay out as unsure and source files are copied, so a folder about secrets keeps its code. A
  plain folder named for keys (`keys`, `api-keys`, `signing_keys`) works the same way:
  `keys/acme.json` and `keys/server.pem` stay out and `keys/mod.rs` is copied. A `tokens` folder
  is copied, because design tokens (`tokens/colors.json`) are a build input, but a file in it
  whose own name meets a rule (`tokens/api_token.txt`) still stays out. A folder whose name is
  not valid text cannot be checked, so its files stay out.
- **Key or token names.** A file with `key`, `keys`, `token`, `tokens`, `apikey` or `apikeys` as a
  word of its name and no source code extension (`api_key.sh`, `deploy-token.sh`, a bare `token`,
  `service-account-key.json`). A source file with one of those words as a dotted part or beside an
  environment name (`prod.token.js`, `prod-token.js`, `token-prod2.js`) stays out as unsure;
  `token.rs` and `cache_key.rs` are copied. A source file named for a kind of key or token stays
  out as unsure: `api`, `access`, `auth`, `private`, `deploy`, `signing`, `master`, `refresh`,
  `bearer`, `service`, `account`, `secret`, `ssh`, `jwt`, `client`, `session`, `oauth`,
  `encryption` or `id` (or a plural of one), right before `key`, `keys`, `token` or `tokens`, or
  joined to it (`api_key.py`, `access_token.js`, `private-key.ts`, `authtoken.js`,
  `secret_key.py`, `ssh_key.py`, `client_token.js`, `session_token.py`, `sessions_token.py`,
  `oauth_token.py`, `encryption_key.py`, `id_token.py`). A word after it is not a qualifier, so
  `token_auth.py`, `token_client.js` and `token.service.ts` are copied, and so are `client.js`
  and `session_store.py`. A digit joined to one of these words does not hide it (`api_key2.txt`,
  `token2.txt`, `oauth2_token.py`, `secrets-prod2.js` and the folders `secrets2` and
  `secrets-prod2` are read as the word; `token2.rs` is copied). A digit joined to an exact name
  counts as the same name (`.env2`, `id_rsa2`), while `id_rsa2.pub` is copied. Private SSH keys
  are `id_rsa`, `id_dsa`, `id_ecdsa`, `id_ed25519`, `id_ecdsa_sk` and `id_ed25519_sk`, also with
  a suffix after a separator (`id_rsa.bak`, `id_ed25519_work`, `id_rsa~`) or a joined digit
  (`id_rsa2`); a name ending in `.pub` is copied. `.env` files are `.env` and `.env` with any
  suffix after a separator (`.env.local`, `.env-production`, `.env~`, `.env copy`), direnv's
  `.envrc` (also with a suffix), any file with the `env` extension (`prod.env`, `app.env`), a
  name with a dotted `env` part followed only by environment names, copy markers or numbers
  (`prod.env.bak`, `prod.env~`, `app.env.local`, `app.env.production`) or by a common non-source
  suffix (`app.env.test`, `app.env.ci`, `app.env.save`, `app.env.txt`) and a name that starts
  with `env` followed by an environment or copy word (`env.local`, `env.prod`, `env.backup`);
  `.envoy.yml`, `env.ts`, `environment.ts`, `env`, `README.env.md` and `app.env.example` are
  copied.
- **Separators.** Every character that is not a letter or digit separates words as a dot does
  (`-`, `_`, a space, `~`, `+`, brackets and wide or no-break spaces): a source file whose name
  ends in `secret`, `secrets`, `credential` or `credentials` after one (`prod-secrets.js`,
  `aws_credentials.py`, `prod secrets.js`; a copy marker or number at the end does not count, so
  `prod-secrets (1).js` and `acme-secrets copy.js` stay out too), or
  that pairs one of those words with an environment name (`prod`, `production`, `dev`,
  `development`, `staging`, `stage`, `local`, `live`, `qa`, `uat`, `preprod`, `sandbox`), stays out
  as unsure. A name that starts with the word, holds it in the middle or has a `test`, `spec` or
  `service` word is copied (`secret-store.ts`, `test_secret_rotation.py`, `test_credentials.py`).
  A change of letter case inside a name separates words too, so `prodSecrets.js`, `AWSSecrets.js`
  and `privateKey.txt` stay out like `prod-secrets.js` and `private-key.txt`, and `SecretsManager.ts`
  is copied. This also leaves out source files named for a kind of key or token, or for a local
  one, in camelCase: `AuthTokenService.ts` and `localStorageKeys.ts` stay out as unsure and can be
  opted in. A route folder named `[secret]` (Next.js or SvelteKit) is a secret folder.
- **Look-alike letters.** Names are read in lower case with look-alike letters read as the
  letters they imitate (a Cyrillic `е`, a Greek `ο`, fullwidth, mathematical and accented letters)
  and invisible characters dropped, so `sеcrets.yml` with a Cyrillic `е` stays out like
  `secrets.yml`. A character the rules cannot read leaves the file out as unsure when it could
  hide a name the rules leave out: as a swapped letter of a watched word (`secret`, `credential`,
  `key`, `token`, `env`, `ssh`, `gnupg`, `aws` and the key file names), as an added mark or as a
  separator (read removed, as a dot and as a hyphen). When a name has more than one such
  character, each group of them side by side is read in each role on its own, and a group of two
  or more is also read as fewer letters (a look-alike letter carrying a mark), so a separator
  look-alike and an added mark in the same name (`prod∙se҃crets.exs`) and a look-alike letter
  with a mark on it (`secᎡ҃ets.yml`) still leave it out. Such a character inside a key or token
  qualifier or an environment name leaves the file out when the word it could complete would
  (`secrets-prᎤd.js` may be `secrets-prod.js`, and a folder named so leaves out its source files
  too); a short Cyrillic name is still copied when no rule would meet it. A name written in Chinese, Japanese,
  Korean, Arabic, Hebrew, an Indic script or Thai is copied unless one of those readings meets a
  rule, for up to six runs of unreadable characters (characters side by side) whose readings
  number at most 16,384 (longer runs need more readings, so five runs of four characters are
  already past it). Above that the name cannot be read every way and is left out as unsure: a long Russian or Greek name, or a
  name in one of those scripts with seven or more separated words, stays out, is named in the run
  record and can be opted in.
- **Hard links.** A file with more than one name stays out, because its other name may be a
  secret file inside or outside the repository.

A job can opt a named left-out file back
in, for a private registry or a test fixture that really needs it (a file below a secret folder is
named by its path, or by its bare name at any depth). The run record names every file
left out and the rule that matched, every file opted in, every opt-in entry that matched nothing
and the container command with the engine version it reported; when a step fails the agent is told which files were left out. If
a package manifest (`Cargo.toml`, `package.json`, `go.mod`, `pyproject.toml` and the like) was left
out because its folder's name holds "secret", "credential" or "key", the copy still leaves it out,
but when a step then fails the run says plainly that the step likely broke because of it, names
the files that folder rule left out (the first 20, then how many more) and says to add their paths
to the job's opt-in files (`opt_in_files`) and run again. The run record keeps the message with
every one of those files named and, on the rerun, lists every file let back in. A source file
left out by any rule (`session_token.py`, `client_token.js`) gets the same message when a step
fails: the run says the step likely broke because the copy left out source code, names the
files (the first 20, then how many more) and says to add their paths to `opt_in_files` and run
again. A
client test that needs a `.env.test` file must create it itself. Before anything is copied, the
container command must answer with a container engine's version: a command that only exits
cleanly (`true`, `echo`) is refused with "not a container engine".

Only the install step has network, and it can reach anything your machine can reach, including
services running on your machine; the build and the tests run with none. Each step runs in its own
container, and only the copy of the repository carries over from one step to the next, so the
install step must put what the build and the tests need inside the project folder (`npm ci` does;
for pip, cargo, Go, Maven or Bundler, point the tool's install folder into the project).

Each step has a time limit; a step past it is stopped and the run says "Could not run: timed out
after N minutes." A step that writes more than the copy size cap into its copy is stopped the same
way. The cap measures the copy of the repository only: what a step writes elsewhere in its
container (`/tmp`, its home folder) is not measured, so the cap does not bound the disk, and the
container runner is not used on a client inspection until that is bounded. The output the step wrote
before it was stopped is kept for you in the run record; the client never sees it. Stopping a run
part way also stops and removes its container, and only then deletes the copy. With Colima, the copy
is made in your system's temporary folder, which Colima does not share by default; if a run says
the container could not see the copy, share that folder with Colima or use OrbStack or Docker
Desktop.

Readiness will show a **Container tool** row (found, with the tool's name, or blocked with what to
install or start) before any model call, a client run that asks to test on your machine will be
refused with "Client tests run only in a container." and **Settings, This project, Limits** will
hold the container command, the install timeout (default 10 minutes), the test timeout (default 15
minutes), the output size cap (default 1 MiB), the container's memory (default 4096 MiB), CPU
(default 2) and process (default 512) limits and the copy size cap (default 10 GiB).

**Local-first:** Camerata stores only configs + pointers (JSON in the operator's OS app-data dir:
`projects.json`, `settings.json`, and one `onboarding-draft-<project>.json` per project); the repo code lives on the operator's own
machine. Each repo a project references must resolve to a local git checkout (see §5).

---

## 1. Projects (the container for everything)

A **project** holds its repos, ruleset and onboarded state. From the **Projects** home the operator can:
- **Create** a project (just a name to start).
  Each card says where the project stands and how many repositories it has. A project with an
  inspection says so even before its onboarding is completed ("inspected", "inspected in part",
  "inspection running" or "inspection not finished"), with the number of repositories of that
  inspection. It names the one that runs now, else the newest complete one, else the newest one that
  saved findings.
- **Open** one (the project tabs only appear inside a project). If the project has an onboarding
  that was not finished, a dialog asks whether to **Continue where you left off** or **Start over**.
  When the project's inspection is complete, Continue opens the page at the review table.
  Start over throws away the unfinished draft: the rules you ticked, the option you chose for a rule,
  your own rules that are not saved yet (a rule of your own is saved when you complete the
  onboarding) and the time the review timer counted. Saved inspections and your decisions stay, also a
  decision that the server refused or did not answer. The exception is one that could not be saved before
  Camerata was last closed: only the draft has it, so continue first to keep it. The button stands apart from the other one and asks once more (**Confirm:
  clear and start over**). While an inspection runs the dialog is called **An inspection is running**
  and still names an earlier one that can be opened. It is called **This project has an inspection**
  when one can be opened, and **Onboarding in progress** otherwise.
- **Export** the open project: a single, **path-free** `camerata-project-<name>.json` containing
  that project's repos (`owner/repo`), ruleset, which repos are onboarded, its settings and the
  Run limits that travel (§17, Limits). It does **not** include local paths, the operator's
  workspace settings or the budgets, which stay on each machine.
- **Reset onboarding** (asks **Confirm reset**): clears the project's onboarded state so the repos can be
  scanned again. The repos and the ruleset are kept.
- **Remove from list** (asks **Confirm remove**): takes the project off the list. It does not delete the
  project's data on this machine.
- **Delete project and all its data** (in the card's **Danger zone**): removes the project and every
  copy of its data Camerata holds for it, findings and the chat's conversations about rows included,
  and cannot be undone. On the Claude Code
  subscription that includes the session files of the project's development console steps and its
  chat, which Camerata lists before each call is made (a step whose list cannot be written is not
  sent). The dialog first
  shows what it will remove and what it keeps, and the button stays off until the operator types the
  project name. While a saved run of the project is being worked on (a scan, a resume, or a
  `camerata inspect` in another process) the delete is refused, names the run and removes nothing;
  Camerata locks each saved run before it deletes it, so a run that starts or resumes after the dialog
  opened refuses the delete the same way. Wait for the run to finish or stop it, then delete again. To remove only the code and keep the findings, use **Delete source code from this
  machine** instead (§5a).
- **Import** a project config; it **upserts** into the operator's local projects. If the operator already has a
  project with the same name, Camerata **warns before overwriting**. The operator's own workspace settings are
  never touched. The toast lists the Run limits the import brought in; after an overwrite that changed
  limits it stays until the operator dismisses it (§17, Limits). After import the repos have
  no local paths yet; resolve them in the Rules view (§5).

**Project config vs. project data:** the exported JSON contains only the project's transferable
config (repos, ruleset, onboarded state, tier map). Units of Work, the story spine, onboarding
drafts, and local repo paths are **local to each developer** and are never included in an export.
UoWs represent in-progress dev-lifecycle state (branch, stage, run history, decisions, sign-off) and
are machine-local; transferring them would produce overlapping work across developers. When the operator
imports a project on a new machine, the operator starts with no UoWs; they accumulate as the operator works.

---

## 2. The cockpit views

Inside a project the nav shows, left to right: **← Projects** (back to the Projects home), then
**Inspection · Governed Development · Rules · Routines · Repository Workspace · Design Canvas ·
Docs · Settings**. On the right of the nav row sit the token usage meter (§16) and the in-app
assistant bubble (§8). Before any project is open, the Projects home has its own small nav:
**Projects · Docs · Settings**.
- **Inspection**: bring a repo under governance and inspect it (§3).
- **Governed Development**: the work control surface: pull work items from a tracker (or author a new
  story from a blank UoW with AI), create a Unit of Work (UoW) from one, then run governed development
  on it with the human↔AI clarify loop, comment back and sign off (§6). There is no settings button
  on this page; all configuration lives in Settings (below).
- **Rules**: manage the project's ruleset after onboarding + the repo-path health check (§4, §5).
  Rule tables are grouped by domain, collapsed by default; clicking a row opens a rule-detail modal.
  This page is rules-only: model configuration has moved to Settings.
- **Routines**: schedule governed runs (templates, an in-app auto-fire scheduler, run history, and
  blocked-run review). Full walkthrough in §18.
- **Repository Workspace**: the local clones: clone status, branch and ship (push + PR) for dev work.
  If no workspace folder is chosen yet but a repo is already linked to a local folder, the page
  suggests that repo's parent folder as the workspace folder, one click to accept. The git panel's
  Sync row has **Pull, Push and Fetch all** (fetch all origin branches with no merge or checkout).
  The branch list scrolls once it gets long, and always shows main (or master) first.
- **Design Canvas**: co-design a work tree with the AI and publish it as a batch of issues (§6b).
- **Settings**: all configuration in one place, split into two clearly-labeled scopes (see §17). The
  Soft-context group also holds the **Work hierarchy** builder (define the operator's work-item types and nesting).
- **Docs**: the in-app documentation viewer. It has two buttons, **User Guide** and **Technical**,
  which show this guide and the technical reference (the same two files the assistant reads).

---

## 2a. Guided inspection (the walkthrough)

A short guided mode for the Inspection, from an empty app to an exported package. A small popup
points at the real control on screen (with an arrow, and the control lightly highlighted), says in a
sentence or two what it does, and shows "Step N of 12" with **Back**, **Next** and **Exit**. It
never clicks, types or decides anything for the operator.

**Turning it on**
- The **Guided inspection** switch on the **Inspection** screen, where an inspection starts. On
  means the walkthrough runs alongside the real flow; off hides it. The switch is remembered for
  the operator on this computer (it is an app setting, not part of any project, so a project export never
  carries it).
- On a first launch with no projects, the Projects home offers it once: "Want a guided first
  inspection?" **No thanks** is remembered and the offer is not made again; the switch stays
  available.
- **Start walkthrough** in the **Help** menu, or the same line in the command palette (Ctrl+K or
  Cmd+K), starts it again from step 1 at any time.

**How it behaves**
- Most steps move on by themselves when the operator does the thing (open a project, press the audit button).
  If the operator starts it with the thing already done (from inside an open project, step 1 is already
  satisfied), it skips that step. **Next** skips ahead, and is how the steps that only explain are
  passed. **Back** goes back.
- If the control is not on screen (the operator is on another page, or the inspection has not run yet), the
  popup says how to get there instead of pointing at nothing.
- **Esc** exits, as does **Exit** (and **Done** on the last step); exiting also turns the switch off.
  Esc is left alone while a reason prompt, the code viewer, the stacked view, the palette or a dialog
  is open, or while the operator is typing in a field.
- It gets out of the way: while a reason prompt, the code viewer, the stacked view, the command
  palette or any dialog is open, the popup is hidden and it comes back when they close. Starting
  the walkthrough is refused (with a note saying why) while any of those is open. Only the
  palette's own **Start walkthrough** line can start it with the palette open (it closes the
  palette itself); the Help menu cannot.
- Keyboard and screen readers: starting it moves the keyboard into the popup, each step is
  announced, and closing it puts the keyboard back on the control it was pointing at (on a bar or
  a block, the block itself, never on a button inside it, so a stray Enter cannot decide a
  finding). For the run and export steps it leaves the keyboard on the area around the button, not
  the button, so a stray Enter cannot start a paid run or an export. The popup only listens for clicks and Esc while it is running, so a key pressed
  between walkthroughs does nothing to the next one.

**What it covers (twelve steps).** Create or open a project; add the client repository; the client
name; the model backend and where the key is saved; the stack rules; the spend limit, with the line
count and cost estimate just below it; running the inspection; failed or skipped passes; the review
queue and its four decisions; the speed tools (stacked review, the code viewer, the palette); review
time; exporting the package. This first version covers the Inspection only. Where a step's own
control does not exist, it points at the nearest control that does.

---

## 3. Onboarding a repo (the main flow)

Open **Inspection** in the project's navigation. The flow: **detect stack → pick rules → scan the repo for violations (audit)
→ triage findings → apply governance → (optional: wire CI) → onboarded.** The **violation scan is a
core part of onboarding**, not an afterthought: it is where Camerata reads the operator's existing code and
surfaces what already violates the rules (existing hardcoded secrets, SQL injection, disabled TLS,
architectural problems, and more), so the operator starts governed development from a known baseline. The operator
*can* skip it and just apply the governance files, but running it is strongly recommended.
Onboarding state **auto-saves** continuously, so the operator can quit and reopen without re-scanning (a
fresh scan starts a new session; a crash mid-scan just re-runs the scan).

1. **Point at the repo(s)**: **browse to each repo's local folder, or clone it from its GitHub
   address.** Onboarding is **local-first**: it reads the code on disk, so a repo must be on this
   machine before it is read. Camerata derives the
   `owner/repo` from the folder's git origin (used later only for push / PR) and **records the local
   path**, which makes it a workspace repo immediately, "add a repo to onboard" and "add a repo to
   the workspace" are the same act. **No GitHub connection is needed to onboard a folder**; a token is only
   used later, to push the governance branch and open a PR (and to clone a private repository by its
   address, below).

   **Add a repository by its GitHub address.** Under the folder picker, type the repository's https
   address (`https://github.com/acme/widgets`, with or without `.git`) and press **Clone from GitHub**.
   Camerata clones it in the app (no `git` program is needed), into the workspace folder as
   `<workspace folder>/acme/widgets`, and lists it like a repository picked by folder. A line under the
   field says what it is doing (Contacting GitHub, Downloading the repository, Unpacking, Writing the
   files, Finishing) and a message names the folder when it is done.

   - **A private repository needs the GitHub token saved in Settings first** (the GitHub Token row).
     Camerata uses it only for this clone, holds it in memory while the clone runs and never writes it
     into the clone, a message or a log. Without it a public repository still clones.
   - **No workspace folder yet?** Camerata does not open an empty folder picker. It says no workspace
     folder is set and offers one, `<your home folder>/Camerata/repos` by default. **Use this folder**
     saves it as the workspace folder and starts the clone; **Choose another folder…** opens the picker
     instead. Nothing is made or saved until you accept.
   - **A clone that fails leaves nothing of itself behind**, and each failure says what to do. The
     workspace folder you accepted stays, so when the reason is fixed press **Clone from GitHub** again:
     a wrong address ("Only https addresses can be added…", or a repository on another host, or an
     address that does not name one repository); no token saved for a private repository ("no GitHub
     token is saved…"); a token GitHub did not accept ("Replace it in
     Settings"); both come with a **Go to the GitHub Token** button that opens Settings with that row in view and its field focused; a repository that is not there or that the saved token cannot see; a destination
     folder that already exists (it is never changed or replaced; "nothing was changed"); the network
     failing ("The connection to GitHub failed…"); and a repository with no commits.
   - An address with a user name or a password in it is refused without repeating it. Remove that part
     and save the token in Settings instead.

   **Pick the repository's own folder.** A folder inside a repository (say `src/api` inside a clone of
   `acme/widgets`) is refused, because a repository's history, branches and commits belong to its root.
   A notice under the picker says "This folder is inside the repository acme/widgets
   (/work/acme-widgets). Pick the repository's own folder." and offers one button, **Use acme/widgets
   instead**, which picks the root. The root goes through the same checks as any pick, so the
   already-onboarded guard below still applies. A refused folder adds no row: the list only ever
   shows the repository the operator picked.

   **A saved folder never changes silently.** Camerata keeps one local folder per repository on this
   machine, shared by every project that has it. If a pick would change the folder another project
   reads for a repository (another clone of it, say), Camerata asks first, naming the other projects
   but not the open one: "This changes the local folder of acme/widgets for: Example Client Ltd
   Portal." **Change for all** saves the new folder for every project; **Cancel** changes nothing.
   This holds for a first save too: when nothing is saved yet but another project reads the
   repository from the workspace's own checkout (`<workspace root>/acme/widgets`), picking a
   different clone asks the same way. When no project reads the repository from anywhere, nothing is
   asked. Another project counts as having the repository when it lists it, when its saved onboarding draft
   lists it or when any inspection of that project covers it. A project made on the Inspection
   screen lists no repositories, and Browse alone stores nothing for it: its draft is saved once the
   scan of the repository has run and its results show (**Propose rules**), so that is the moment it
   starts to count. A project that browsed a folder but never scanned is not counted yet, so a
   folder change made in another project does not name it. A project that never touched the
   repository is never named. The same confirm appears on **Resolve…** on
   the repo health panel, on **Select existing clone...** in the **Link this project's repo**
   dialog and on **Link to this folder...** in the Workspace tab. A folder Camerata could not check (a broken `.git` file, say) is refused under the
   picker with the reason. While a pick is being checked and saved its buttons are off, so a double
   click saves once.

   **A folder saved before this rule can still be a subfolder.** Before Camerata refused folders
   inside a repository, a pick could save one (`src/api` inside a clone of `acme/widgets`, say) as the
   repository's local folder. Such a folder needs attention: opening the project pauses it, and the
   **Link this project's repo** dialog says "The saved folder /work/acme-widgets/src/api is inside the
   repository at /work/acme-widgets, not its root. Select existing clone... and pick
   /work/acme-widgets." A paused project shows no tab until it is linked, so click **Link repo**,
   then **Select existing clone...** and pick the root. Wherever the repo health panel is shown it
   draws the same line, with **Resolve…** in place of **Select existing clone...**. Picking the root
   follows the rules above, so it asks first when another project has the repository, and the
   project is no longer paused once it is saved. Until it is resolved an inspection of that
   repository is refused with a sentence that names the root (`camerata inspect --repo` on a
   subfolder refuses the same way, naming the root); with **allow partial** the report
   lists the repository as not inspected, for the same reason. A saved folder inside a different
   repository is not offered that repository's root: it says the folder is a different repo and
   names that repository's origin.
   Starting a new repository from scratch never takes over a name already in use: if the name
   already has a saved folder, or another project has a repository with that name (listed, in its
   saved draft or in one of its inspections), Camerata refuses it before anything is created and
   asks for another name.

   **Already-onboarded guard:** if the operator points at a repo this project has already onboarded, Camerata
   **refuses with an error** rather than silently re-running. Onboarding is a one-time act per repo;
   to change a repo's rules after the fact, edit them in the **Rules** view (§4), don't re-onboard.
   If the operator genuinely needs to rescan a repo from scratch, use **Reset onboarding** on the project card
   in **Projects** home. It clears the onboarded marker (and the in-progress draft) so the repo can
   go through the scan again; the repos and ruleset are kept as-is.
2. **Scan + propose per-repo rules**: Camerata reads each repo's **local working tree** (it never
   downloads code from GitHub) and detects its stack: languages from extensions, frameworks from
   manifests, **IaC** (Terraform, Terragrunt, Bicep, Pulumi, CloudFormation) and **CI/CD** (GitHub
   Actions, GitLab CI, CircleCI, Azure Pipelines, Travis, Bitbucket, Drone, Jenkins). It proposes a
   starter ruleset **per repo**.

   **A failed Propose rules says why and offers Retry.** When Propose rules cannot finish, a red
   notice appears under the button with one plain sentence for the cause and a **Retry** button. The
   causes are: no model key ("Add an Anthropic key in Settings, then press Retry"), the model
   refused the request, the service could not be reached, the attempt took too long and no
   repository could be read (the sentence names it and says to check that its folder is still
   there). A failure Camerata cannot place still shows a sentence with what it saw, and Retry. The
   rules you had chosen before the failure stay chosen: a failed attempt changes nothing on the
   screen or in the saved draft, and **Retry** proposes again without clearing your choices. The
   same notice shows when you press **Run what remains** on a saved inspection and its report cannot
   be fetched, so a refusal is never silent there either. When you ask for several repositories and
   some cannot be read, the rules still appear for the others and an amber note under the button
   names each repository that was left out and why; fix its folder and press **Propose rules** again
   to include it.

   **AI app.** A repo that builds on a model API (an AI library in a dependency file, a Deno
   import of a model SDK such as `npm:openai` or a string in the code naming a model provider's
   API host) shows the chip **AI app** in the detected stack list, and a line under it says why:
   "Found in:" with up to three signals and "and N more", for example "package.json (openai)",
   "package.json (openai, dev dependency)", "npm:openai in supabase/functions/chat/index.ts" or
   "calls api.openai.com in src/ai.ts". The chip says only that the repo was detected as an AI
   app; there are no AI rules (the `ai-app` domain) to propose yet. A repo with no such signal
   shows no chip and no line, and a package only named like a library (`openai-notes`) does not
   count. Test files and fixtures count like any other file.

   **AI call map.** Every inspection also builds, with no model call, a map of the model calls
   in each repo's JavaScript, TypeScript and Python code (which library, provider, operation and
   model id) and saves it with the inspection. A repo with no **AI app** chip has no map, and the
   saved inspection says so ("not armed"). The map reads JavaScript, TypeScript and Python only,
   and states what it does not read: `.vue`, `.svelte` and `.astro` files, Jupyter notebooks
   (`.ipynb`), source files in other languages (Go, Java, C#, Rust, shell scripts, SQL and so on,
   by extension), test, vendored and built code and the files the inspection skipped while it
   walked the repo (too large, not text, past the file limit, excluded, generated, build output,
   a type the inspection does not read, a name that is not valid text or a symbolic link), each
   with a file count. **A map with no call listed does
   not mean the app makes no model call**: a call in one of those files is not in it. An
   inspection saved before the map existed says "map not built", never "no model calls". The map
   is kept with the saved inspection; it is not in the client package yet.
   Dependency files the inspection does not inspect (`go.mod`, `Gemfile`, `Pipfile`, `build.sbt`,
   `deno.jsonc` and the .NET project files) are opened only to look for AI libraries: they are not
   inspected, billed or counted. A `go.mod`, the .NET project and solution files (`.csproj`, `.sln`,
   `.fsproj`), a `Pipfile` and a `build.sbt` are also read for the frameworks they name (below).
   What Coverage says about them is unchanged.

   **Go and Spring from their manifests.** A `go.mod` shows **Go modules** in the detected stack
   list, with the Go frameworks it requires (Gin, Echo, Chi, Fiber, Gorilla Mux, GORM and the
   rest), and a `pom.xml` naming Spring (a `spring-boot-starter`, for example) shows **Spring**. A
   `pom.xml` is read like any other file. A `go.mod` is read for the stack only: it is not
   inspected, billed or counted, and Coverage lists it as "this file type is not inspected yet;
   only its declared runtime and package versions are checked", never as a file type not
   recognized.

   **.NET, Python and Scala manifests.** The same way, a `.csproj` or `.fsproj` naming ASP.NET Core
   shows **.NET** and **ASP.NET** (and **Entity Framework Core** when it names it), a `.sln` shows
   **.NET**, a `Pipfile` shows the Python frameworks it names (Django, Flask, FastAPI, SQLAlchemy,
   Pydantic) and a `build.sbt` naming Spring shows **Spring**. They are read for the stack only:
   not inspected, billed or counted, and Coverage lists them as before.

   **Database libraries of JavaScript apps.** Prisma (also a `.prisma` schema alone, and Prisma 8),
   Drizzle, TypeORM, Sequelize, Knex, Kysely, MikroORM, node-postgres, Postgres.js, mysql, mysql2 and
   better-sqlite3 show as a chip and bring the database rules, with no SQL file needed. Mongoose, the
   MongoDB driver, Firestore and Prisma or MikroORM on MongoDB bring only the rules that make sense
   without tables. The library has to be a dependency of the app or be used in its code: a comment, a
   lock file, anything in a test folder or a development dependency that no code uses is not enough.

   A `.prisma` file is read like code. It counts as lines, so it is part of the price, and it is
   searched for secrets.

   A project saved before keeps its choices. When it holds none of the rules that such a library
   brings, the inspection says so in one line: "this app uses Prisma, and 15 database rules for it are
   not part of this inspection", with their IDs. To run them, choose them in **Rules**. Once one of
   them is chosen, the line stays away.

   **Blockchain client and Anchor program.** A repo whose dependency file names a blockchain
   client library shows **Blockchain client** in the detected stack list with the library, for
   example "Blockchain client (ethers)". The libraries are `ethers`, `viem`, `web3`, `wagmi`,
   `@solana/web3.js`, `@solana/kit` and `@coral-xyz/anchor` in `package.json`, `web3` in a
   requirements file or `pyproject.toml` (shown as web3.py) and `go-ethereum` in `go.mod`. A
   `Cargo.toml` naming `anchor-lang` shows **Anchor program**. Neither has rules of its own yet,
   and Coverage says so on its general rules line (below).

   **Read under the general rules only.** Each language or framework the scan detects that has no
   rules of its own gets one line, in the pre-start check, in `camerata count` and in the
   package's Coverage section: "Kotlin: read under the general rules only; no rules written for
   Kotlin yet." The files are read and billed like any other; the line says which rules they were
   held to. A Blockchain client reads "Blockchain client (ethers): read under the general rules
   only; no blockchain rules yet." and an Anchor program reads "Anchor program: read under the
   general Rust rules only; smart contract checks are outside this inspection." Coverage also
   names, per repo, the areas whose rules ran on it ("Rules applied: Security, API and server, Tests."): a
   line under "Checked against:" in the PDF's Coverage and a row of the workbook's Rules checked
   sheet. It is not a gap, so a
   run with nothing left out still says "Everything in scope was checked."

   **The scan is current-branch-only.** It reads whatever is checked out on disk right now; it does
   not check out or select a branch for the operator. Switch branches first (**Repository Workspace**, click a branch on the repository card) if the operator wants a different branch
   scanned.

   **The scan follows the operator's `.gitignore`** (gitignore-aware walking). For git repos, Camerata walks
   the working tree with ripgrep's gitignore engine, which honours `.gitignore` at the root and in
   subdirectories, `.git/info/exclude` and the global gitignore. A file that is gitignored is
   **skipped**: no findings are generated for it. A file that is **committed to the repo** (not
   gitignored) is **still scanned**, even if it has a sensitive name like `.env`. This is deliberate:
   a committed `.env` with real credentials is an actual leak because it is version-controlled and
   visible to anyone with repo access. The scan is enforcing what git sees, not what the filename
   suggests. For directories without `.git`, Camerata falls back to its built-in noise denylist
   (`node_modules`, `target`, build/cache/generated dirs, lockfiles, …).

   **Build output, vendored code and lockfiles get the secret search, and nothing else.** The
   inspection does not read them, bill them or count their lines. The pattern checks for secrets
   (hardcoded secrets, private keys, vendor tokens, secret files) open the committed ones, and the
   ones in the working tree that are neither tracked nor ignored, with no model call, because a
   build bakes environment values into bundles and a lockfile can carry a registry token. Three
   classes, each named in Coverage: generated files by name or folder (`dist/`, `build/`,
   minified bundles, source maps, codegen output), vendored code and installed dependencies (a
   committed `node_modules/`, `vendor/`), and lockfiles. A found secret is a normal row with its
   file and line, masked like any other. One exception to "nothing else": generated code in a
   `generated/` folder or with a `.gen` or `.generated` suffix may still be given to the
   architectural check as reference text (it is not billed or counted, and nothing in this
   paragraph changes what that check reads). Coverage states this only when the run met such a
   file: a `dist/` bundle, a minified file or a source map is not given to that check.

   The search has limits, stated in Coverage. A file over 20 MB or that is not text (UTF-8, or
   UTF-16 with a byte order mark) is **not searched**: its contents are not looked at and its name
   is not checked either. The search opens at most 256 MB of these files in one run, all repos
   together, charging every file it opens, and names at most 100,000 files per repository; what
   does not fit is not searched, and Coverage counts it ("N not searched"). Binary files (an image,
   a font, an archive), version control data and a folder named in `CAMERATA_SCAN_EXCLUDE_DIRS`
   are not opened and are in no Coverage count. A file excluded by agreement is never opened,
   and an ignored folder that was never committed is never walked. In a folder that is not a git
   checkout the search covers lockfiles and files named as generated, but not `node_modules/`,
   `vendor/` or build folders, because the folder cannot say which of them are committed;
   inspections of clones are git checkouts. When the security floor is off ("AI review only"), or a
   recheck could not run the search, the method text says these files "were not searched for
   secrets in this run" and Coverage claims nothing about them; when the search ran and met none
   of these files, the method text says so. If the search task itself stops before it finishes,
   Coverage lists it as a failed pass ("secret search over build output, vendored code and
   lockfiles") and the repository's files of these classes were not searched; `--recheck-saved`
   cannot clear that pass (it is a failed part it does not redo), so run the inspection again in
   full to clear it. A saved run that has no search record is searched by a recheck only when its
   security floor ran the secret checks on every repository; a recheck of a run that spans more
   than one repository whose search already ran adds nothing.
3. **Pick rules**: each repo has its **own** recommended-rule table; a repo single-select switches
   which repo the operator is editing. Selection is **per repo**: a rule ticked for repo A is bound to A only.
   **Project-level rules** apply to every repo. Click any rule to read its decision question, the
   options, the default and each option's rationale and to choose an alternative. **Option choices
   are also per repo**: adopting an alternative for a rule while viewing one repo does not change
   another repo's choice. A recommended rule that still needs an alternative chosen is **highlighted
   amber**, with a "Needs option" filter to find them and an informational hint naming them, but it
   no longer blocks Audit or Add-rules. The operator can leave it unresolved and proceed: the audit itself
   recommends an alternative for it (see step 4).

   **Opt-in CI security rules are never pre-checked.** The two security-scan rules
   (`CICD-SEMGREP-SECURITY-SCAN-1`, `CICD-CODEQL-SECURITY-SCAN-1`) appear in the list as
   **"Available"** (no recommended badge, no pre-checked checkbox). The operator opts in deliberately. See §3
   step 6 for details.

4. **Scan the repo for violations + triage (recommended core step)**: scan the existing code to
   surface what already violates the rules. This is the heart of brownfield onboarding: the operator can skip
   it and apply governance straight away, but it is where Camerata finds the existing security and
   architectural problems in the repo, so running it is strongly recommended. Each repo
   is scanned only against **its own selected rules** plus the always-on **deterministic security
   floor** (hardcoded secrets, raw-SQL concatenation, secrets in URLs, private-key blocks, vendor
   credential tokens, secret-bearing file paths, TLS verification disabled, ranked Critical, free +
   instant).

   **Scan-type selector, what to run.** At audit-start two checkboxes decide which passes run, both
   **on by default** (today's behavior):
   - **AI architectural review**: the LLM scan of architectural/structured/prose rules (and the deep
     tier). Unticking it skips **every** model call: **no tokens** are spent.
   - **Deterministic scans (floor + linters)**: the always-on security floor **plus** the scan-time
     mechanical preview (below). Local, **no LLM, no tokens**.

   The operator needs at least one ticked; if the operator unticks both, Camerata runs both rather than nothing. **Pick
   deterministic-only** for a fast, free pass (it's also the cleanest way to sanity-check the linter
   findings); **pick AI-only** for just the judgment review. The deep-report toggle is hidden when AI
   review is off (the deep tier is itself an LLM pass). The scan-mode picker below (Parallel /
   Sequential / Background / Batch) is unchanged.

   **Two different axes, and conflating them is the usual confusion.** A finding row carries both,
   and they answer different questions:

   - **WHO produced it, and how much authority does it carry** (enforced / preview / advisory). That
     is the three-way split immediately below, and it is what the triage table's **Authority** column
     filters on.
   - **WHAT the row asserts about the codebase** (defect / deviation / convention observed / no
     convention / not assessed). That is the finding `kind`, added 2026-10-09 and it is what the
     exported artifacts partition on. A row is no longer simply "a violation or not": three of the
     five kinds assert that nothing is wrong. See **"What the five finding kinds mean"** further down
     this section.

   **Three kinds of finding by AUTHORITY, and the difference matters:**
   - **Deterministic floor** (`SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-RAW-SQL-CONCAT-1`,
     `ARCH-NO-SECRETS-IN-URL-1`, `SEC-NO-PRIVATE-KEY-1`, `SEC-NO-VENDOR-TOKEN-1`,
     `SEC-NO-SECRET-FILE-1`, `SEC-NO-DISABLED-TLS-1`), pure regex/logic, no LLM. **Repeatable**
     (same code → same result, same rule-id, same line) and these are the checks the layer-1
     gate enforces on new writes. One differs: a host name or a model
     name that its line proves to be another field's value (beside `'x-api-key': FORECAST_KEY`, with nothing else
     written out on the line) is no finding of
     an inspection, but the gate still refuses it and Camerata still masks it. Without that proof it stays a
     finding, so check a long host name reported as a key before you pass it on. Treat their rule-ids as **stable/canonical**. In the triage table
     they carry a green **"Rule · enforced"** badge.
   - **Deterministic preview**: findings from the **scan-time preview** (below): the operator's selected
     mechanical rules' own linters, run by Camerata during the scan. **Deterministic** (stable
     tool rule-ids) but **advisory**; they are **not enforced until the CI story wires them**. They
     carry a purple **"Preview · not enforced until wired"** badge.
   - **AI-suggested (architectural)**: model-inferred issues regex can't catch (layering violations,
     N+1, missing auth on writes, god objects, GET-with-side-effects). These are **advisory**, and the
     model **invents the rule-id** per finding, so the id, severity and exact set can **vary run to
     run**. Read them as "the model flagged this pattern," not as a fixed rule. They carry a blue
     **"AI · advisory"** badge. The calibration pass recalibrates severity and flags low-confidence ones
     but never drops any; the operator makes the final call.

   The triage table's **Authority** column shows these three tiers and is **filterable** (enforced /
   preview / advisory); the CSV export carries the `preview` / `preview_tool` columns.

   **Test badge, Needs-review state and Self-referential findings.** Three extra flags appear in the
   finding table:
   - **Test badge** (yellow): the finding is in test code (a test file path, or a line inside a
     `#[cfg(test)]` block). Test-scope violations are down-ranked to low severity, except those
     of a rule about tests, such as a test that checks nothing. The nuance: a real secret in production code in the same file stays Critical even if the file also contains a test
     block; classification is per-finding-by-line, not per-file.
   - **Needs review** (orange): the calibration pass flagged this finding as uncertain; read the
     reason and decide.
   - **Self-referential** (gray badge, status `suppressed-self-reference`): Camerata's own rule
     descriptions contain the very patterns it looks for. When the scanner reads a governed repo's
     `CONVENTIONS.md` or `AGENTS.md` and encounters a rule directive such as "Do not set
     `verify=False` in TLS configuration," it would otherwise flag that line as a TLS-verification
     finding. Findings like this are marked Self-referential and do NOT count toward the active
     violation tally. They are visible in the report so the operator can confirm they are noise, but they do
     not drive the gate, and they do not contribute to the CI gate count.

     **The safety property:** this suppression applies ONLY when BOTH the file is a Camerata-emitted
     governance artifact (`AGENTS.md`/`CONVENTIONS.md` with the Camerata header, a `.camerata/` file
     or a corpus TOML) AND the matched snippet is traceable to a rule's description text. A real
     credential pasted into `CONVENTIONS.md` that is not part of any rule description still flags as
     `active`. Ordinary source files (`app/config.py`, `src/main.rs`, etc.) are never suppressed
     by this mechanism regardless of what text appears in them.

   **Scan coverage section.** Below the violations table, a separate **"Scan coverage"** section
   lists tools that didn't run (missing binary, etc.) and any selected rule that was not checked
   as informational notes. A rule no scan tool is wired for is still checked when the ledger
   shows it ran (the AI review judges it, or a secret floor or checker answers it), so it gets no
   note. A rule that did not run in a repo keeps a note there: `<RULE> was not checked in this
   inspection: no tool here checks it and the AI review did not run on it.` These are **not
   violations**; they tell the operator where coverage has a gap, so the operator knows what the
   scan did and didn't check. Each note names the repo it is about between the tool and the
   message (for example `osv-scanner  acme/api  dependency audit (osv-scanner) did not run ...`),
   so a scan of several repos says which one a note means. A note about the whole scan names no
   repo.
   The section is a closed container with the number of notes beside its name; click it to open.
   The open list scrolls inside a fixed height and uses fixed columns (tool, repo, message), so
   every message starts at the same place and a long repo name is cut with an ellipsis (hover for
   the whole name). A note that repeats across repos with the same tool and text is one line saying
   how many repos it covers (for example "13 repos"); click it to list every repo. The number
   beside the name still counts every note. The pre-start list of files that will not be read is a
   closed, scrolling container too ("Files not read", with the number of files).

   **Excluded by agreement patterns and the pre-start notice.** A project's Excluded by agreement
   list names files a run never reads and never bills; each one is listed under Coverage as
   "excluded by agreement". A symbolic link the list names (under an excluded folder, or of an
   excluded file type) is listed the same way, as excluded by agreement, when a file of its type
   would be (a `.png` link there is listed nowhere, as a `.png` file is); a link the list does not
   name is listed as "a symbolic link; what it points to is not read through it". A Git submodule
   whose folder holds no file is listed by its path as "a Git submodule that was not fetched; none
   of its files were read". To include it, run `git submodule update --init --recursive` in the
   checkout first. Before a run starts, the desktop and `camerata inspect` check the list
   against the files of each repo. A pattern that matches no file anywhere stops the start until
   you remove it or fix it ("Excluded by agreement holds a pattern that matches no file"). A
   pattern that matches only files in a folder Camerata never reads anyway (`node_modules`,
   vendored code, build output) does not stop the start: it is a warning, because the pattern is
   harmless. The desktop says "A start is not held; you can remove it" and still offers
   **Remove pattern**, and `camerata inspect` prints `warning: Excluded by agreement holds
   "<pattern>" (matches no file: <folder> is never read, so this pattern is not needed); the start
   goes ahead` to stderr. `camerata count` prints "warning: <pattern> matches only files never
   read; excluded by agreement; nothing here is read by default". The package still lists the
   pattern in its Coverage section, the PDF and the workbook, marked "excluded by agreement;
   nothing here is read by default". A file over the 1 MB file size limit, or with a line longer
   than 97 KB, never stops a start. Before the start the desktop lists it, with its size, as a
   warning ("1 file will not be read for the inspection (over the 1 MB file size limit)") and
   leaves Start on; `camerata inspect` prints the same warning to stderr. The file is not read for
   the inspection, sent to a model, billed or counted. The secret checks still search its
   contents by pattern, never by the model, so a token or key inside it is found and reported with
   its path and line, masked like any other. With "AI review only" the security floor is off, so
   the warning says the file is not searched for secrets in this run. A TOML file (a `Cargo.toml`,
   `pyproject.toml` or any other `.toml`) nested more than 32 levels deep is treated the same way:
   no real manifest nests that deep, and reading one could stop the inspection, so it is not read,
   listed as "nested more than 32 levels deep, too deep to read safely" before the start and under
   Coverage, and still searched for secrets. A lockfile (`Cargo.lock`, `poetry.lock`, `uv.lock`)
   or a `Pipfile` nested that deep is listed with the same reason, because the dependency checks
   that read it cannot read it either; a `Pipfile` is then not listed as a file whose declared
   versions are checked. A `Pipfile` or `pyproject.toml` too deep to read beside a Python
   lockfile cannot show that Django is not a direct dependency, so the Django version in the
   lockfile beside it is still checked. Add the file to Excluded by agreement if you want it
   left alone completely; it is then never opened. Searching holds for a file up to 20 MB, and for 200 MB of such files in all in one run (the secret search budget): files are searched in path order, and a file that does not fit in what is left of the budget is checked by name only, with its own warning before the start. Coverage
   counts these files in one sentence ("4 files were
   not read for the inspection: ...") and then says how many of them were still searched for
   secrets ("2 of these files were still searched for secrets."). Only the file name is checked
   for a file over 20 MB, a file beyond the 20,000-file limit and a file that is not UTF-8 text,
   and Coverage says so: "2 files were not searched for secrets: 1 over 20 MB, 1 past the 200 MB
   search budget for one run". A file excluded by agreement is never opened, so it is named there too ("3 excluded by
   agreement"). A hand-written file of a type the inspection does not read yet (Razor views,
   project and solution files, GraphQL and Protobuf schemas, some scripts and templates) is never silent either: it is not read, billed or
   searched for secrets, and `camerata count`, the start warning and Coverage list it as "this file type is not
   inspected yet" ("not billed" in Coverage). `camerata count` tallies them by type ("300 .cshtml, 12 .csproj")
   beside the first 10 paths. A project file or `Gemfile` is still opened for its declared runtime and package
   versions, so it is listed as "this file type is not inspected yet; only its declared runtime and package versions
   are checked", never plainly not read. The report's method text says the same in one sentence. `camerata count
   --json` also carries `unclassified_types`, for the operator only: files of types nothing reads or lists. Smart
   contract code (`.sol`, `.vy`, `.move` and `.cairo`) is not read, billed or searched for secrets and is listed as
   "Smart contract code (outside this inspection)": checking contracts is not part of this inspection. Images,
   fonts, audio and video, archives, office documents and binary data files (a `.png`, a `.woff2`, a `.zip`, a
   `.pdf`, a `.sqlite`) are not code: they are not read, billed or searched for secrets and are listed under their
   own group, one line per type with its count, "Images, fonts and other binary files (not code) (.png, 2 files)".
   Compiled code and packaged builds (`.exe`, `.dll`, `.so`, `.dylib`, `.class`, `.pyc`, `.wasm`, `.bin`, `.jar`,
   `.war` and `.ear`) are code, so they are not in that group: they are their own group, one line per type with
   its count, "Compiled code and packaged builds (not source code) (.dll, 2 files)", not read, billed or searched
   for secrets. Text files with no extension named LICENSE, LICENCE, COPYING, NOTICE, AUTHORS, CONTRIBUTORS,
   CHANGELOG or README (any case) count as docs: they are read and billed like a `README.md`. Any other file with
   no extension (a script named `run`) keeps its treatment.
   Every other file of a type nothing reads or lists (a `.zzz` file) is listed too, never dropped: as "File type not
   recognized (.zzz, 2 files)" under Not read in Coverage, and in `camerata count` and the start warning. An `.svg`
   is text that can carry script, so it stays under File type not recognized. In the desktop's pre-start check each
   group is a row (one per type for binary files, compiled builds and types not recognized) that expands to its
   file paths when you click it; the rows are information only and Start stays on. In the PDF's list of files not
   read, the types not recognized come after every other file not read, then compiled builds, then binary files
   last. The workbook lists every path. Coverage says what each class of file gets. A file that declares itself generated in a header is
   "generated: searched for secrets and by the linters, not billed" (the linters run over the folder
   as they do over any file); a generated file the secret checks could not open is "generated: not
   billed, not searched for secrets, run through the linters". Build output, vendored code and
   lockfiles are not in the count of files not read: Coverage gives them their own sentence ("Build output, vendored
   code and lockfiles are not read for the inspection, billed or counted, and their contents were searched for
   secrets by pattern checks, with no model call: 1 generated file (by name or folder), 2 files of vendored code or
   installed dependencies and 1 lockfile."), then the limits above.
   A pattern that removed nothing is not a file: Coverage counts it in its own
   sentence ("1 pattern is excluded by agreement; nothing here is read by default.").

   **Camerata installs every scan tool itself, before the inspection spends anything.** Camerata is
   self-contained: every scan tool and every runtime a tool needs is downloaded on first use into
   Camerata's own tooling folder, at a pinned version, and checked against a SHA-256 pinned in
   Camerata before it is unpacked. Nothing comes from your `PATH` or a global install (no Homebrew
   `ruff` or `typst`, no system `python3`, no `node` of your own), and nothing is installed onto them.
   Tools you installed yourself are left exactly as they are.

   - **The folder:** `~/Library/Application Support/camerata/tooling/` on macOS
     (`~/.local/share/camerata/tooling/` on Linux). Each download lives under `pinned/<tool>-<version>/`;
     the eslint packages live under `eslint/`. Deleting the folder is safe: the next inspection installs
     again.
   - **The pinned versions and where they come from** (each project's official release location only):

     | Tool | Version | Runs on | Downloaded from |
     |---|---|---|---|
     | ruff | 0.17.5 | itself | github.com/astral-sh/ruff releases |
     | eslint (with its plugins) | 9.39.5 | Node.js v24.22.3 | nodejs.org/dist, then the npm registry from Camerata's lockfile |
     | semgrep | 1.185.0 | CPython 3.12.16 (python-build-standalone 20261110) | python-build-standalone releases on GitHub, then PyPI by hash |
     | osv-scanner | v1.9.2 | itself | github.com/google/osv-scanner releases |
     | typst (renders the PDF report) | 0.15.0 | itself | github.com/typst/typst releases |

     Builds are pinned for Apple silicon Macs (macOS arm64), the only Mac Camerata supports. **Intel Macs
     are not supported:** an inspection or a plan on one is refused before any model call with one line,
     "Intel Macs are not supported: Camerata runs on Apple silicon Macs." Linux builds are pinned too,
     because Camerata's tests and CI run on Linux.
   - **When:** the moment an inspection is started. Camerata works out the tool set from the stacks it
     detects and the rules it selected (a Python repo needs ruff; a JavaScript or TypeScript repo needs
     eslint; every inspection needs typst for its PDF). It prints the list and installs what is missing;
     only then does it make its first model call. A PDF exported later (from the app) uses the same
     pinned typst, installed on first use if it is not there yet. The first inspection on a new machine downloads about 200 MB; later ones reuse the folder.
   - **The list** (`camerata inspect --plan-only` and the pre-flight both show it under `== TOOLS ==`):
     each tool with its version and state: `ready`, `will be installed` or `cannot be provisioned`, plus
     the folder. `--plan-only` only reads the folder; it never downloads or installs.
   - **Refusals:** a client inspection is refused before any model call when a tool it needs cannot be
     provisioned on this machine. Any inspection is refused when a download fails or a checksum does not
     match ("this client inspection did not start: ruff 0.17.5 could not be provisioned: ... Nothing was
     sent to a model."). Fix the network and start again.
   - **During a run:** if a tool has to be installed again mid-run (the folder was deleted) and that
     fails, the inspection stops. It is never reported as a coverage note. When the app still shows
     what the stopped run found, every rule of a tool that did not run reads as not run, never as
     checked and clean.
   - **A damaged install is not run.** A tool is used only while every file of its install still
     matches what was installed, the files it runs included. A changed or damaged file refuses the
     tool, as the next bullet says; Camerata does not download it again by itself. A download or
     archive that is cut short is refused with the tool's name, and nothing is installed.
   - **A changed install is not run.** Each install also records every other entry in its folder
     (the CPython standard library, semgrep's environment, the eslint packages, everything): each
     folder and file with its permission bits, and each file with the SHA-256 of its contents. An
     install with a file Camerata cannot read gets no record and is not used. The whole folder is
     checked again when an inspection starts and before each use. A file or folder that is missing,
     added or changed since the install (contents or permission bits) means the tool is not run, with
     one sentence naming the tool and the first such file, for example "python was not run because
     pinned/python-3.12.16+20261110/python/lib/python3.12/os.py was changed after Camerata installed
     it." The sentence names the file, never what is in it.
     - **When the inspection starts,** a changed install refuses it, client or internal, with that
       sentence, before any model call and before any tool is started.
     - **During a run** (the folder changed after the inspection started), the tool's part is a
       failed part: its rules read **Not assessed** with the sentence as the reason, the client
       export stays locked and a resume runs the tool again. The dependency audit and the PDF say
       the same when it is osv-scanner or typst.
     - **To clear it,** look at the named file, then click **Reinstall** with the tool's name (for
       example **Reinstall ruff**). The button sits beside the sentence wherever it shows: on the
       banner of the inspection that did not start, under the list of failed parts, under the
       coverage notes (the dependency audit's osv-scanner among them) and under a refused PDF
       export. The second way is the command `camerata tools reinstall <tool>` (for example
       `camerata tools reinstall ruff`). Both move the tool's folder aside, never deleting it, to
       `changed/<tool>-<UTC time>` in the tooling folder, then install the pinned version again with
       the same checks and a new record. They say "ruff was installed again. The changed copy is kept
       at changed/ruff-20261212T101500Z; you may delete it." A second reinstall keeps both changed
       copies. Then start the inspection again, or click **Run what remains**, which runs the tools
       part again.
     - **Offline** (`CAMERATA_OFFLINE=1`) the button and the command refuse with the offline sentence
       ("ruff is not installed in ... and Camerata is offline (CAMERATA_OFFLINE=1), so nothing was
       downloaded.") and change nothing.
     - **Nothing else reinstalls a tool:** the record is rebuilt only by the button, the command or
       deleting the tool's folder under `pinned/` (or `eslint/`) by hand, after which the next
       inspection installs it. Camerata does not install over a changed folder by itself. Reinstall
       while no inspection is running: a run that is using the tool at that moment has its tools part
       fail, and **Run what remains** runs it again.
     - **On a Mac** the usual cause of "was added to its install" is a `.DS_Store` file, which Finder
       writes into a folder someone opened. Reinstall the tool as above.
     - **What it catches:** damage and a file written into the folder by another program or by an
       older Camerata build. It also catches any change by something that does not also rewrite the
       record.
       **What it does not catch:** the record sits in the same folder with the same owner, so a
       program running as your user can change a tool file and rewrite the record to match; and a
       change made after the check (between the check and the tool's start, or while the tool runs)
       is seen only at the next use.
     - An install made by an earlier Camerata, before this check, has no record and is installed once
       more on its next use (offline, that is a refusal until the machine can download). The check
       reads every file of the tool, about 600 MB for semgrep with its CPython; within one run each
       file is read once.
   - **Two runs at once:** a run that needs a tool another Camerata run is installing prints "Waiting for
     another Camerata run to finish installing ruff." (with that tool's name) and waits up to 30 minutes.
   - **Licences:** [`docs/THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) lists every tool, runtime and
     package Camerata downloads, with its version, licence and source.
   - **Another folder, or no downloads at all:** `CAMERATA_TOOLING_DIR=<folder>` puts the tooling folder
     somewhere else. `CAMERATA_OFFLINE=1` makes Camerata download nothing: a tool that is not already in the
     folder is a refusal ("ruff is not installed in ... and Camerata is offline (CAMERATA_OFFLINE=1), so
     nothing was downloaded"). Every Camerata test runs this way; no test downloads anything.
   - **Isolated installs:** eslint installs with `npm ci --ignore-scripts` from the lockfile built into
     Camerata, with npm's own config files and cache in the tooling folder (your `~/.npmrc` and
     `npm_config_*` variables are ignored). semgrep installs with pip reading no configuration file and none
     of your `PIP_*` variables. Every download is HTTPS only and capped at 256 MB.
   - Two programs are the machine's own, and the list shows each as "not provisioned": `cargo clippy`
     builds the repository with this machine's own Rust toolchain, and in a client inspection it only
     runs with **Run client tooling**; `claude` is this machine's own Claude Code install and sign-in,
     which an AI review through Claude Code starts (a run with an API key does not start it).
   - **A clean machine is enough.** CI runs an inspection, PDF included, inside a bare Ubuntu image that
     has no `python3`, `node`, `git`, `typst` or `ruff` (the "Clean container inspection" job).
   - **First run on a clean Mac (for the owner):** `cargo test -p camerata-server --lib
     real_first_run_provision -- --ignored --nocapture` downloads every tool for real into a temporary
     folder, checks every checksum (typst included) and runs each tool once. It needs the network;
     nothing else runs it.

   **Git is not installed by Camerata, and an inspection does not need it.** Camerata never downloads
   git. An inspection of a folder that is a git repository (the commit, branch and uncommitted
   changes recorded in the report, the list of committed files, the dependency files checked for
   known vulnerabilities and how many commits touched a file with a secret in it), "Rescan changes"
   (the list of files changed since the inspected commit), re-fetching a repository from GitHub
   (the clone, the check of the remote's default branch, the fetch of one commit and checking that
   commit out) and the clean-up of old build folders all run inside Camerata itself. The one step
   that still needs the git installed on this computer is copying a repository from a folder on
   this computer instead of from GitHub. When a step needs git and it is not installed, Camerata
   stops before any model call with one line:

   > This needs git, which is not installed on this computer. Camerata uses git only for copying a
   > repository from a folder on this computer. Install git and start it again. Nothing was sent to a
   > model.

   Every inspection runs the same check when it starts, in the app and on the command line, and
   `camerata inspect --plan-only` refuses with the same line. An inspection of a folder needs nothing
   from git, so none is refused for it.

   When the folder is a git repository that Camerata cannot read (a damaged index, for example),
   the report says so under Coverage ("git read"), naming what could not be read: it never shows
   an empty answer as if the folder had no history. A folder whose uncommitted changes cannot be
   read is shown as having them. A copy cloned with a depth limit holds only part of its history,
   and a finding's history line says so. If "Rescan changes" cannot list the changed files of a
   repository (it has a submodule, or a new folder holds its own repository, for example), it
   rescans that repository in full and says so; it never rescans only part of it. A repository
   with a submodule is always rescanned in full: its own settings can hide a change inside the
   submodule. A file the clone marks "assume unchanged" or "skip worktree" (`git update-index`) is
   hidden from git's own change list, so "Rescan changes" counts every such file as changed and reads
   it again, whether or not it was edited: an edit to it is never missed. The cost is that each such file is reviewed on every rescan, and a clone with any such file never answers "Nothing changed". A clone whose index holds a
   sparse folder (a sparse checkout with a sparse index) is rescanned in full and says so.
   "Rescan changes" also reads a file again that did not change when a check's finding there took in
   another one, which may be the AI review's, and the earlier inspection did not save that one. Then
   the finding keeps the severity and the words of the AI review. The notes of the run say how many
   files that is. An inspection saves such findings now, so this only happens after an older one.
   A finding of a file that did not change keeps its text, and its severity is settled again by
   today's rules without asking the AI.

   The code view of a finding at the inspected commit, the references to a symbol beside a
   finding and the check that a resumed run is on the same tree need no git either. A run saved
   by an earlier version of Camerata did not record which folder its repository path led to. It
   is read only while that path has no symbolic link in it; when the path goes through a link
   today, it is refused, naming the path (start a new run). On a path with no link, a run saved
   on a clean tree still resumes, and one saved while the tree had uncommitted changes is refused
   with a message saying so (start it again instead). A run saved by a development build that
   recorded untracked files by name only resumes when the tree has no untracked file; with one it
   is refused, because whether it was edited cannot be told. An earlier version never recorded
   the files in a submodule, so a run it saved of a repository with a submodule is refused, even
   when nothing changed: a new inspection is needed. The same holds for a repository with files
   marked "assume-unchanged" or "skip-worktree" (git's own switches for files it should not look
   at, which a sparse checkout also sets): git never reports an edit to one, so Camerata reads
   each by its content when it checks the tree, and a run saved by an earlier version, which did
   not, is refused while the repository has any, with their count (start a new run). A resume is
   refused when such a file was edited, deleted or added since the run, as it is for any other
   file. A repository cut down with a "sparse index" (`git sparse-checkout init --sparse-index`)
   cannot be read by Camerata's tree check, so a run on it is never resumed: start a new run. The same rules apply to a rerun
   (`--rerun-deterministic`), a recheck (`--recheck-saved`) and the app's **Run what remains**,
   including its preview.

   Other parts of the app still use the git on this computer when it is there: deleting a
   repository's source from disk and the connected repository's branches, commits and pushes.
   Without git, deleting a source is refused and nothing is removed.

   Pick the **model** and the **scan mode** (the select's exact options are in §3c; Camerata
   auto-selects a recommended one by the codebase's size):
   - **Parallel**: runs rule-batches concurrently; fastest. Wall-clock is the slowest
     batch, not the sum of every call.
   - **Sequential (slower, gentlest)**: one chunk at a time, all rules together; slower but gentlest
     on rate limits (a fallback when Parallel hits throttling).
   - **Background job (walk away)**: the Parallel scan, but it runs server-side and detached: the operator gets
     a progress view and can walk away while findings stream in. Best for huge / multi-repo scans
     where a foreground scan would tie up the page. (Parallel and Sequential run in the foreground and
     block until they finish; Background job is the same work, just detached.)
   - **Batch (50% off, async, API key required)**: submits all passes as a single **Anthropic
     Message Batch**, for a flat **50% discount on all scan tokens**. Requires this project's backend
     to be set to **API** with an Anthropic API key configured; results arrive asynchronously
     (seconds to minutes, up to 24h on very large scans). Best when latency is acceptable in
     exchange for cost.

   **Release note: Batch is now the default on the API backend.** When the operator does not pick a mode, a scan
   on the API backend runs as a Message Batch (half price); on the CLI (subscription) backend it still
   runs in real time and says so once. Choose Parallel or Sequential, or pass `--realtime`, to force
   real time. A scan started as a plain foreground request (no background job) always runs in real
   time and says so in its notes, because a batch can run for hours and a foreground request has
   nowhere to record the batch id; start it as a background job to use batches. If the results of an
   accepted batch cannot be retrieved, the affected passes are reported as failed with the batch id,
   and the batch is never submitted a second time. The `batch_default=off` efficiency switch restores
   the previous behavior (real time unless Batch is chosen). **A scan mode Camerata does not
   recognize is now an error** (naming the valid choices) instead of silently running the default
   mode; check any script or saved setting that passes a mode other than `parallel`, `sequential`,
   `batch` or `auto`.

   **What the five finding kinds mean.** Every row carries a `kind`, and it tells the operator what sort of
   statement the row is making. This replaced a binary model in which a row was a violation or it was
   not, and the change matters because three of the five kinds say nothing is wrong:

   | Kind | What it is telling the operator | Where it lands in the Excel workbook |
   |---|---|---|
   | **Defect** | An objective fault at this place. Act on it. | All problems |
   | **Deviation** (the workbook says a departure) | A consistency violation against the convention the codebase itself predominantly follows: "2 of 47 assessed endpoints do not use URI versioning". The numerator, the denominator (when it could be counted honestly) and the convention's own name come as separate fields, not prose to read. | All problems (per place) and Departures (one row per rule) |
   | **Convention observed** | The codebase follows this convention and nothing departs from it. When some of the places checked follow another accepted way, such as the rule's own default, the row says how many. This is not filler: it is the decision set the inspection derived from the code, and it is what governance will later enforce. | Your conventions |
   | **No convention** | No convention has been adopted here; the codebase is inconsistent with no clear majority. Exactly one row per rule, never one per place. | Your conventions |
   | **Not assessed** | The rule was armed but could not be evaluated: a tool failed, no files matched, the model declined or a file the rule needed could not be read (for example it took longer to read than the **Batch highlight budget per file**, and the row names that budget and its value). An honesty row, deliberately distinguishable from "we checked and it was clean". | Not checked, as a rule that could not be completed |

   A deterministic rule that reads code tokens reads each file within the project's **Batch
   highlight budget per file** (Settings, This project, Limits; 5 seconds by default), not the
   code viewer's quarter second. A file that takes longer is never skipped silently: it is one
   **Not assessed** row at line 1 whose reason names the budget, for example "it took longer to
   read than the Batch highlight budget per file (5 seconds) allows". The inspection's record
   keeps the budget it ran with, so that row can be checked against it. The write-time gate keeps
   the viewer's 250 ms, since it runs inside an agent's turn.

   Some rules only describe a choice between equally good ways. Code that uses any one of those ways
   consistently is never a problem. If the AI reviewer still calls an accepted way wrong, the engine
   throws that row out and keeps it with the reason "its rule describes a choice, and the place uses
   one of the ways the rule accepts", so you can put it back. What is still reported: a mix of the
   ways, a way that is always wrong and a departure from the way your project chose.

   A row whose producer never assigned a kind shows as **Unclassified**, and the Start here
   sheet shows that count only when it is non-zero. It is never silently rendered
   as a defect: an unclassified row is a gap in Camerata, and it has to be visible as one.

   A **deviation caps at medium severity by default**, because the cost of inconsistency is paid on
   future features rather than on existing code. Individual rules can author a higher ceiling where
   the inconsistency genuinely compounds (layering boundaries, error-contract shape, auth patterns).

   **Calibration has no "thorough" option any more.** An older version had an opt-in "Thorough
   calibration" checkbox (a multi-vote consensus). It was retired: calibration runs one pass per site
   whatever the request says, and the scan screen has no such checkbox. The only repeat-the-audit
   option left is `--consensus` on the command line (§11a). Calibration never drops findings; it
   only re-ranks and flags, and the per-run **Calibration model** select (a stronger model) is the
   lever for more careful severities.

   **Calibration is not the last word on severity.** A rule can declare, in the corpus, a minimum
   severity (a floor) and a maximum severity (a ceiling); both are applied when the report is
   exported, after the model and after calibration. So a rule whose author wrote "always critical"
   cannot be talked down, and a rule whose author wrote "high, not an automatic critical" cannot be
   inflated past high no matter what any model proposes. The floor only ever applies to a row that is
   accusing the operator of something (a defect or a deviation) and only when the row has a real file and
   line; the ceiling always gets the last word. See `docs/TECHNICAL.md` section 6a for the exact
   resolution order and `docs/RULES_REFERENCE.md` for the fields themselves.
   Findings land in the one table of the results, under **Queue** (§3a). The buttons **Unresolved**,
   **Confirmed**, **Ignored**, **Tech debt** and **False positive** over it show the rows of one
   status, each with its number. Decide a row with **Confirm**, **Ignore** (with a reason), **Tech
   debt** or **False positive** (with a reason), and change your mind at any time. Tech debt is for
   later unless you press **Resolve now**. When the findings are decided, press **Process**: ignores
   become baseline waivers, and **every tech-debt item is filed as a GitHub issue** (the story). Resolve-now issues
   are titled for pickup by the dev engine (the actual dev work is Pillar 2; onboarding only *writes
   the story*). There is no separate "fix the findings" button; fixing a finding is just its
   resolve-now story flowing into the dev layer. Triage/Process is **not required** to finish
   onboarding. The **Process** button reads **Process ignored + tech-debt buckets** ("Processing..."
   while it works); the screen advises it for when nothing is Unresolved. **Export CSV** (over
   the table) writes the rows shown as a CSV file (§3a).

   **The review stage: one table, the group reviewer and the escalation line.** The inspection page
   has one table with a row of buttons over it: **Queue**, **Conventions**, **No convention**, **Not
   assessed**, **Rule options** and, for a project of several repositories, **Patterns across
   services**. Every finding to decide is under **Queue**. Escalations and Engine Check are filters
   of that table and the settings open from the gear or with `S`. See §3a.

   - **The group reviewer (stage 2).** After the per-place review (stage 1, the calibration model),
     the group reviewer reads each rule's problems together. One structured call per rule (more for a rule with over 150 members) writes the
     summary the operator reads at that node, sorts the members into rule groups by shared cause,
     marks the places that do not belong with the rest (outliers, each with one reason from a closed
     list) and picks the places the architect should read in person, each with one reason from a
     closed list. It never removes a place, never overwrites stage 1's answer (a disagreement is
     stored beside it) and never writes a count: the numbers come from the tree. The review screens call a place a "site". Its model is
     Claude Opus 5.5 by default, changed only by `--group-review-model` or the project's review
     settings. In a client engagement it must be an Anthropic API model like every other stage.
   - **The groups.** The operator works through areas, rules and rule groups. A node is either
     an escalation node (it holds a security-class place or a critical or high one, so the operator expects
     to open it) or a bulk node (routine places that can be decided as a batch). Decisions and
     edits are stored under a site key, so on a rerun a decision on an unchanged place is kept, a
     moved place shows its old decision beside it as stale rather than applying it silently, and a
     place that is gone keeps its decision for history.
   - **Escalated.** The escalation line marks the places that most need a person's eyes. A
     budget decides how many reach the queue: by default 1 place per 1,000 counted lines of code
     with a floor of 20 (`--escalation-rate`, or the **Escalation formula** in the settings).
     A major place (rated critical or high) whose reason is a severe kind (unauthenticated reach, a
     secret exposed, data loss, cross-tenant access, authorization bypass or injection) goes past the
     budget. A place with unverified evidence always goes past it, because the release
     gate refuses that row without a decision. Places below the line are listed by the **Below the
     line** filter and are checked like any other problem. Once a queue row is decided, its **Needed**
     box records whether the reviewer needed to see that place; it is available only for rows above
     the line, and the workbook marks escalated places "Reviewed in person".
   - **Engine Check.** An internal sample of rows for the operator's own quality control: one
     Yes or No question per card, and a No opens the correction in place. It is never in a client
     file. It has three kinds of card (kept rows, rows the engine threw out and a **second look** at
     rows the operator ruled out while the engine had flagged them Possible false positive). §3a.
   - **Settings.** The finder (agent or engine), every stage model (scan, calibration, group review,
     fix, finder model, rule fit, duplicate check, clone judge, chat), the escalation formula with its live budget,
     the list of reasons that may exceed the budget and the sample size per run. §3a and §3b.

   Every review screen, marker, flag, key and message is described in §3a. The finder is §3b and a
   paid run, step by step, is §3c.

   **Code viewer.** To read the code a finding is about without leaving the app, press **O** while
   the detail pane has focus, or click **Code** or the `path:line` tag in the pane or **Open in
   viewer** at the top of the full-detail modal's code section. The whole file opens over the Queue,
   as it was at the commit that was inspected, scrolled so the finding's line sits in the upper third.
   The table and the pane stay where they were underneath. Closing (Esc, the close button or a click
   outside) puts focus back on the pane, on the finding the operator last viewed.

   - **What the operator sees.** A header with `owner/repo @ commit`, the path, `line L of N` and `finding K of M
     in this file`. Line numbers on the left. The finding's enclosing function or statement has a soft
     band, and its line is highlighted with a left edge in the severity colour. Other findings in the
     same file have a dot in the gutter (and on a thin strip at the right edge, which shows the whole
     file): a solid dot is an open finding, a hollow dot is one the operator has already decided and a number
     shows when several findings cite the same line. Click a solid dot to go to that finding. A line
     over 2,000 characters is cut with `... (N more chars)`. Everything shown has been through the
     secret redactor.
   - **Which version of the code.** If the commit that was inspected is not in this clone, or the
     inspection recorded no commit, the viewer shows the working tree and an amber banner says so. If
     the repo's source was deleted from this machine it shows `Source deleted on <date>, re-fetch to
     view` and no code. A file too large to view (over 4 MB) offers **Show the enclosing block**
     instead, which opens the full-detail modal. A missing or binary file gives its reason. Files
     between 1 MB and 4 MB are loaded 800 lines at a time and the next page loads as the operator scrolls.
   - **Deciding without leaving the code.** `C`, `T`, `I` and `F` do exactly what they do in the pane:
     `C` and `T` apply at once with the five-second Undo (shown at the bottom of the viewer), and `I`
     and `F` ask for a reason first (Enter commits, Esc cancels and a blank reason is refused). After
     a decision the viewer moves to the next undecided finding in the same file, and when the file is
     finished to the next row of the Queue.
   - **One cursor.** The viewer does not keep its own current finding. Moving in the viewer moves the
     Queue's cursor, so the pane underneath always describes the finding the viewer is on. Findings
     that are not rows of the table on screen (already decided, or hidden by a filter) are skipped
     by `]` and `[`, and their dots do nothing when clicked.

   | Key | What it does |
   |---|---|
   | `Esc` | Close the key list, else the viewer (an open prompt closes first) |
   | `C` `T` | Confirm, tech debt (applied at once, 5 second undo) |
   | `I` `F` | Ignore, false positive (asks for a reason) |
   | `Down` `Up` `J` `K` | Next or previous row in the Queue |
   | `]` `[` | Next or previous finding in this file (no wrap; the status line says when the operator reaches the end) |
   | `}` `{` | Next or previous file in this rule's group, on its first undecided finding |
   | `.` | Back to the line of this finding |
   | `G` | Go to a line (Enter jumps, Esc cancels) |
   | `/` | Search this file (the field opens; Enter next match, Shift+Enter previous, Esc closes the field) |
   | `S` | Where else is this symbol used (the symbol prompt opens pre-filled; Enter runs the search) |
   | `Y` | Copy a permalink to the line on screen |
   | `Space` | Pin or unpin the finding popover |
   | `H` | Open the Rule Hub for this rule; closing it returns here |
   | `Backspace` `Alt+Left` | Back to where the operator was before the last go-to-line or reference jump |
   | `PgUp` `PgDn` `Home` `End` | Scroll; the cursor stays |
   | `?` | Show or hide this list |

   Keys that hold Ctrl, Alt or Cmd are left alone (except `Alt+Left`), so copying code with Cmd-C
   works. While a reason prompt, the go-to-line field, the search field or the symbol prompt is
   open, every key is text. While the references list has the keyboard, only `Up` `Down` `J` `K`
   (move), `Enter` (open) and `Esc` (back to the code) do anything. While the Rule Hub is open
   above the viewer, `Esc` closes it (also after the operator clicks inside it) and every other key does
   nothing.

   - **The popover.** Rest the pointer on the finding's line, or on any gutter dot, for a quarter of
     a second and a card shows at most eight lines: the rule id (click to open the Rule Hub), the
     kind and authority badges, the headline (the first sentence of the detail for a defect, the
     deviation claim for a deviation), the rule directive cut at 160 characters, severity,
     confidence and effort, the needs-review reason in bold, the current disposition, the other
     findings in this file (click one to go to it), and the other rules violated at the same
     place. It never shows the fix. `Space` pins it so it stays while the operator scrolls.
   - **Search.** `/` opens a find field. Matches are highlighted as the operator types (plain text, ignoring
     case), the current match is stronger and the field shows `3 of 12`. Enter steps to the next
     match and Shift+Enter to the previous one; stepping past either end wraps and the count says
     `(wrapped)`. `Esc` closes the field and leaves the highlights until the operator's next move (a
     navigation key, go-to-line or opening a reference). In a file longer than 1 MB only the
     loaded 800 lines are searched, and the count says which lines.
   - **References.** `S` opens a prompt pre-filled with the symbol the rule captured, else the
     longest identifier on the finding's line. Enter lists every whole-word use of it at the
     inspected commit, at most 200 (the heading says when there are more), skipping vendored and
     generated paths (and any folder in `CAMERATA_SCAN_EXCLUDE_DIRS`, and any file the project's
     Excluded by agreement names, as in the scan), with every
     line redacted; a line of key material is shown as `[redacted]` but keeps its `path:line`.
     `Up` `Down` choose (the list scrolls to keep the choice on screen), `Enter` opens the hit and
     `Esc` goes back to the code. If the search could not run, or took too long or the server was
     busy with other code reads, the heading says `Could not search for <symbol>` and why; it never
     says there are no references when nothing was searched. A hit is a place in the code, not a finding: opening one in another file
     shows that file with a `reference` tag, never moves the Queue's cursor and the decision keys
     do nothing until the operator presses `Backspace` to come back to the finding. Without a recorded commit
     (or when it is not in this clone) the search runs on the working tree and an amber line says so.
   - **Permalink.** `Y` copies `owner/repo@abc1234:path:line` and, when the repo's origin is GitHub, a
     second line with the `https://github.com/.../blob/<commit>/<path>#L<line>` URL. A toast
     confirms. The link names a place; it contains no code. When the code on screen is the working
     tree (the amber banner), there is no commit to link to and `Y` says so instead of copying.

   **Framework references.** Under **Recommended fix**, the detail pane and the Rule Hub show the same Framework references block as the review tree's site
   detail (see "The site detail" in section 3a): the items the finding (in the Rule Hub, the rule)
   relates to and the disclaimer once, read from the rules the inspection ran with. An unmapped
   finding or rule shows no block. When the references cannot be read, including when the rules
   the inspection ran with cannot be used (not kept, not verifying, holding no rules or short of
   rules that did not load), the pane says so in one sentence ("The framework references of this
   inspection could not be read." and the reason) rather than showing nothing, so on these
   screens a missing block always means an unmapped finding.

   **Code under the evidence.** In the detail pane, the stored snippet under **Evidence** shows at
   once. When the cursor has rested on a finding for about a sixth of a second, the code around it
   fills in beneath the snippet: the finding's line and three lines either side, with the finding's
   line highlighted and the file's own line numbers. Moving quickly down the list asks for nothing
   until the operator stops. The lines come from the inspected commit and have been through the secret
   redactor. If anything is not as expected (the commit is not in this clone, the source was
   deleted, the file is missing or binary or too large or the line no longer matches the stored
   snippet) the pane shows exactly what it showed before and nothing is added. Context is never
   taken from the working tree. It is kept for the session, and a file the code viewer has already
   opened supplies it without asking again.

   **The group header.** The Queue is grouped by area, then rule, then rule group. Putting the cursor
   on a group shows its texts and its decisions in the detail pane (§3a, "The Queue's table").

   **Stacked group view ("same fix, many places").** When one rule has many findings and the
   question is the same for all of them (is this convention real, is this pattern a bug), read them
   together instead of one at a time. Press **B** while the detail pane has focus on a finding of a
   deviation or defect group, or click **Stack** in the pane. An overlay lists every row of that rule in the table
   the operator is in, as cards. Each card shows `path:line`, a dot in the severity colour, the finding's
   line with three lines of code either side (the finding's line highlighted), the row's status, and
   a checkbox. Undecided cards start checked; a card that is already decided shows its status and
   starts unchecked. All the code comes from the inspected commit in one request when the stack
   opens and has been through the secret redactor. A card whose code cannot be read at that commit
   (it is not in this clone, the file is gone, the line no longer matches the stored snippet)
   shows the stored line only, and a note under the header says how many cards are like that. If
   the server does not answer the request at all, the note says that instead (it says nothing about
   the code), and the page is asked again when the operator comes back to it or reopens the stack.

   | Key | What it does |
   |---|---|
   | `J` `K` (or `Down` `Up`) | Next or previous card; the list scrolls to keep it on screen |
   | `Space` | Check or uncheck the focused card |
   | `C` | Confirm the checked cards (applied at once) |
   | `T` | Save the checked cards as tech debt (applied at once) |
   | `F` `I` | False positive, ignore: ONE reason prompt for all the checked cards (Enter commits, Esc cancels, a blank reason is refused and the prompt stays open) |
   | `Enter` | Open the focused card in the code viewer; `Esc` there comes back to the stack on the same card |
   | `>` `<` | Next or previous page (see below) |
   | `Esc` | Close the stack and go back to where it was opened from (the detail pane, or the header's button), with the Queue's cursor on the card the operator was on |

   The buttons above the cards do the same as `C`, `T`, `I` and `F`. A decision acts on exactly
   the cards that are checked, and the Undo that appears at the bottom (five seconds, the same one
   the pane uses) names the count, for example `Confirmed 29 findings.`; one click puts all of them
   back, also in the Queue's table. The same Undo now follows every way of deciding a finding in the Queue:
   the **Confirm all N** on a rule's group header, all the toolbar buttons (**Confirm**, **Save as tech
   debt**, the **Move to ...** buttons and their reason prompts), as well as the pane's keys. A
   blank reason is refused in the same words everywhere. A group action in the Queue (the toolbar buttons, the group headers and the stacked view, a group of one included) leaves every finding the release gate says needs a decision of its own (a major or unsure finding, or one a rule raises to critical or high at export; a major problem is one rated critical or high), and the rows it leaves stay in the table and are not counted as reviewed. It reads the release gate first, and it decides nothing, saying why, in three cases: "The release gate has not been read, so this group decision cannot tell which findings need a decision of their own..." (the export panel has not loaded or its read failed; a failed read is made again when you press, so try once more in a moment), "Each of these findings needs a decision of its own..." (every finding in the group needs one) and the rules message ("The rules this inspection ran with could not be read..." with the reason, which for an inspection saved before rule snapshots names `camerata run snapshot-rules`, and "Nothing was recorded"). The pane's keys on the focused finding are not group actions and decide as asked. A group decision on the Tree lane is refused with the same message (HTTP 503, nothing recorded) when the rules the inspection ran with are not kept, do not read back as the rules the run recorded or hold no rule. **Move to Ignored** in the Tech debt
   table now asks for the reason Ignored requires. The cards the operator decided update in place and the stack stays open,
   so the operator can leave a few unchecked, confirm the rest and then deal with the exceptions one by
   one. A card the operator left unchecked stays Unresolved. If nothing is checked, a decision key says so
   instead of doing nothing. Decided rows leave the Queue's table, so **Enter** on a decided card
   cannot open the viewer and says so ("That finding has left the table. Undo its decision to bring
   it back."). Keys that hold Ctrl, Alt or Cmd are left alone. While the reason prompt is open every
   key is text and the buttons that act on cards (the four decisions, the page buttons, each card's
   **Code** button, the checkboxes) do nothing and are greyed out, so a stray click cannot change
   which cards the prompt's count and reason apply to; finish or cancel the prompt first. If the operator
   decides a card somewhere else while the stack is open (in the viewer, for example), it comes back
   decided and unchecked, whatever the operator had clicked on it before.

   A group of more than 200 rows is shown 200 cards at a time. A line under the header says which
   cards are on screen (`Showing cards 1 to 200 of 312`), `>` and `<` (or the **Next page** and
   **Previous page** buttons) turn the page, and the keys act on the cards of the page on screen
   only. Each page makes one request for its code.

   **A reason prompt belongs to its row.** When the operator presses `I` or `F` (or clicks Ignore or False
   positive) in the detail pane, the reason the operator types is for the row the prompt was opened on.
   Clicking another row of the table while the prompt is open does nothing but say so; commit or
   press Esc first, then pick the next row.

   **Previously on this shape (decision memory).** When the operator has already ignored or marked as a
   false positive another finding of the same rule whose offending line is the same code (spacing
   does not matter, an edit to the code does), the detail pane shows a quiet line under the tags,
   for example `Previously on this shape: Ignored, 'test fixture, not shipped' (3 rows)`, and the
   code viewer's hover card shows it on its disposition line. Pressing `I` or `F` (or clicking
   Ignore or False positive) then opens the reason prompt with that reason already typed in. It is
   only a starting point: nothing is decided until the operator has pressed the key **and** pressed Enter,
   the operator can edit the text first (what is stored is what is in the box when the operator presses Enter), and
   Esc throws it away. Nothing is ever applied from memory, and the line never appears for a shape
   the operator only confirmed or saved as tech debt, because those carry no reason to reuse. It only looks
   at decisions made in this review (it is not carried across inspections), and an undo removes the
   memory along with the decision. If the operator's earlier decisions on the shape disagree, the line says
   so instead of choosing quietly: it shows the most common one and adds `, and 2 other rows
   decided differently` (other reasons, a different disposition or Confirmed and Tech debt rows).
   The same words typed with different spacing or capitals count as one decision. A reason is only
   ever offered for the same disposition it was given for: if the operator had only ever ignored the shape,
   `F` starts with an empty box (an "accepted risk" reason is not an answer to "the tool was
   wrong"), though the line still shows the earlier decision. The same code in another repository
   of the same review counts as the same shape. In the stacked view and for the toolbar's Ignore and
   False positive buttons (and "False positive all N"), the prompt starts with a reason only when
   **every** checked or selected finding would be offered the same one; if one has no earlier
   decision, or two have different ones, the box starts empty. If the operator presses Undo while a reason box
   is open, the box closes (the undo moves the operator to the restored finding, and a reason typed for
   another one must not follow the operator there). The reason text is the operator's own words from this
   review and is shown as plain text.

   **Progress strip.** Above the table, one line says where the review stands, for example
   `Undecided 187 of 612 · Confirmed 310 · Ignored 71 · FP 29 · Tech debt 15` (FP is false
   positive). It counts the whole Queue, so it reads the same whichever table (Unresolved,
   Confirmed, Ignored, Tech debt, False positive) is open, and it changes the moment the operator decides
   something or undo it. The strip is plain text; it is not read out automatically after every
   decision, because a run of single-key decisions would have a screen reader repeating the whole
   line each time.

   **Review timer (internal).** Beside the counts, the strip shows `Review timer running` (or why
   it is paused) and a **Pause** / **Resume** button, which Tab reaches and which takes no key of
   its own, so the decision keys keep working (after the operator uses it the detail pane gets the keyboard
   back). The timer starts by itself when the operator opens a group or decides a finding. It pauses by itself
   after 3 minutes with no key or click, and while the Camerata window is not the focused window;
   the idle stretch before the pause is not counted. The next key or click after an idle pause
   resumes it; a pause the operator made themselves with the button stays until the operator presses **Resume**. While
   the code viewer or the stacked view is open it covers the strip, so each of them shows the same
   timer control (state and Pause / Resume) in its own header. Only keys, clicks and scrolling
   inside the Queue table, the detail pane, the viewer and the stacked view count as activity; keys
   and clicks elsewhere (the Conventions panel, say) neither add time nor resume an idle timer. The
   timer records how long the operator spent on each group and,
   for each finding the operator decides, that the local operator reviewed it and when. This is for the operator's own
   planning and pricing: it is saved in the operator's in-progress review, it is never in a report, a
   workbook, `json/inspection.json` or any other file a client receives and the **Review time** button
   beside the strip opens a plain stats view (hours per repo, per group type and per severity)
   with a **Save stats JSON** button. After 20 decisions the strip adds an estimate such as `about 3h 10m left`
   at the reviewer's pace (the median of the last 50 decisions' active time times the findings still undecided);
   before that it shows nothing rather than guess.

   **The timer of the one table.** The table feeds the timer, with
   these rules: the strip above it shows the same `Review timer ...` text and **Pause** / **Resume**
   button (Tab reaches it and it takes no key of its own; after it is used the tree gets the
   keyboard back). Putting the cursor on a group or a site row, or opening a group, starts it;
   keys and clicks in the table count as activity. Every decision is recorded: a single row, and each group decision (Confirm all, Ignore all,
   False positive all, Tech debt all, a ruling on a place) records each row it wrote, with the
   decision's time split across them. A merge or a ruling on a row the engine threw out, made in
   the site detail, is recorded too (putting a thrown-out row back into review is not a
   decision). Undo takes the rows back out of the record. There is one timer for the inspection:
   going to another button and back neither resets it nor counts anything twice. **Review time** in
   the strip opens the stats.

   **Order of the Queue.** The **Order** select above the table lays the rows out three ways: **Area
   first** (the default), **Flat** and **Critical first**. The order is saved with the operator's in-progress review, so it is still there after a
   restart. See §3a.

   **Command palette.** Press **Ctrl+K** (**Cmd+K** on a Mac) anywhere on the results screen
   (the operator does not have to click into the Queue first), or click **Commands** at the end of the
   toolbar, to open one list of the review actions. Type to filter
   it as the operator goes: every word the operator types must appear in a line, in any order and either case and the
   keys shown at the right (`C`, `Down`) are matched too. **Up** and **Down** move the highlight,
   **Enter** runs the highlighted line (clicking a line runs it too), and **Esc** closes the
   palette and puts the keyboard back where it was (in the table if it was nowhere useful,
   including when the operator opened it with the Commands button), so the decision keys work again without
   a click. Pressing **Ctrl+K** again closes it the same way. **Tab** and **Shift+Tab** stay in the
   palette. A letter typed in the palette's field is text; it is never read as `C` / `I` / `T` /
   `F`.

   The palette adds no action of its own. Each line runs exactly what its button or key runs. First
   come the lines for the row the table's cursor is on: the decisions (on a group they say "this
   group": Confirm offers a note, the others ask for a reason), the merge, **Next row** and **Previous row**, the code viewer,
   the stacked view, the Rule Hub and **Undo the last decision** while its bar is up. A line that
   would do nothing there is not listed. Then a line for each button over the table, the first
   escalated row that needs a decision, the review settings, the **Order** choices (the one the
   operator is in is not listed), **Export CSV of the rows shown**, the review timer (**Pause** or
   **Resume**), the review time and the walkthrough. The palette does not open over a half written
   reason or form, the code viewer, the stacked view or a dialog: a message says what to close. If
   the review changed while it was open (the cursor is on another row, the Undo ran out), the line
   does nothing and a message says so.

   **Scan-time deterministic preview.** For each **mechanical** rule the operator selected that maps to a tool
   Camerata can drive (clippy, ruff, eslint or semgrep), the deterministic scan **runs that tool
   itself** with a Camerata-supplied config and folds the results into triage as **preview
   findings**, even if the rule isn't wired into the repo yet. The operator selects it and sees
   findings. A preview is **indicative, not enforcement**: it uses Camerata's tool version (which
   may differ from what the repo eventually pins), and the CI story still has to wire the rule for
   the gate to block on it. Honest stance: a missing tool, an unparseable result or a linter
   Camerata doesn't drive end-to-end (golangci-lint, rubocop, Checkstyle, Roslyn, …) never reads as
   a false clean: a rule with no tool that the ledger shows as not run yields a note in the **Scan
   coverage** section, and one the ledger shows as run yields none. Every selected rule that
   applies to a repo and is inspectable reaches the AI review, including a mechanical rule that a
   tool here runs: the tool checks the rule and the AI review reads the same rule too. Only the
   tool's preview findings stay out of the AI review. A selected rule with no tool here is still
   handed to the AI review. It gets no note whenever the ledger shows the rule ran, whether the AI
   review, the secret floor, an architectural checker or another detector ran it. A rule no
   detector answers in this inspection keeps the note when the ledger does not show it ran, for
   example on a deterministic-only scan or when the AI review failed. **Architectural rules are
   never attempted in the preview**;
   they need a bespoke checker and are covered by the AI review instead.

   **Excluded from the preview by design:** **CodeQL** and the **paid cloud tiers** (`layer3_only`,
   too heavy a whole-program build to run locally) never preview; they are CI-story-only (step 6).
   No rule is excluded from the AI scan for being mechanical: every selected rule that applies to
   a repo and is inspectable is handed to the AI review.

   **Deterministic-scan progress.** A **"Deterministic scan" progress indicator** renders **above the
   AI agent-activity drawer**, with an overall done/total bar plus a row per check: not started yet, then running, then done with a
   findings count. Each row has a name and one sentence on what the check does: **Security floor**,
   **Camerata's own checks** (whole-project checks such as database access rules, unused code and
   imports across layers), **ESLint for JavaScript and TypeScript**, **Clippy for Rust**, **Ruff for
   Python**, **Semgrep code patterns**, **Rules without a tool** and **Known problems in packages**.
   The outside tools run first, before any AI work, and each row says how much its tool found as soon
   as it ends. The number of findings so far leaves the linters' findings out until the end, so a line
   that two checks report never counts twice. The security floor and Camerata's own checks follow, then the AI review of the same
   repository. So a tool that cannot be set up stops the inspection before any AI work is paid for.
   The AI review never sees what the tools found, and the finished report is the same as when they
   ran after it. **Stop** ends a running tool at once; **Run what remains** runs the tools again, so
   no finding is lost or counted twice. The progress line says "The
   local checks are running" until the parts of the AI review are known, then counts them ("1/3
   passes"). With the local checks switched off it says "The inspection has started" until then. A tool that ended without checking anything reads **not checked**, with the reason the
   run records beside it (the dependency audit found no lockfile to read or timed out, a preview
   tool failed or was skipped, selected rules have no tool here to check them), and never shows a
   findings count, so it cannot read as a clean zero. The count line names them too: `4/4 tools,
   1 not checked`. It's the primary progress view in deterministic-only mode, where the AI drawer is
   empty.

   **Run figures.** After a run, a **Run figures** panel under the agent activity drawer shows how
   the run went, for the operator only: lines and files read, the stages, the agent roles, the
   models and the batches (switch views with the buttons above the table), with the time summed over
   the first run and each resume. **Copy** copies every figure as plain text. A figure the run did
   not record reads "not recorded". **Coverage** counts a file only when every part of the AI review
   that was to look at it finished: when a part failed, never ran, gave an answer that could not be
   used or left a rule unanswered, its files are taken off and the line names the part ("66.7% (2 of
   3 files reviewed in full). Not finished: agent finder, part 2 of 3"). When it is not known which
   files were left out, or a whole repository could not be read, no share is given ("not complete.
   Not finished: repository read"). The panel holds counts and timings only, never code, paths or findings,
   and it is never part of the client package.

   **Stop button and stall warning during the inspection.** A **■ Stop inspection** button is always
   visible while the inspection is running; the operator does not have to wait for a stall to stop
   it. Clicking it ends the inspection in a **Cancelled** state, with **Run what remains** offered. If
   every step was done by then and nothing is missing, it ends as a finished inspection instead. When
   it could not be stopped, the reason is beside the button and the inspection goes on: press it again.
   When it had just ended as you pressed, its result is kept and shown. What a stopped inspection found
   never replaces an earlier finished inspection: the finished one stays the latest and the stopped one is
   in the list of inspections, where you can open it.

   **An inspection stays with its project.** You can open another project while an inspection runs. The
   Inspection screen then says which project is being inspected, how far it is, and has its own **Stop
   inspection**. The result is never shown or saved in the project you opened: open the first project
   again, and the running inspection or its result is there.

   **A project has one inspection at a time.** On a large repository it can take a while from the press of
   Start until the inspection shows. The screen then says "Camerata is starting the inspection…", and Start
   is off on every screen until the inspection ends. When another window started one, or a rescan runs, a
   start here is refused with "An inspection of this project is already running", and the screen shows that
   inspection with its **Stop inspection**. Another project can be inspected at the same time. The check of a
   unit's fixes (**Rescan changes for** a repository) counts as an inspection too and has its own **Stop
   inspection** in the unit. When the app's server does not answer a start for 10 minutes, the screen says
   so and names what to press again. For a first start that is **Inspect code against selected rules** and
   then **Start inspection**.

   **While Semgrep reads large files.** Semgrep shows its results only at the end, and large files can
   take it minutes. While it runs, the live view says "Semgrep is still reading large files. It shows its
   results at the end: nothing new for 3m" in place of the warning below. After 20 minutes without
   anything new the warning shows here as well. **■ Stop inspection** works throughout.

   **When an inspection makes no progress.** If the scan makes no progress for approximately 2 minutes, an
   amber warning that the scan has made no progress and may be stalled appears above the progress indicator. The warning
   is informational; the scan continues until the operator clicks Stop or it finishes normally.
   Progress is any model call that starts or comes back, a model writing its answer (each part of
   a reply counts as it streams in, on both backends, so one long answer never reads as a stall), a
   tool that starts or ends and a stage that moves on. With the agent finder each turn of a piece
   counts: on the API backend each turn is its own call, and on the command line backend a piece is
   one call whose turns are read as they print (checked every 15 seconds). On the API backend a
   wait the provider asked for is not a stall either: when the provider answers with a rate limit
   or an overload (also one it sends after it started answering), the scan waits as long as it is
   told (up to five minutes a wait), and in place of the warning the live view says "Waiting on
   the provider's rate limit, retrying in 3m" (or "Waiting out a provider overload, retrying in
   ..."), counting down to the moment the scan tries again. The line goes as soon as the scan
   tries again. A stage that sends its calls as a batch shows the same line while it waits out a
   rate limit. A call still waiting on the provider for its first word, a wait for a network that
   is down, a wait after the provider failed with a server error (also one it sends after it
   started answering) or a call that prints only keepalive messages is not progress, so the
   warning still comes up. On the command line backend `claude` waits out a rate limit itself and prints only
   keepalive messages meanwhile, so a rate limit wait over two minutes there still brings the
   warning up.

   **Rule alternatives: the audit recommends, the operator can disagree.** For every rule with more than one
   adopted alternative, the same AI pass that finds violations also decides which alternative best
   fits this codebase and evaluates the codebase against that one option (not against every option at
   once, since an alternative the codebase doesn't follow would otherwise look like violations
   everywhere). This is why a no-default rule no longer blocks the operator in step 3: the audit picks one for
   the operator.

   The rule alternatives are under the **Rule options** button. It shows one row per multi-option rule
   the inspection evaluated, including rules with zero violations (so the operator can still
   review and override them): the rule, what it is evaluated against, an **Evidence** column (the file:line the model's pick was
   grounded in, when it gave one), the badge, its violations, **Why?** and **Change**. The badge is **AI recommended**, **Your choice** (the operator has already
   overrode it), **Override, pending re-run** (staged but not yet re-run) or **Accepted** (the
   selection is saved to the ruleset). Pressing **Queue** goes back to the findings; what the operator
   staged stays staged.

   - **Why?** opens a modal with the model's reasoning for that recommendation (grounded in what it
     saw in the code). If the model returned an option id that wasn't real for that rule, the modal
     says so and names the fallback option shown instead, rather than hiding the problem.
   - **Change** is a dropdown of that rule's alternatives. Picking a different option does **not**
     re-run immediately: it **stages** an override (the badge switches to "Override, pending
     re-run"). Stage as many rules as the operator likes, from the popover or the view; they accumulate.
   - Once at least one override is staged, a sticky **"Re-run inspection for N changed rule(s)"** bar
     appears above the table, in both views. Pressing it fires **one** batched re-run covering
     exactly those rules, forced to the operator's chosen options (the same model, ledger and
     loading animation as the main audit, just scoped to the rules the operator changed). The
     Queue and the Rule options view update in place with the new findings and badges once it
     completes.
   - **Accept alternatives** (in the Rule options view) persists the current selection for every
     rule in the view (the AI's recommendation where the operator never overrode it, the operator's
     choice where the operator did) into the project's `chosen_option`, the same field step 3's
     alternative picker writes to. It's disabled while an override is staged but not yet re-run, so
     the operator cannot accept a selection whose findings haven't caught up with it yet. A rule
     that is not saved to the project yet is not marked accepted: its option is picked, and
     **Complete onboarding** saves both. A rule the inspection could recommend no option for keeps
     the option it has. When the option differs between repositories, or you picked another option
     than the recommended one, nothing is saved yet: choose one option in the question, then accept
     again. For a repository without a recommendation, the
     option you picked before the inspection counts, else the saved one.

5. **Add rules to repo(s)**: writes the governance files onto a `camerata/onboard-governance` branch
   in each repo's **local clone AND pushes that branch to origin; no pull request is opened.** Each
   repo's local clone is resolved from its recorded path (or, as a fallback, a workspace folder). The
   branch is Camerata-managed and regenerated each run (force-pushed), so re-applying is safe. Edit
   the working copy freely, then click **Open governance PR** (a separate, optional button) when ready.
   **Camerata never opens a PR automatically.** **Applying marks the repo onboarded.** On a client
   engagement this step pushes to the client's repository, so it is refused with nothing sent and
   nothing written until the approval step is built (see "Delivery to a client's repository").

   The files written on apply:

   | File | What it contains |
   |---|---|
   | `AGENTS.md` | Prose rules: the agent's in-context directives. |
   | `CONVENTIONS.md` | Structured, mechanical and architectural rules: conventions + CI conformance notes. |
   | `.camerata/rules.json` | Armed rule ids: the gate config read by Layer 1. |
   | `.camerata/baseline.json` | Accepted pre-existing debt (the full active-finding set at apply time). |
   | **`.camerata/checks.toml`** | **The SSOT check manifest** read by both Layer 2 (dev-loop runner) and Layer 4 (CI). Each applied CI-tier rule becomes one `[[check]]` entry; mechanical rules carry a concrete command, architectural rules carry a TODO placeholder for the team to fill in. This is the single file the operator edits to add, remove or change a custom gate check; one edit covers both the dev loop and CI. |
   | **`.github/workflows/camerata-gates.yml`** | **The generated CI workflow** (a real, runnable workflow file, not a placeholder). It is derived directly from `.camerata/checks.toml`, so it is always consistent with the manifest. It is written again each time the rules are emitted to the repository (**Emit rules locally** in the Rules view), so it follows the manifest. |

   **Apply scaffolds the CI layer; it does not turn CI enforcement on for the operator.** The two files above
   (the workflow and the `checks.toml` manifest) are *generated and committed to the branch*, and
   onboarding files wiring stories (step 6) for what's left. But the CI layer (Layer 4) is **not
   enforced automatically on apply**: mechanical rules still need their linter provisioned and their
   manifest command filled in where missing, and architectural rules carry only a commented TODO
   placeholder until the team writes the bespoke checker. The workflow runs on the CI only once the operator's
   team reviews it, provisions the linters and merges it. The *file* is generated; *enforcement* is
   opt-in and manually wired.

   The apply loop is now closed end-to-end: apply writes `.camerata/checks.toml` → Layer 2 reads it →
   Layer 4 is generated from it, all from the same file. See §14 for the full SSOT picture.

6. **Wire CI rules (two separate stories)**: the final step files **two GitHub-issue stories** per
   repo, one per CI enforcement tier:
   - **Create mechanical-rules CI story**: wire the selected **mechanical** rules into that repo's CI
     as enforced lint gates. Mechanical rules map to an existing off-the-shelf linter, so the
     implementation is straightforward: fill in a manifest entry for each rule and the operator is done.
   - **Create architectural-rules CI story**: wire the selected **architectural** rules into CI.
     Architectural rules need a **custom checker** (no off-the-shelf linter expresses them, e.g.
     "handlers never touch the DB directly") plus team design and scoping before implementing.

   Each story body is **self-sufficient**: it carries a full explanation of the `.camerata/checks.toml`
   single source of truth, the manifest schema with all fields and (for architectural rules) a
   step-by-step how-to with a worked example. A developer picking up either story has everything they
   need with no additional hand-holding. See §14 for the full SSOT picture.

   Both stories are filed separately so the mechanical track (easy, done in a single sprint) is never
   blocked on the architectural design phase.

   **CI-wiring covers both gate layers, not just CI.** Each story instructs wiring the check into
   `.camerata/checks.toml`, which the Layer-2 dev-loop runner AND the Layer-4 CI workflow both read.
   One entry serves both; there is no "wire it twice" step.

   **Optional CI security rules (opt-in, never auto-recommended).** Two CI/CD-domain rules can
   generate their own security-scan CI stories. They are **never pre-checked and never badged as
   recommended** during onboarding; the operator opts in deliberately:
   - **`CICD-SEMGREP-SECURITY-SCAN-1`**: **Community Edition** (free, LGPL-2.1 OSS CLI; runs on any
     repo public or private; single-file, light enough for the scan preview, layer-2 and CI) **vs.**
     **AppSec Platform / Pro** (paid, cross-file taint analysis + the Pro rule set; CI / platform
     tier).
   - **`CICD-CODEQL-SECURITY-SCAN-1`**: **public-repo (free)** **vs.** **GitHub Advanced Security
     (paid, per active committer, for private repos)**. CodeQL's free entitlement is **public/open-
     source repos only**; private code requires the paid GHAS license. Either way its whole-program
     database build is heavy, so CodeQL is **CI / layer-4 ONLY**; it never runs at the scan preview
     or in the dev loop (which is also why CodeQL never appears in the scan-time preview).

   Both rules have **no default option**, so selecting one immediately shows the amber "needs option"
   highlight, though (as above) it is informational only: pick a tier explicitly if the operator wants to
   decide now, or leave it and let the audit recommend one.

**Greenfield (a new repo):** name → pick starter ruleset → scaffold the repo with the rules baked in
from commit zero.

Design rationale: [`decisions/2026-06-15_brownfield_onboarding_flow.md`](decisions/2026-06-15_brownfield_onboarding_flow.md).

---

## 3a. The one table of an inspection

The table is where the operator reads what the inspection found and rules on it. Nothing
reaches a client package until the operator has done this. Every word below is the screen's own.

**How to open it.** Run an inspection (§3, §3c) or open a saved one. The results open on the
**Queue**. With no inspection the page says "No inspection to review. Run an inspection or open a
saved one." While it loads it says "Loading the review"; if the load fails a banner shows the reason
and a **Retry** button. An inspection the group reviewer never read (an old one) shows a muted
banner: "This inspection was not reviewed by the group reviewer. The tree shows the groups the
engine made, with no summaries or stage 2 columns."

**The buttons over the table (#1624).** One row of buttons says what the list under it shows. One
button is on at a time, there is only ever one list on the page and each number is the rows of that
list. The keys `1` to `6` press them from the table and from the row of buttons itself.

| Button | What it shows |
|---|---|
| **Queue** | The findings to decide: defects, deviations and findings of no known kind. An inspection opens here. |
| **Conventions** | The conventions the code follows, each to adopt or skip. A convention with exceptions is listed here too and its exceptions are rows of the Queue. |
| **No convention** | The rules the code is split on. Accept an option, press **No recommendation, leave it to the client** or **Withdraw** a ruling. A split rule with no ruling holds the export: the export panel then has an **Open No convention** button. |
| **Not assessed** | The rules that could not be judged and why. Nothing is decided here. |
| **Rule options** | Every rule with more than one option, also those with no findings. |
| **Patterns across services** | Where the services differ on a rule. Only for a project of several repositories. |

Going to another button and back keeps the search, the filters, the ticks and the place in the
table. A tick in one list is never used by the actions of another. A decision that is still on its
way is stored all the same, its Undo bar is there when you are back and an open reason prompt keeps
what you typed. After the key `1` the arrow keys work in the table at once.

**When the server does not answer.** Your decision is kept and sent again every few seconds, whether
it is on a row, a group or a Fix, a merge, a row put back, an Undo or **Apply to them too**. Until it
is stored each row says "not stored yet" and a line over the table says that your last decisions
wait. Keep the app open until then: what waits is also kept in your saved review, but that can only be
written while the server answers. The numbers of the progress line count what is stored. You can take a waiting decision back or change it. Camerata gives the server a minute
to answer before it says so. Only a text of a group is not kept this way: its prompt stays open and
says that it is not known whether it was stored, so look at the group before you press Commit again.
When the server refuses a decision that waited, a line over the table says so with the reason, and a
row decided alone says "not stored". Camerata does not send that one again by itself, and an export
waits for it. The button on the line, for example **Take back Confirmed on 12 rows**, takes it back:
the rows show what is stored, you can decide them again, and a message says what was taken back. You
can also decide a row again to send it again. When a group decision was taken back while its **Apply
to them too** still waited, nothing is applied. The page says so, and the rows keep the decisions
they had. When the server refuses an **Undo**, the message says that the earlier decision still stands. It does, also in an
export.

**When a row was decided in another window.** Camerata never puts a decision over one you have not
seen. If a row was decided, or its decision was taken back, in another window after you looked, that
stands and yours is not recorded. This goes for a row, a group, a Fix, a merge, an Undo, **Move to
Unresolved**, **Apply to them too** and a choice in Rule options. The message names the rows and says
what they are now, and the table shows them. If you do not agree, decide again. A decision on a row, a
group or a Fix, a merge and **Apply to them too** are also refused when a row became high or critical
after you looked: the message names the row and how severe it was, and the table shows it as it is now.
The same goes for a decision that waited for the server, also when you changed it while it waited.

**An export says how far it is.** While it runs, the panel says under the button what it is doing,
for example "Checking the package, 6 of 14". You can leave the screen: the export goes on, and you are
asked where to save the package when it is ready. If it is refused, a message says so and the reasons
stand under the export button of that inspection when you come back. A new inspection starts with an
empty export panel; open the earlier one to read what was said of it.

**An export waits for your decisions.** It first reads the stored decisions again. If they cannot be
read, nothing is exported and the page says so. This also goes for an export from **Saved
inspections**. If the server refuses one of your decisions, the export is refused too, and the line
under it names the decision, says why and has a button that takes it back. If another project was
opened since, open this one again and then export. An earlier inspection keeps the decisions it had
when the next one replaced it, so its export waits only for those. If you press an export while a decision, an Undo, a text, an
Engine Check answer, a rule option or a review setting is still being saved, the export waits up to
five seconds for it. If it is not saved by then nothing is exported and the page says "A decision is
still being saved." A group decision or a text without an answer counts as being saved until the
table was read again. What you sent is saved to the end, also when you press another button right
after it. If the server refuses it then, a message names the place.

**An earlier inspection is read only.** When a project has several inspections, the review screen
can show any of them, not only the latest. An earlier one opens with a banner: "This is an earlier
inspection. It is read only." and an **Open latest** button. It shows that inspection's own places,
with the decisions and edits in force now. Nothing on it can be changed: a decision, an edit, an
Engine Check verdict or a settings change is refused with the same sentence, and
nothing is recorded. The export panel under the table acts on the inspection on screen, never on
the latest: its export gate is the earlier inspection's, **Export product** builds that inspection's
package again with the decisions it had then ("Opening an earlier inspection") and **Download triage
log** saves its own log. Its deep report cannot be shown, because only the latest
inspection's deep report is kept. The rewrite advisory, too, is the earlier inspection's own.
**Open latest** shows the latest inspection, where review and export go on as usual. An inspection
id the project does not hold is refused with "This project has no inspection <id>." and nothing
else happens, and one project never reaches another project's inspection by its id.

**The two reviewers.** Stage 1 is the per-place review (the calibration model): for each place it
says whether the problem is real (`yes`, `no` or `unclear`), the severity, the effort and a one-line
reason. Stage 2 is the group reviewer: it reads each rule's problems together and writes the summary,
the groups by shared cause, the outliers and the escalation picks (§3b has what it may and may not
do). The screen shows both, side by side, and never lets one overwrite the other.

**The filters that were lanes (#1592).** **Escalated** shows the rows above the escalation line and
**Below the line** the candidates the budget did not reach. With either on, the lines under the
buttons state the budget and what "needed me" says so far. **Engine Check** shows the rows drawn for the
sample, with a card beside the table for the row the cursor is on. A reason that a key of the table
asks for is above the card. The keys that open a form of the row (`E`, `M`, `A`, `U`) need the row's
pane and say so while the filter is on. There is no button for it when the sample size is 0. There are no lane tabs and there is no separate Flat view: pick **Flat** in
the **Order** select.

**The settings.** The gear in the progress line, or the key `S`, opens the settings over the table.
**Close** or Esc puts them away and the table is as it was.

**The progress strip.** Under the buttons one line says where the review stands, for example
`Undecided 1,204 of 30,112 · Confirmed 27,900 · Ignored 600 · FP 310 · Tech debt 98 · Held 3`.
`FP` is false positive. `Merged N` appears once a row is merged. The strip counts the rows of the
table: a convention needs no decision, so it is not in it and Undecided comes to 0 when the review is
done. The rows the engine threw out are the only ones the table has on top, and the strip says so
(`1 more thrown out by the engine`).
After the counts the strip states the work in Tasks, as the client package does, for example
`2 Tasks to do: 1 critical and 1 high, covering 3 Fixes`. A Task is one thing a developer needs to
do; it covers one or more Fixes and counts once, at its highest severity. The line is left out when
no Task is to do.
`Held N` is shown in red when any row is held from export.

### The Queue's table

The left column is the table and the right column is the detail
of whatever the cursor is on (a group or a place).

- **One table.** It has one header for the whole table. The area, the
  rule and the rule group are nested group rows: an arrow (Open or Close), a green
  check when every place under it is decided, its label, a "N flags" tag when the group reviewer
  flagged it, and a counts line such as `312 sites · 4 esc · 2 outl · 12 new · 298 decided`. A long
  title or counts line wraps onto a second line of the row, and the arrow stays on the first. The
  words are: `esc` escalated, `outl` outliers, `new` new since a decision, `stale` stale, `held`
  held, `decided` decided. The review screens call a place a "site".
- **The areas (#1789).** Every finding stands in one of nine areas, always in this order: **Security**,
  **Sign-in and permissions**, **Database**, **API and server**, **Architecture**, **AI**,
  **Interface**, **Tests**, **Build and delivery**. The rule decides the area, so a rule about AI in
  the client's app is under AI and under its own name. The client package uses the same words. A
  finding under a name the model made up stays in its "Model-named" group, in the area its problem
  belongs to. **Other** holds only what nothing can place: a check of an outside tool that no rule
  covers, or a made-up name that says nothing. An inspection from before the areas opens with every
  finding and every decision; only the group rows at the top are new. A note on a decision about one
  of the old top groups isn't shown on an area, and the decision still stands on every row it covered.
- **Opening a group** shows its sites in the same table. The first page of every group is read
  when the table opens, so every group is there to open; a group with more than one page says
  "Show next N of M remaining" and "N of M loaded" in its row, and a failed page shows its reason
  and **Retry**.
- **The columns** are a checkbox (only on an outlier), **Markers**, **Severity**, **Kind**,
  **File:line**, **Headline**, **Stage 1**, **Stage 2**, **Decision** and **Ask**. At most two
  markers are shown; the rest fold into `+N` with a tooltip that lists them. Every column can be
  dragged wider by the border of its header. The widths are kept for this table across reloads,
  and **Reset widths** above the table puts every column back to its default (it is off while
  nothing has been dragged). A cell that is longer than its column shows its full text when you
  hover it, and words are never broken in the middle. The heads **Kind**, **Stage 1** and **Stage 2**
  and the cells under them also say what their words mean. **File:line** is cut from the left when it
  does not fit, so the end of the path and the line always show; hover it for the full path and the
  repository. The file name shows whole from a window about 1440 pixels wide (for example
  `api/src/users13.ts:341`), and more of the path shows the wider the window is. A badge is always
  one line inside its cell: a long one ends in "…" and shows its whole text when you hover it. Every
  button shows whole, and a header is never cut. The other columns have the width their content
  needs, and **File:line** and **Headline** share the room that is left, so a wider window gives
  both more. In a window too narrow for all the columns (with the detail beside the table, from
  1101 up to about 1140 pixels wide) the table
  scrolls sideways inside its own box; it never runs under the detail and no column is cut off.
  A column you drag wider takes room from **Headline** and **File:line**, which never get narrower
  than their header and about 67 pixels: when a drag (or a saved width in a smaller window) leaves
  them no more room, the table scrolls sideways inside its box instead. **Reset widths** puts the
  table back to its first size. A headline takes two lines at most and then ends in an ellipsis; hover
  it for the whole text, or open the row and read it in the detail. The detail beside the table is
  380 to 520 pixels wide and the table takes the rest of the window, so at least ten rows fit the
  table at 1280 and at 1440 pixels wide.
  On a Linux machine without the Inter font, the page uses DejaVu Sans scaled to Inter's size, so
  the columns, headers and line counts stay the same.
- **One area at a time (#1789).** Under the tabs is a button for each area of the inspection, with the
  number of its findings that still need a decision. The **Unresolved** tab can show a few rows more: it
  also lists the rows the engine ruled out, which need no decision. The number is
  for the whole inspection, also while rows are still being read, and goes down as you decide. Click
  **AI** and the table shows the findings under AI alone; **All areas** shows the others again. The area
  works together with the tabs, the chips and the search: a row must pass all of them. A decision on a
  group or on a place also covers its findings that the filter hides, and the prompt says how many. The
  package holds all findings whatever the filter shows: a line above **Export product** says so while a
  filter is on.
- **Where the package goes.** The save dialog opens in the folder you saved the last package in, else in
  Documents. When you choose a folder inside a repository, of the project or any other, nothing is
  written yet: the panel names the folder and the repository and asks (**Choose another folder** or
  **Save it here**), so that a client's package does not end up among a client's code by accident. If
  you cancel the dialog for another folder, the question stays and the package is not lost.
- **Texts to look at before you export.** The client's files should never sound as if the client
  were certified, and no text should hold a gap that was never filled in, such as "the affected
  resource" or "<privileged action>". When a text holds such a word or gap, **Export product** shows a
  warning first.
  **Review the texts** opens a window with each text, where it stands and the word marked: **Edit** it and
  save, **Accept** it as it is, or **Accept all** (a double click accepts one text, not the next one too). Your answer holds wherever the same text stands and is
  remembered for later exports. It is no decision about the finding. **Export anyway** exports without
  changing anything; the places are then listed under the button. This warning never stops an export.
  Everything else that stops one still does, and its answer stays under the button until the next export.
- **Statuses, filters and search.** Above the table, the buttons **All**, **Unresolved**,
  **Confirmed**, **Ignored**, **False positive**, **Tech debt** and **Merged** show only
  the rows in that state (a row put back from the engine's thrown-out set is Unresolved until you
  rule on it). **Held** is a filter beside them: it shows the rows that hold the export under the
  status that is on, for example the held rows that are Unresolved. The chips **Escalated**, **Below
  the line**, **Outliers**, **Possible duplicates**, **Possible false positives** and **Engine
  Check** narrow the list further; with two on, a row must carry both. The **Severity** and **Kind**
  selects do the same. **Unspecified** in the Kind select shows the findings the engine gave no kind.
  Every one of these has a number: the rows you see when you press it with the other filters as they
  are. The search box takes
  words and shows the rows that contain every one of them in their rule, file and line, headline or
  detail, in any order. "N of M rows shown" says how many of the rows read are shown, and **Clear
  filters** brings every row back. The number on a status, an area, a filter and **Engine Check** is
  the rows that come up when you press it, with the other filters that are on. The keys skip a row the view hides.
  **What is marked is what the keys, the buttons beside the table and the palette act on.** When a
  filter takes the marked row off the table, nothing is marked, the pane beside it is empty and a
  decision key decides nothing until **Down** or a click marks a row. The statuses, the areas, the filters and the
  search see only the sites that have been read: a group reads its first 500 sites and the rest on
  **Show next**. Whenever some are not read, a line under the tabs says so ("2,112 sites are not
  read yet and are not searched") with **Read them**, which reads every page that is left. While
  the table is still reading it says "Loaded 12,500 of 30,112 sites", and when a group could not be
  read it says "N groups could not be read" with **Retry**. A decision on a group or a batch
  covers every site of the group, including the ones the view hides, and its prompt says "including
  N the view hides". **A group decision never decides a critical, high or unsure row you were not
  shown:** when one of them is in a closed group or behind a filter, the first press puts those rows
  on the table and decides nothing. The next press asks for the reason and names each of them. An outlier you ticked is unticked when a view hides its row. The keys keep working after you click a tab, a chip, **Clear filters**, **Read them** or a group's arrow: click the Confirmed tab, then work down it with the arrows and the letters (C, I, F, T act on the row the cursor is on; when your decision takes that row out of the tab, the next row is marked by itself, or the one before it at the end of the list. A letter, or a press on a decision button beside the table, in the first third of a second after that decides nothing and the app says so, because it may be meant for the row that left; a **Down** in that time does not skip the row; a key held down decides one row only. A second letter pressed while a row is still being saved is not saved). Only Enter and Space belong to the button that has the focus. A decision reloads only the groups it changed, and a group you read past its first 500 sites keeps those rows, with the cursor on them. Another filter starts the list at its first row, or at the marked row when the filter still shows it; a decision leaves the list where it was.
- **Order, Export CSV and the palette (#1588).** The **Order** select above the table has three
  orders. **Area first** (the default) shows the rows under their area, rule and group rows.
  **Flat** shows every row that has been read in one list with no group rows, in the same order,
  so a closed group's rows show too, and the arrow keys walk the rows (Left has no group to go to
  and keeps the row). A cursor on a group when you pick **Flat** goes to that group's first row.
  **Critical first** is the same list with the critical rows on top, then high, medium and low. Both
  lists have a **Rule** column, because no group row names the rule there.
  **What the old table had and this one does not.** The order **Curated default** is gone:
  **Critical first** puts the most serious rows on top. There is no separate Line column: the
  **File:line** column says both. There is no **Full detail** window: the pane beside the table
  shows the whole finding.
  The order is saved with the inspection, in the same place the Queue's Order select saved its
  choice, so it comes back after a reload: one saved with **Curated default**, **By rule** or **By file** opens
  as **Area first**. **Export CSV** saves the rows the table
  shows, in the order it shows them: the state tab, the area, the chips and the search decide the rows, and
  a closed group's rows are in the file too. The file is `camerata-review.csv`, one line per row,
  with the repository, the area, the rule and the group, then severity, kind, path, line,
  headline, Stage 1, Stage 2, decision, the hold reason, the markers and the site key. A cell a
  spreadsheet would read as a formula is written as text. The command palette (Ctrl+K or Cmd+K)
  has, while the Queue shows, a line for each order the table is not in ("Order the table:
  Flat") and **Export CSV of the rows shown**.
- **The row's detail** cites the rule's standard ("Cited standard": the option you chose for the
  rule, else the rule's title) and, once the cursor rests on the row, shows the code around it
  (three lines either side, the row's line marked) under the snippet, read at the commit the
  repository was inspected at. When the code cannot be read the detail shows the snippet alone.
- **Jumping to another finding.** These are links: "Possible duplicate of RULE at file:line", the
  other causes at the same place, "Go to carrier", a merged row's "Go to it" (and its Decision cell
  in the table) and each outlier listed in a group's detail. A jump opens the named finding's group,
  scrolls it into view, selects it and opens its detail. If the state tab, the area, a chip or the search
  would hide that finding, the jump switches to the finding's own tab or clears what hides it, so
  you always land on it. A **Back to RULE at file:line** button then appears above the detail and
  returns you to the row you left (and puts the view back the way that row needs). It is one step:
  after you use it the button goes.
- **What a ruling leaves open.** A finding can have other rules' findings grouped with it. Ignore it or
  call it a false positive and those become rows of their own, held from the export until you decide
  them. The app says so beside the undo bar ("Another finding was grouped with one you ruled out and
  still needs a decision: RULE at file:line. It holds up the export.") with **Go to it** and **Later**.
- **Change your mind at any time.** A decided row has **Move to Unresolved** in its detail, also
  long after the undo bar has gone and after a reload. It takes back every decision that still
  stands on the row and keeps them all in the record. A decided group has **Take the group decision
  back**. You can also press another decision on a decided row: the new one replaces the old one.
- **Tech debt for now or for later.** **Tech debt** (`T`) plans the row for later. **Resolve now** in
  the row's detail moves it to now and **Resolve later** moves it back. A group has **Tech debt now,
  all** beside its other buttons.
- **The node detail** shows the crumb (area > rule > group), the title, the cause, then
  **Summary (model)** or **Summary (edited by you)** with an **Edit** button, then two more texts,
  **Why it matters to the business** and **Why it matters technically**, each with its own **Edit**
  button ("None written for this node." when empty). The client workbook reads these two texts, so an
  edit needs a reason ("Why the text was wrong (required)"). After them come the group's flag chips,
  the four batch buttons, a facts line (`Sites`, `Escalated`, `Outliers`, `New since decision`,
  `Stale`, `Held`, `Decided`) and, when the group was decided, a note such as
  `Confirmed on 11-04: 280 sites covered, 3 left out. "reason"`.
- **A summary edit** needs a reason ("Why the model's summary was wrong (required)"). Saving gives
  "Summary saved. It replaces the model's summary in the review and the exports." When the model's summary changed after the operator's edit, the node shows "Your edit (stale, the
  model's summary changed): <the operator's text>" and the edit does not apply silently. A
  sub-group made by a split has its own summary, edited the same way, and editing a summary again
  replaces your earlier text.

**Markers (the chips on a row).** Each one has a hover text that says what to do. Every word is in
[Every word of the table](#every-word-of-the-table). In the order the screen draws them:

| Marker | What it means |
|---|---|
| `held` (lock) | The release gate refuses this row until it is decided. The hover text names why (see "Held rows" below). |
| `ESC` or `ESC over` | In the escalation queue. `ESC over` is past the budget, for a reason that may exceed it. The detail shows the reason and the rank, for example `ESC unauthenticated reach #12`. |
| `over` | Past the escalation budget for a reason that may exceed it (shown when there is no ESC chip). |
| `candidate` | The group reviewer or the engine wanted it escalated, but it is below the line. |
| `outlier` (with its reason) | The group reviewer or the engine says it does not share its group's cause, or that its text or evidence is in doubt. An outlier of the engine shows no reason here. The reason words are: severity raise held, different object, different construct, only site in file, outlier in group, precondition added, unverified name, fix not grounded, contradiction, evidence unverified, in test code, could be intentional, wording flag. |
| `new since MM-DD` | A member the group decision did not cover. It stays Unresolved. |
| `stale: was X` or `stale edit` | An earlier decision or edit no longer applies, because the code under it changed. It is shown beside the row and nothing was applied. **Reapply** or **Discard** it, or decide the row afresh: a fresh decision replaces the stale one and says so (see "A fresh decision on a row with a stale decision" below). |
| `needs a decision again` (under **Unresolved** in the Decision column) | The row had a decision that does not count for it any more. The pane beside the table says why and what it was. See "A decision of a group that does not count any more" below. |
| `moved, was line N` | The code moved; the row has a new key. |
| `Possible duplicate` | Another cause has a row at the same place. See "Possible duplicate" below. |
| `Possible false positive` | The engine has reasons to doubt the row. See "Possible false positive" below. |
| `carried by RULE at file:line` | Another row at this place carries this rule. It is decided there unless the operator decides this rule alone. |
| `edited` (pencil) | The reviewer changed a field of this row. |
| `added` (pencil) | The reviewer added this finding; the engine did not report it. |

**Batch decisions (the four buttons on a node).** **Confirm all**, **Ignore all**, **False positive
all** and **Tech debt all** decide every place in the group that the batch covers, in one act. They
are disabled when the group has no sites or holds rows the engine threw out (the tooltip says why;
put such a row back from the Engine Check instead). A group is decided only with its critical, high
and unsure rows on the screen. If one is not, the first press decides nothing: it opens the group and says so. **Flat** and
**Critical first** show no groups, so a group is decided in the order **Area first** only. Pressing one first reads the sites ("Reading the
sites to plan the batch: N of M."), then shows the plan ("This writes N site records.", then the clauses that apply) with a field for
the **reason**. For **Confirm all** the reason is optional: read the plan and press Enter, or type a
note first. **Ignore all**, **False positive all** and **Tech debt all** need one, and an empty field
is refused ("This decision needs a reason. Only Confirm can be left without one."). The same holds for a
Fix and for a place with several rules. The grey words in the empty field say who reads
the reason: your client reads that of a False positive and that of an Ignore ("why (the client reads
this)"). That of a Confirm, a Tech debt or a merge stays with you ("note for your own record
(optional)", "why (for your own record)"): the package says only whether a reason was recorded. The
Enter that opened the form commits nothing while you hold it down, and nothing is committed in the
first third of a second after the plan came up ("The plan has only just come up. Read what it
writes, then press again."). Commit with **Commit →** or Enter, cancel with **Cancel** or Esc. What a batch leaves out:

- **Outliers** are left out unless the operator ticks them first (the checkbox on the row, or Space
  on an outlier row). The note reads "N outliers are excluded unless you tick them".
- **Held rows** are always left out ("N held rows are always excluded").
- **Merged rows** are left out.
- **Major and unsure rows** (a major problem is one rated critical or high) are covered by a decision on a Fix or a rule group, because the screen shows each one before the decision. A major or unsure outlier is always left out, and a rule, an area or a place decision leaves every such row for its own decision.
- **A ruling closes only the rule it names.** A False positive or an Ignored on a row that carries
  other rules at its place asks one question first, **What are you ruling out?**, in the Queue and in
  the tree alike. **Only this rule here** is the default: the problem stays open under the other
  rules. **Nothing is wrong at this place, for any rule** closes every rule at the place that is not
  rated High or Critical, and asks "Why is this code not a problem at all?". It is not offered when
  the row heading the place is itself rated High or Critical: the prompt says so, and each rule there
  is decided on its own. The row heading the place is the one the screen shows at its head: once a
  High row is ruled out by name, the promoted row heads the place, and a whole-place ruling made
  from it is checked against it (the package records that row, and the release gate checks the same
  one). When the row heading the place is held or needs a decision of its own (major, that is Critical or High or unsure),
  **Only this rule here** is written on that row by name, the ruling its hold needs; the plan line
  says so. **Nothing is wrong at this place, for any rule** rules on that held row by name as well,
  alone or beside the place record, so the row does not stay held. A rule you added at the place with **Add a finding** takes part in a decision at that place like any other rule there. If a finding is added at the place after you opened its prompt (in another tab, say), committing is refused with "This place changed since you opened it: 1 row added. Look again and decide." and the screen reads the place again. A row whose hold changed after you opened the prompt (ruled on in another tab, say) is refused the same way, with "This place changed since you opened it: the held state of 1 row changed. Look again and decide."; the row heading the place, ruled on by name in the same commit, is not counted as a hold change. The refused place record writes nothing. When the row heading the place is held and the place record is refused for one of these reasons, its own ruling by name was written first and stands: the message says so and Undo takes it back. The plan line names the rules a ruling about one rule leaves "Still open,
  each as a problem of its own", and the rules a whole-place ruling leaves for their own ruling
  ("Left open: ..."). The severity read is the one the row shows, so a severity you set counts. A
  rule already ruled out at the place keeps its ruling when you rule the place out again, or when
  you choose Confirmed or Tech debt from a promoted row (the prompt does not list it then). When the
  first row still heads the place, Confirmed and Tech debt write every row the prompt plans to
  write, one ruled out before included. The server
  refuses a closing place ruling over several rules that does not say it is about the whole place, a
  whole-place ruling over a High or Critical rule or at a place headed by one (the refusal names the
  rule and its severity) and a whole-place ruling made on anything but a place; the release gate
  refuses a package whose records say otherwise. **Apply to them too** is never offered for a False
  positive or an Ignored at a place: it is about the rules it names, so a rule you decided on its
  own keeps its own decision (decide it by name to change it). Confirm and
  Tech debt are not closing and still cover every ticked rule. One exception: **Confirmed**,
  **Tech debt** or **Nothing is wrong at this place, for any rule** on a row that is held and heads
  its place (a critical carrier, with or without merged duplicates, or a Medium or lower held row
  for the whole-place answer) is a ruling on that row by name, with the reason you type, because
  its hold needs a ruling on the row itself; the plan line says so. When the place also carries open rules
  you left ticked, the decision writes those rules at the place and also rules on the held row by
  name, with the same reason; the plan line names that second record, and the undo bar counts it.
  Undo takes back both records, the place record first. If the place record is refused after the
  held row was ruled on, the prompt closes, the held row reads decided, Undo is offered for it and
  the message says the place record was not written; press the decision again to write it. If Undo
  takes back the place record but the held row's ruling is refused, the message says so and Undo
  stays available for the held row. After such a decision **Apply to them too** is not offered
  when the held row is among the rows that kept their own decision, because the action would write
  a record on it and replace the ruling you typed; decide the other kept rows by name. A held row
  that does not head the place stays left out, a merged duplicate keeps its merge and a head that
  is not held (for example a critical row
  already decided by name) writes no record of its own.
- **The promoted row.** Once the row that headed a place is ruled out by name, the rules left open
  there show as ONE row in the Queue, the tree and the row's detail: the next rule in the place's
  own order heads the place, with "+N also match" for the others, which now say "carried by" that
  row. A rule ruled out at the place is carried by nothing. Rule the promoted row out by name in turn
  and the next one is promoted. In the exports a rule the ruled-out row only cited at its place
  becomes that one promoted row too, with the problem's headline, held for a decision, instead of one
  empty row per rule. A whole-place record on a High or Critical row closes nothing it carries. The
  package agrees with the screen: a rule ruled out by name, a False positive or an Ignored, carries
  nothing in `json/inspection.json`, and the promoted row stands for the place on the workbook's All
  problems sheet.
- **Rows you already decided yourself** are never changed by a group or Fix decision, whatever their severity. The prompt says "N rows kept their own decision", and after the decision the app offers **Apply to them too** for the ones it may change: a row you decided on the row itself that is still decided that way (not merged, not held again, not decided again since). Only that button changes them; each row's earlier decision stays in the record. When none of them can be changed any more (you decided them again, merged them or they were held since), it says "Nothing was applied" instead of a count. The offer names each critical, high and unsure row whose decision it would replace. The tree counts only the rows the current holds still leave open, so a row held since (an Engine Check No, for example) drops out of the count. A row you decided only by a severity edit has no earlier decision record: the prompt says it is left as it is and no **Apply to them too** is offered for it. One whose severity you set on this same group is covered instead ("12 rows, their severity was set together: medium.") and keeps that severity. A critical or unsure row stays out of a rule, an area or a place decision for good, and a critical or unsure outlier stays out of a Fix decision, so they already hold your decision and no offer is made for them. **Keep their own** dismisses the offer.
- **Rows carried by another row** are decided at their carrier. A press on such a row opens the row
  itself; **Go to carrier** in its detail leads to the other one.
- A place that already holds this very decision is left as it is ("N already hold this decision and
  are left as they are").

If nothing is left to write, the prompt says "Nothing to write: every site here is held, an outlier
you did not tick, already recorded or kept its own decision." After a batch the Undo bar works for five
seconds, then stays, greyed.

**One severity for a whole group.** Rows that share one cause can still have different severities.
With the cursor on a Fix, a rule group, a rule or an area press **E**, then **S** (or **Severity,
all** in its pane). The form names every row with its severity, file and headline. Choose the
severity and read what changes ("3 high to medium, 1 is medium already."), type the reason and press
Enter or **Commit →**. One reason stands for all of them and is required: the client reads it beside
each row. Then:

- Each row that changes gets an ordinary severity edit, all of them or none. A row that has the
  severity already is left as it is. **Undo** takes all of them back at once; a row you changed again
  since keeps the later severity, and the message names it.
- Decisions stay. A Confirmed row is covered too and is still Confirmed.
- A row whose severity you set before keeps it and is named. **Change them too** takes those rows
  along.
- Left out, each with the reason: held rows, merged rows, outliers you did not tick, and every
  critical, high or unsure outlier. For a rule or an area also every critical, high and unsure row:
  change those on the row or in their own group. A rule or an area cannot make rows critical or high
  either.
- A severity you set counts as your own decision on that row, as it does when you edit the row
  itself: the export no longer waits for one there. You can still decide **the same group** afterwards,
  with **C** for example: the decision goes on top, the severity and its reason stay, and the form says
  so ("12 rows, their severity was set together: medium."). A decision on another group leaves these
  rows as they are, and so does every group decision for a row whose severity you set on the row itself.
- **Take the severity back** stands in the group's pane for as long as the severity counts, beside what
  was set ("12 rows had their severity set together: medium."). Every row then has the severity it had
  before, except one you changed again since. To take back a decision you made on top as well, press
  **Take the group decision back** first, then **Take the severity back**. While the decision stands the
  severity stays wherever a row would be critical or high again without it, because the group was not
  decided like that. The message names the rows. After the next inspection the severity is each row's
  own: change it on the row then.
- When a row changed since you opened the form (in another window, for example), nothing is written.
  The message names the row, the form shows it as it is now, and what you typed is still there.
- As with a decision on a group, nothing is saved in the first third of a second after the rows came
  up, or came up anew.

After an inspection these edits hold or go stale row by row, like any other edit.

**Deciding one place.** Press **C** (Confirm), **I** (Ignore), **F** (False positive) or **T** (Tech
debt) while the cursor is on a place. Confirm and Tech debt apply at once with a five-second **Undo**.
Ignore and False positive ask for a reason first ("Reason for “False positive” on 1 site (required)"
with the placeholder "why (the client reads this)"). **A blank reason is refused**
("A reason is required to move 1 site to “False positive”."). **Ruling out a row the engine flagged as a
possible false positive needs a reason just like any other ruling out, one place or a batch**: the
server refuses a blank reason either way.

**The site detail (right column).** Reading from the top:

1. **Head.** The rule id, the kind chip, the marker chips and a position ("3 of 40"), then the **Code**
   button (opens the code viewer, key **O**) and the **Stack** button (the stacked group view, key **B**).
2. **Crumb, who found it and review level.** `found by eslint` (or another tool), `found by a fixed
   check`, `found by the AI reviewer` or `found by the reviewer` (you added it by hand). Once a person
   has reviewed the place, the review level follows: `review level: personally reviewed` (a person
   decided or edited this place, or it is an escalated place that was decided) or `reviewed with
   others like it` (the place inherited a group decision). A place nobody has reviewed yet shows no level.
3. **A red held line**: "Held from export: <why>. Decide it to release."
4. **Fields**, each with a pencil **edit** button: **Headline**, **Detail**, **Fix**, **Fix type**
   (Tailored fix or Standard fix), **Severity**, **Rule**, **Kind**, **Category**, **Rule group** and
   **Why it matters to the business (this place)**. Editing a field needs a reason ("Why the engine's
   value was wrong (required)", placeholder "why (recorded with the edit)"). The engine's original is
   kept; an `edited` chip shows. A **Kind** edit can only move a row to the kind defect: a deviation
   needs the convention numbers the engine measured, so it cannot be set by hand. A severity must be
   critical, high, medium or low.

   **Framework references.** Under **Fix**, a finding whose rule relates to a published framework
   item shows a **Framework references** block: one line per item, as the package prints them
   for the finding ("EU AI Act, Article 50 (relates to)"), then the disclaimer once ("These
   references name the published framework items each finding relates to. They are material for
   your own review and say nothing about whether your product or organization follows any
   framework."). It is read from the rules the inspection ran with, never the current library.
   The block is per finding, the unit you decide on. The workbook's All problems sheet has one row
   per place, and its Framework references cell lists the references of every finding at that
   place: where two mapped rules flag one line, each finding's block lists its own items and the
   cell lists both. The block is text only: nothing in it can be edited or followed (hover a line
   for the item's published title). A finding whose rule maps to nothing shows no block at all,
   not "none". While the rules the inspection ran with cannot be used, no block shows here; an
   export refuses and names that problem until the rules read. A long fix text, such as a spend
   finding's "To keep quality:" sentence, is shown in full.
5. **The severity line.** After the severity the screen may add two notes. First, when the group
   reviewer disagrees with stage 1 on severity: `stage 1 said high; stage 2 disagrees: medium, "why"`.
   Stage 1's value is never overwritten; the disagreement sits beside it. Second, **the rule's severity
   bounds**: a rule can declare a floor (a lowest severity) and a ceiling (a highest). When a bound
   changed the severity the line says which and from what, for example
   `raised from medium by the rule's floor (at least high)`,
   `capped from critical by the rule's ceiling (at most high)`,
   `capped from high: a consistency deviation is at most medium` (a deviation caps at medium unless
   its rule says otherwise) or `set to info: the row has no file and line`. Steps that both applied
   are joined in order with ", then ". When no bound moved the severity but the rule has bounds, the
   line quietly states them: `rule: at least high, at most critical`. The bounds also
   apply to a row the agent finder reported: it is never below its rule's minimum, except in a test file,
   where it stays at low unless it is about a secret or its rule is about tests (for example a test
   that is switched off). Unauthenticated access is at least High there, and Critical when the wording
   shows sensitive data, a write or a full compromise.
6. **Where** (repo, file and line) and the stored code snippet. A linter's row shows the line of code
   the linter named; its message is in **Detail**. A row of an inspection saved before that line was
   kept shows no snippet.
7. **Stage 1** (`high · real yes · effort low · "reason"`) and **Stage 2** (`escalated, unauthenticated
   reach, rank 12 · why "..." · outlier: different object "..."`) lines. Beside each of them, and beside
   **Finder unsure** under **Possible false positive**, stands the button **Use in Detail** when the
   reviewer gave a reason. It opens the **Detail** for editing with the reviewer's words below the
   present text and the reason "Taken from a reviewer's note". The words were written for you and not
   for the client, so read them first. Nothing is saved until you press **Commit**, and **Cancel**
   leaves the Detail as it was. No note reaches the client's package by itself.
8. **Also flagged by**, **Possible duplicate of** (see below), **Also matches at this place**
   (the other rules that fire at the same place; each has a checkbox "Include this rule in the place
   decision", its own severity, kind and hold; a **Decide alone** button opens that rule's
   own row, whose decision wins over the place's), **Carried by** (with **Go to carrier**) and, for a
   row the engine doubts, **Possible false positive** with its reasons. When a row of another rule
   was merged into this one (it is listed under **Also flagged by**), the fix written for this row
   also covers that rule's row, at its own place, following the option your project chose for that
   rule. In the exported report that rule's standard fix
   text stays beside the written fix, so a run made before the fix stage did this still shows a fix
   for every merged rule.
   When a check and the reviewer report the same rule at the same place, or the check found it once
   inside the lines the reviewer names, they are one row: the check's line, the higher severity and
   the reviewer's explanation behind the rule's own text. When the reviewer quotes other code further
   down in these lines, they stay two rows. A reviewer's row whose quote is not in the
   file stays a row of its own and is held for you.
9. **Wording flags**: the plain-text checks that flagged the row's wording (a "methodology leak",
   for instance).
10. **Decision.** The row's decision in words with its reason; `inherited from its group` when it came
    from a group decision; for a stale decision the buttons **Reapply** and **Discard**. Under the
    buttons, after a fresh decision on a row that showed a stale one, the line "Replaces the earlier
    Confirmed of 11-05: <its reason>." (or "no reason given." when it had none).
11. **Client.** For an Ignored row: "Needs client confirmation" (the row stays open until then: the
    package counts it as open, lists it as waiting for the client and keeps it in its fix and
    ticket, and the line of counts on the screen names it), or "Accepted risk: <reason>" once
    the client acknowledged it, with a line "Confirmed by <who> on <date>: <note>". **record
    acknowledgement** opens a form ("Who at the client acknowledged this accepted risk (required)",
    "name or email", "Note (optional)") with **Record**. Only an Ignored row can be acknowledged.
    The package prints a reason with a comma or a colon where you typed a long dash. Your own record
    keeps what you typed. The same holds for the name of a rule group, the project title, the client's
    name and the other texts of the export.
12. **Buttons**: the four decisions, **Depends on a check** (key D, see below), **Merge into** (key M), **Add finding** (key A) and, on a row the
    engine threw out, the line "It is in no package. Put it back into review to rule on it, or
    confirm it was rightly thrown out."

**Depends on a check.** Some findings can't be rated from the code you are shown. A job logs a whole
payload, and only another file shows what the payload can hold. Or an endpoint is open to everyone,
and only the owner of the product knows if that is intended. Press **D** or the button **Depends on a
check**. A form opens, already filled in and marked "Proposed, please read":

- **What to check.** One of three ready questions, picked by the kind of the finding: "What can this
  value hold?", "Is this meant to be open to everyone?" or "Is this already prevented somewhere else?".
  One press picks another. When it takes the place of a text you typed, an **Undo** beside it brings
  yours back. If the finder said what it could not settle, its sentence follows. If not,
  the second reviewer's sentence follows when that reviewer asked for more code. A sharper question of
  your own is better for the client than the ready one.
- **How to check it.**
- **What each answer means.** Two or three answers, each with a severity or "No problem". The form
  starts with the row's severity and the second reviewer's. If they agree, it starts with the row's
  and the one below it. It never starts with "No problem": say that yourself when it is true. What you
  write after the first sentence of an answer is printed after its severity ("Yes. The unchecked
  input is still a fault.").
- **Counts until somebody has checked.** The highest severity of the answers, unless you pick another.

**Save** (Ctrl or Cmd with Enter) does three things in one step. It keeps the check, it sets the
severity that counts and it marks this row **Confirmed**. One **Undo** takes back all three. If a part
can't be saved, the form says why. The form refuses an empty part, fewer than two answers, answers that
all lead to the same result and a word such as "certified", which the client's files never say. Other
rules at the same place keep their own decisions. Press **D** again to change the open check: the form
opens with it, and the new one takes its place.

If the review service gives no answer to a Save, the form says that the check may be saved. The row
is read again and shows its check if it has one.

A check that was saved as text in the Detail, with an earlier version, opens in the form too. Saving
it keeps it as a check, and the form asks you to take the old text out of the Detail.

You can go on to the next row while a Save runs. What you have open there stays as it is when the Save
ends. If the Save is refused, an error message over the page names the place and says why. It stays until
you close it. This holds for every form of the detail.

The button is off on a row that is merged or thrown out. It is also off on a row that is held for more
than being critical, high or unsure, for example when the quoted code was not found. Its hover text
says which. Such a row needs that settled first.

**On a rule group.** Press **D** with the group in hand, or its button **Depends on a check**. One
question then covers every row the group decision would cover, and the form says how many that is and
which rows stay out. They are the same ones as for **Confirm all**. If the rows have different
severities, the form says so ("3 high, 5 medium") and starts with **Keep each row's own severity**. One
**Undo** takes back all of it.

**While a check is open.** The row shows its severity, Confirmed and the mark **Check open**. The filter
**Check open** above the table shows only these rows: that is your list for the day the client replies.
The pane shows the question, what each answer means and the severity until then. Two buttons stand
there: **Record the answer** and **Undo the check**. Any later decision on the row closes the check, one
you make in an older version of the app too.

**When the answer comes in.** Press **Record the answer**. Pick the answer, write who said it and add a
note if you like. The name and the note stay in the app. If the question was written for a group, the
answer goes to all of its rows that are still open; you can limit it to this row. Then:

- An answer with a severity sets it. **Why the severity changed** says "Checked:" and the answer.
- "No problem" rules the finding out. The client finds it on the sheet **Ruled out**, with the question
  and the answer as the reason.
- If something else came out, cancel the form and decide the row as usual.

**Undo the answer** opens the check again.

**A check that was cut short.** If the app stops in the middle of a save, the row says **Check cut
short** and what is missing, and nothing is exported until you press **Finish it** or **Undo it**. An
undo that stops half way says so too. A part is gone by then, so the row offers only **Undo it**, which
takes back the rest. If the code changes before you press it and you were taking back an answer, the
stale line offers the check without that answer.

**Half a question.** What you typed in the form of a check, or in **Record the answer**, waits on its row
while you look at another one, open another form or press `E`. The form opens with it again. **Cancel**
or `Esc` in the form throws it away, and so does going to another screen or closing the app. Nothing on
the row shows that something waits there.

**What the client reads.** An open check never holds the export. Above **Export product** a line says
how many findings go out with one, and **Show them in the table** lists them. The severity you chose
counts everywhere, once. The workbook has the columns **Check first** and **What the answer changes**,
**Start here** counts the problems that depend on a check, the tickets open with the check and the PDF
lists the checks under its next steps. `docs/CLIENT_PACKAGE.md` has the details. A package without an
open check has none of this.

**In the next inspection.** An open check and an answer stay with their row as decisions do. If the code
changed, the decision is offered again: **Reapply** brings the check over too. An answer from an
earlier inspection says so on the row, because what it rests on may be in another file. Checks belong to
the project: a run you import again keeps them, and deleting the project deletes them.

**The undo bar.** After an edit, a merge or a **Reapply**, a bar at the very top of the pane, above
the site's header line, says what was done, with an undo button for five seconds. When the five
seconds are up the bar stays where it is, greyed and without its button, until you open another
site, so nothing in the pane moves under the pointer. Pressing **Undo edit** (or **Undo**) leaves the
bar in place the same way, greyed, so a double click cannot land on whatever moved up; once the undo
has gone through, its words become "Undone.". If the undo fails, the words stay as they were and the
message says what went wrong. The bar above the table, which says "1 row
confirmed." after a decision on the row, behaves the same: when its five seconds are up it stays
greyed in place with its words, and after you press its **Undo** it reads "Undone." once the undo has
gone through, until the next decision replaces it. Screen readers read the words of the bars as
status messages, not the countdown, and add "Undo no longer available" once the window has closed.
**Reapply** on a stale decision records the earlier decision again with its state and its reason.

**Nothing moves under the pointer after a round trip.** What arrives or leaves after a write you made
never moves a button you could press next. The undo bar's place at the top of the pane is kept
before any bar is there, so the bar's arrival moves nothing. A notice that says what happened (for
example "Stale edit discarded. The field keeps the engine's text.") appears under the decision
buttons, not above the fields. A line that leaves on the reload after your decision or your
**Reapply** or **Discard** (the red held line, a stale edit's line, the stale decision's words and
buttons, a chip of the head) keeps its room, empty, until you open another site. The bar above the
table keeps its place the same way, and the offer a group decision leaves
(**Apply to them too**, **Keep their own**) appears beside its undo bar, not under it, so neither
moves the columns. When a critical, high or unsure row is among them, **Apply to them too** first
opens a list over the table that names each of these rows, and decides nothing. **Replace its
decision** (or **Replace all N decisions**) in that list does it, and **Cancel** closes it. While the page reloads after a write, the open sites table and the pane keep
what they show until the new page is in; no "Loading sites" line takes their place.

**A fresh decision on a row with a stale decision.** A row whose code moved shows its earlier
decision as stale. Pressing a decision on it (Confirmed, Ignored, Tech debt, False positive or a
merge) records the new decision and names the stale one it replaces: the bar says "1 row confirmed.
It replaces the earlier False positive of 11-05.", the stale chip goes and the Decision part of the
detail then reads "Replaces the earlier False positive of 11-05: <reason>." with the earlier reason in
full. The earlier decision and its reason stay in the record's history; nothing is retired without
being shown. A decision on several rows at once (**Confirm all**, **False positive all** and the
other group decisions, or the checked cards of the stacked view) does the same for each row, and
its bar adds "N of them replace an earlier decision." The Queue table's **Confirm all N**, **False
positive all N** and toolbar buttons say it on the undo bar under the detail once the store has
recorded the rows: "Confirmed 3 findings. 2 of them replace an earlier decision." **Reapply** and
**Discard** still work as before. The stale decision a row shows is always the one the server
checks the decision against (the screen and the server read one list), so a row that shows a stale
decision can always be decided. If the stale decision a row showed is no longer the one waiting on it when the decision
reaches the server (someone else decided or discarded it meanwhile), nothing is recorded and the
app says: "The earlier decision this row showed is no longer the one waiting on it. Nothing was
recorded. Read the row again and decide." The table reads its rows again at once, so the row shows
what is waiting on it now and your next decision goes through. A **Merge into** on such a row
names the stale decision it replaces the same way.

**Merge into (key M).** Opens "Merge this site into another (the row stays in the tree)". Search by
`path:line` or rule, pick the target, give a reason ("Why these are one problem (required)").
A site cannot be merged into itself. The merged row stays in the tree; the export shows it as merged.
The merge picker offers only the sites the tree has loaded; if none matches it says "No loaded site
matches. Open its rule group in the tree first."

**Move to a rule group (key U).** "Move this site to a rule group" lets the operator pick another
group of the same rule or **New rule group** (give its label, which is also its cause, for example
"test fixtures"). A reason is required. Both groups then have new member counts. If you then
decide the new group, **Undo edit** on the move is refused until you undo the decision on that
group: the message says "Undo the decision on this group first." Nothing is revoked automatically.

**Add finding (key A).** "Add a finding the engine missed". Fields: Repo, File (or **Choose file**),
Line, **Load code** (the code at that line is read-only and the finding quotes it), Rule, Kind,
Severity, Headline, Detail, Fix and a reason ("Why you are adding it (required)"). If the evidence
check does not find the quoted code at that line, the row is added but held: "Finding added, but
the evidence check held it: ... It stays out of every export until you decide it."

**Held rows.** A row is held when the release gate refuses to build a package with it undecided. The
reasons, in the gate's words: evidence unverified (the quoted code was not found near the cited
line); junk text (a placeholder, a refusal or an untranslated fragment); put back after the engine
threw it out, no decision; split out of a ruled-out problem, no decision; merged with no decision
record; Engine Check said No, no correction yet; critical, no decision; high, no decision; the finder was
unsure, no decision. A major problem (one rated critical or high, read at the severity the report shows
it at) and an unsure one must each be decided before export (#1133: before it, a high was not
forced). A held row is covered by no batch decision, with one exception: a decision on a Fix or a rule group covers the rows that are held only because they are major or unsure and have no decision yet, because the screen shows each one before you decide (a major or unsure outlier is always left out, and a rule, an area or a place decision never covers one). Decide any other held row by name to release it. A row you already decided yourself never changes under a group or Fix decision; see "N rows kept their own decision" below.
Changing a row's severity yourself (in Review, or as an Engine Check correction) is a decision:
the row is released whichever way the severity moved. The workbook's Decision so far column reads
"Severity set by the reviewer" for it, and the Reviewer decisions sheet records it. Editing its
wording or location is not a decision. When the gate refuses an export, the export area shows one
line ("Export blocked: N held rows need a decision.") with **Show them** and **Open Review** (which goes to
the first of them in the table and marks it), and under it the button **Held work by Fix (N)**. Press it to open everything that holds the export as ONE tree:
Area, then Fix, then Rule group, then place and its rows, each level with how many held rows are under
it ("3 held"). Each level opens with its own arrow button, so a large run shows only what you open.
A Fix appears once, under the Area of its first place, with every one of its held rows in its count;
when it reaches other Areas they are named on it ("also in ..."). The Fixes of an Area come most held
first, so you can work Fix by Fix. Rows stay grouped by place. A row is named by the rule it is counted
under everywhere else: a row the finder filed under a name of its own and that was fitted to a library
rule reads "<rule> (filed by the finder as <its name>)". **Open Fix** opens the first of the Fix's rule
groups in the Queue (the table has no Fix of its own to open), and **Go to row** opens the row itself
(a row held only for an Engine Check No opens its Engine Check card). A Fix stays under the Area of its
first place, held or not, so it does not move as you rule its rows. An Area's rows in no Fix sit under
"Rows in no Fix", and rows with no rule group under "Rows in no rule group". **Other holds** lists what
blocks the export besides rows: a group decision missing records for some of its rows (**Open in
Review** opens the group), and a rule split between options with no ruling (**Open the rule**, when the
review tree has that rule). Press **Held work by Fix** again to fold it. If the tree cannot be read, the
panel says so instead of showing an old one. When the inspection did not run to completion, the panel
says a client package cannot be built and lists each reason in its own words.

**A decision of a group that does not count any more.** You decide a group on the rows as they are then.
When one of them changes afterwards, the decision stops counting for that row, and only for that row:

- its severity went up to critical or high after the group was decided: another rule or another kind on
  the row, a ruling on a standard, a minimum of its rule, or an inspection that rates it higher;
- the check before a client export did not find its code;
- it is critical, high or unsure now, and a decision on a whole rule, an area or a place never covers
  such a row;
- its code moved or changed, so that a later inspection has another row there.

The row is **Unresolved** again everywhere: in the table with "needs a decision again", in the counts,
in the Queue and for the export, which lists it as, for example, "high, decide it again: its severity
went up after the group was decided". The pane says the same and what the decision was, with its reason.
Make the same decision on the group again and it covers the row. The form says so ("1 row is decided
again: the earlier decision of its group does not count any more.") and names a critical, high or unsure
row first. A row whose code the export did not find is decided on the row itself. The Queue shows one row for each
place in the code, so such a row can stand there under another row of its place; the table and the export
list name it. In the Engine Check, "should have been escalated" and "should not have been escalated"
confirm such a row: they keep a decision only when it still counts. The earlier decision
stays in the record, the new one names it, and **Undo** brings it back as it was. A decision you made
on the row itself always stands until you change it.

**A client export checks the evidence again.** Before it writes a client file, the export checks every
row against each repository's code at the inspected commit. A row whose cited file is not there, or
whose quoted code is not near its line, is held and nothing is written: "the evidence re-check held N
finding(s) for review: ... Decide each one, then export again". Only a decision made on that row by
name after the hold was found releases it; an earlier one does not. A row you had already decided needs
the decision again: in Review, press the same button on the row. In the Queue table, use **Move to
Unresolved** first, then decide it; pressing the same answer there says so and records nothing. The export is also refused, with
the reason, when the code cannot be read at that commit: the inspection recorded no commit, it read
uncommitted changes, the repository has no folder on this machine or its folder is at another commit.
A new file that git does not track and the inspection did not read is not an uncommitted change here.
In an inspection saved by an older build that does not record which files the finder reviewed, every
finding a model wrote is held and needs its own decision, so a new inspection can be quicker.
Check out the inspected commit or inspect again, then export. An internal export is not checked again.
An earlier inspection is checked at its own commit. The repository's folder may stand at a newer one,
as long as it holds the earlier commit. A row held there refuses that export for good, because an
earlier inspection cannot be decided any more; the holds of the latest inspection stay as they are.

**Rows the engine threw out.** The engine drops some rows (for example a duplicate it folded away).
They are in no package. They appear in the tree under a node labelled "Thrown out by the engine", and the detail says why.
A batch decision does not apply to them. Put one back with **Put it back into review**, or confirm
the throw-out with **Confirm thrown out** (a reason is required), from the row's detail or from the
Engine Check.

**One cause per problem.** The engine writes a problem once at its clearest place and lists the
others as places, and the review shows every place as its own row. The causes are the **Fix**
entries of the client's Fix plan: one Fix is one cause and one change that clears a whole set of
problems. A Fix is in one repository: a cause found in several repositories is one Fix for each, and
each names the others by what they fix, with the code of the Fix beside it (**Same change in** on the Fix plan and in the tickets; the review screen does not show the link yet). Patterns
across services still shows the cause across repositories. A decision made on a Fix before it was
split reads on each of its parts. Rows of the same Fix sit in the same rule group. A row that does not share its group's
cause is an outlier. Tool rows (a linter's findings) share one cause per tool rule and join the
agent's row of the same family; every place stays its own row.

**Why it matters, for two readers.** The business reason ("what can go wrong for the product, its
data, its users or the people who work on it, and when it starts to matter") and the technical
reason ("what breaks and under what conditions") are separate texts, shown at the group node and,
for one place, as **Why it matters to the business (this place)**. Both are editable and the client
workbook reads the edited text.

**Possible false positive.** A flag on a row the engine itself has reasons to doubt. It is a review
aid for the operator and nothing else: it never hides, drops, merges or lowers a row, never changes
a severity, a kind, an escalation or a count, never holds an export; a client package carries
none of it. The reasons, in the screen's words (hover the chip or read the detail): **Group reviewer
doubts it**; **Calibration unsure**; **Test code only** (a secret committed in a test and a
fault of a rule about tests, such as a switched-off test, are never flagged for this); **Convention rule at medium or higher** (the model judged that the row departs
from a convention the codebase follows, and rated it medium or higher; a row from a deterministic
check is never flagged for this, even where it counts toward the departures); **Evidence not found**; **Severity from the rule minimum**; **Model only**
(only the model reported it, no deterministic check found the same place and its confidence is low; never on a linter's row);
**Finder unsure** (the agent finder marked it unsure; the model's own sentence follows). Some reasons
add the row's own sentence after the standard one. A flagged row stays a problem until the operator
rules it out. How often a flagged row turns out to be a real problem is not shown as a rate on the
row. The Engine Check measures it: the second look (below) reports "Real problems among rows ruled out
while flagged".

**Possible duplicate.** A hint that two causes (two Fix ids) each have a row within a few lines of
each other in one file, so the same flaw may have been written twice. The engine only proposes such
pairs; **a model then checks each candidate pair once per run** ("are these the same flaw written
twice?", on the **Duplicate check** model, Claude Sonnet 5.5 by default) and keeps only the pairs it
answered `same`, with its one-line reason. The review view reads the stored answers and makes no model call. With no answers (the check did not run or failed) no hint is
shown. The detail shows **Possible duplicate of** with the other cause's title and a **merge into**
button (key M, you give the reason). Like the false positive flag, it never hides or merges a row by
itself.

### The escalation line

The **Escalated** filter holds the places that most need a person's eyes. With it on, three
lines come in under the buttons: `Budget 300 of 300,000 lines at 1.0 per 1,000 (floor 20)` with a
**Change** button (opens the settings; key **S**), the places
`347 places escalated · 47 over budget (all unauthenticated reach or secret exposure at critical or high) · 1,212 places below the line`
and `You ticked "Needed me" at 120 of the 140 escalated places decided so far (86%)`. The budget counts
places and the buttons count rows: a place has one row for each rule it breaks, so the button can say
more.

- **The line.** A budget decides how many rows are above the line. A row past it for a reason that
  may exceed the budget is marked `ESC over`. The rows below the line are **candidates**: the group
  reviewer or the engine wanted them but the budget did not reach them. The **Below the line** filter shows them.
- **Danger before doubt.** The places escalated for a security reason (unauthenticated reach,
  authorization bypass, injection, secret exposure, cross-tenant access or data loss) take the
  budget first. The places escalated only for a doubt about the finding (conflicting verdicts,
  unverified evidence, a rule misfit and the like) take what is left. The order is
  yours only: no client file names it. A place marked held for a decision, rated high or critical,
  with one of those security reasons is always above the line, whatever the budget.
- **The detail** of an escalated row shows why it was escalated and the **Needed me: I needed to see
  this row** checkbox (disabled until the row is decided: "Decide the row first. Needed me records
  whether you needed to see it."). It is the reviewer's own note on whether the escalation was worth
  reading. It exists only for rows above the line; the workbook marks escalated places "Reviewed in
  person".
- **How the budget is set** is in the settings. Changing it re-marks the line from the stored
  candidates. It calls no model. A toast says, for example, "Budget is now 450. 103 candidates moved
  above the line. No model call was made."

### Engine Check

An **internal** quality control of the engine for the operator: one question per card, Yes or No.
It is **never in a client file**. The **Engine Check** filter shows the sampled rows and puts the
card of the row under the cursor beside the table, with a **QC** tag and the line "quality control of
the engine, internal only, never in a client export".

- **What is sampled.** The sample size is a setting (default 50; in the settings). The sample line
  reads `Sample 50 of this run's 27,900 unread rows (setting: 50)`, and "Allocated by unread share,
  at least 3 per category". When the per-category floor of 3 puts the sample above the setting the
  floor wins and the line says so: `180 cards: at least 3 from each of 60 categories, above your sample size of 50`.
  The allocation line (`Authorization 22 · Secret exposure 3 · ...`) shows which categories drew
  cards, with a hover text and a rate per category (rates under 10 cards say "indicative only").
- **Three kinds of card**, never mixed in one rate:
  1. **A kept row** (an unread row the engine reported): "Did the engine get this right?"
  2. **A thrown-out row** (chip "thrown out by the engine"): "Was the engine right to throw this
     out?" The sample takes 10 percent of the thrown-out rows, at least 5.
  3. **The second look** (chip "ruled out while flagged"): "Was it right to rule this out?" It draws
     from the rows the operator **ruled out while the engine had flagged them Possible false
     positive**, 20 percent of them, at least 3 (or all when fewer). It is built one ruling at a time:
     the draw is the same for the same run and rulings, a later ruling never takes a drawn card away
     and may add one. It stays on even when the sample size is 0. The header says "N of the M rows you
     ruled out while the engine flagged them are in a second look".
- **A card** shows two panels: "As the client would see it" (rule, severity, kind, place, headline,
  detail, fix, snippet) and "What the engine did" (Stage 1, Placed, Escalation, Collapsed from,
  Duplicate link, Outlier and Review flags; a thrown-out row adds "Thrown out" with the reason).
  Buttons: **Prev**, **Next**, **Yes (Y)**, **No (N)**. A Yes goes on to the next card. While an
  answer is being saved no other press is taken, and an answer in the first third of a second after
  the next card came up is not taken either (the app says so): it may be meant for the card before. A
  key held down answers one card only.
- **A No** on a kept row opens "What was wrong?" with the closed list, picked by digit **1** to **8**
  or Up, Down and Enter: Not a real issue; Wrong severity; Duplicate of another row; Should have
  been escalated; Should not have been escalated; Wrong grouping; Wording or fix wrong; Group summary
  does not describe this finding. Each opens its correction in place (mark a false positive, change
  the severity, merge into another row, escalate or take out of the queue, move to another rule group,
  edit wording or the group summary). **Every correction except escalate and take-out needs a
  reason**. **Commit the correction →** records it; **Leave uncorrected** leaves the card held.
  A No on a **thrown-out** card has one answer ("Thrown out, but a real problem") and offers **Put it
  back into review** (the row returns to review, held until decided) or **Confirm thrown out** (the
  engine was right; the row stays out of the client package; a reason is required). A No on a
  **second-look** card has one answer ("Ruled out, but a real problem"); its correction is **Keep it as
  a problem** (un-rule it, with a reason). A No on a second-look row is answered **only by un-ruling
  the row**: ruling it out again, an edit or a named correction does not answer it. If the engine
  cannot follow a merge chain, the second-look hold is kept.
- **A No holds the row from export** until something corrects it (a decision or edit made after the
  verdict, or the named correction). The card says so: "No: held from export until corrected". A No
  given on an earlier run that nothing has answered stands as "No from an earlier run, still
  uncorrected". When corrected: "No, corrected: the corrected version is what ships".
- **Rates.** One line per kind of card that drew cards: **Error rate among reported findings**,
  **Real problems among thrown-out findings** and **Real problems among rows ruled out while
  flagged**, each as `13% ± 12` with "(N of M checked)". The check cannot see problems the engine
  missed entirely, so these are rates among what was reported. The line **Verdicts N of M** counts
  answered cards. When all are in: "All verdicts are in." with a disabled **Engine Check report
  (operator only)** button (hover: "Operator only, never in a client export. The report has no
  download in this build yet.").
- **Empty and off.** "Engine Check is off: the sample size is 0, so no rows are drawn. Set a sample
  size in Settings to turn it on." with an **Open Settings** button; or "No rows to check in this
  run: the sample drew none."

### The settings

Everything here changes the project's review settings. While a run is in flight the settings are locked:
"A run is in flight, so these settings are locked until it finishes." A refused save shows a red
banner with the server's reason and the field keeps what was typed.

- **Stage models.** One select per stage. See §3b for what each does and the defaults. A change is
  saved the moment it is picked. The line under them reads "Models come from this project or a CLI
  flag, never the environment. The model per stage is recorded in the ledger and disclosed in the
  methodology section."
- **Finder.** **Agent (one model reviews each part)** or **Engine (rule by rule)**.
- **Escalation formula.** **Rate per 1,000 lines** and **Floor** (two number fields) and the line
  `Counted lines 300,000 → budget 300`. The budget is the larger of the floor and the rate times the
  counted lines per 1,000 (rounded up). An invalid value shows its hint in red ("The rate must be
  between 0 and N escalations per 1,000 lines."; "The floor must be a whole number between 0 and N.").
  **May exceed the budget** is a row of checkboxes, one per reason the engine may escalate past the
  budget. **Evidence unverified** is always ticked and cannot be unticked (a row with unverified
  evidence must always be decided). The note says: "Evidence unverified counts at any severity. The rest
  count at high or critical, the major problems." While the operator types, a sentence previews the effect ("103
  candidates would move above the line. Applying makes no model call."). **Apply** saves
  (hover when disabled shows why). **Enter** applies and **Esc** puts the field back to what is saved.
- **Engine Check, Sample size per run.** A whole number; **0 turns the sample off**; the hint reads "0
  turns the lane off; suggested N for early engagements. Enter saves, Esc reverts." A changed value
  shows "Not saved yet. Press Enter to save."

---

### Every word of the table

Point at a word in the table and it says what it means and what to do about it. This goes for the
heads **Kind**, **Stage 1** and **Stage 2**, for each cell under them, for each marker and for the
flags of a group. The sentence comes first. Under it you read what the AI reviewer wrote about this
row. With the keyboard, press Tab to reach the heads and the cells of the row you are on: the same
text shows in a small box. Esc closes the box.

A Stage 1 cell has two parts. `? low` means that the first AI reviewer is not sure the problem is real
and that the fix is little work. It does not mean a low severity. The severity has its own column.

An empty Stage 2 cell is no clean result. The second AI reviewer may have left no remark there or may
never have read the row. When it only gave the row another severity, the hover says so and the detail
shows both ratings. The engine puts rows on the list of rows to look at too, for example when the quoted
code was not found, so `ESC` does not always come from a reviewer.

The table has no **Confidence** column. When the confidence says more than the Stage 1 answer does,
you read it when you point at Stage 1.

The words `outlier in group`, `different object` and `a need for more code` ask for different things.
An **outlier in group** does not belong with its group for a reason not on the list, so you read the
remark. A **different object** is about another thing, such as another table or page, so you decide it
on its own. **A need for more code** means the answer lies in code the AI reviewers did not see, so you
open that code.

The words in this table are the ones the screen uses. The in-app assistant explains them with the
same sentences.

| Where | Word | What it means and what to do |
|---|---|---|
| Column head | `Kind` | What sort of row this is, for example a fault (Defect) or a place that departs from the standard used for its rule (Deviation). |
| Column head | `Stage 1` | What the first AI reviewer said about this place alone: if the problem is real (Y yes, N no, ? not sure) and then how much work the fix is. |
| Column head | `Stage 2` | Why a person should look at this row or how it differs from its group, as the second AI reviewer or the engine saw it. |
| Column head | `Confidence` | How sure the first AI reviewer or the engine is that the problem is real, which you see when you point at Stage 1. |
| Stage 1, first part | `Y` | The first AI reviewer says the problem is real, so decide what to do about it. |
| Stage 1, first part | `N` | The first AI reviewer says this is not a real problem, so read its reason and rule the row out if you agree. |
| Stage 1, first part | `?` | The first AI reviewer is not sure the problem is real, so read the code before you decide. |
| Stage 1, first part | `unread` | The first AI reviewer did not read this row, so judge it from the code yourself. |
| Stage 1, second part | `low` | Low is the work and not the severity, so expect a small fix. |
| Stage 1, second part | `medium` | Medium is the work and not the severity, so plan some time for the fix. |
| Stage 1, second part | `high` | High is the work and not the severity, so plan the fix as a task of its own. |
| Confidence | `high` | The review found no doubt that the problem is real, so start from that. |
| Confidence | `needs-review` | Something about this row is uncertain, for example because it is test code, so look at the code yourself. |
| Confidence | `disputed` | The row was reported but the first AI reviewer does not believe it, so check it before you confirm it. |
| Kind | `Defect` | This row reports a fault and not a matter of style, so decide if and when it is fixed. |
| Kind | `Deviation` | This place departs from the standard this inspection used for the rule, so decide if it should follow. |
| Kind | `Convention observed` | This tells what the codebase does and reports no fault, so there is nothing to fix here. |
| Kind | `No convention` | No single standard is set for this rule here, so choose one if it matters. |
| Kind | `Not assessed` | This check gave no answer, so do not read it as a clean result. |
| Kind | `Unspecified` | The engine did not say what sort of row this is, so judge it by its text. |
| Stage 2, why to look at it | `Unauthenticated reach` | Someone who is not signed in can reach this, so decide it first. |
| Stage 2, why to look at it | `Secret exposure` | A password, a key or another secret is exposed, so decide it early and have the secret replaced. |
| Stage 2, why to look at it | `Data loss` | This can delete or damage data, so decide it before the smaller problems. |
| Stage 2, why to look at it | `Cross-tenant access` | One customer can reach the data of another, so decide it before the smaller problems. |
| Stage 2, why to look at it | `Authorization bypass` | Someone can do more than their role allows, so look for the permission check that is missing. |
| Stage 2, why to look at it | `Injection` | Text from outside can run as a command or a query, so check where that text comes from. |
| Stage 2, why to look at it | `Conflicting verdicts` | Two judgments of this row do not agree, for example on its severity, so read the reason and decide which one is right. |
| Stage 2, why to look at it | `A likely false alarm at high severity` | It sounds serious but may be a false alarm, so check that it is real before you confirm it. |
| Stage 2, why to look at it | `An outlier in its group` | It differs from its group in a way a person should judge, so decide this row on its own. |
| Stage 2, why to look at it | `A rule misfit` | The rule does not suit what was found here, so rule this row out unless it shows a problem that no other row has. |
| Stage 2, why to look at it | `Unverified evidence` | The quoted code was not found in the file, so open the file before you decide. |
| Stage 2, why to look at it | `A need for more code` | The answer lies in code the AI reviewers did not see, so open that code before you decide. |
| Stage 2, differs from its group | `Severity raise held` | The first AI reviewer wanted a higher severity but the old one was kept, so check which one is right. |
| Stage 2, differs from its group | `Different object` | It is about another thing than the rest of its group, for example another table or page, so decide it on its own. |
| Stage 2, differs from its group | `Different construct` | The code is written another way than in the rest of its group, so check that the same fix works here. |
| Stage 2, differs from its group | `Only site in file` | It is the only row of its group in this file, so look at the file before you decide it with the group. |
| Stage 2, differs from its group | `Outlier in group` | It does not belong with its group for a reason not on this list, so read the reviewer's own words and decide it alone. |
| Stage 2, differs from its group | `Precondition added` | The explanation adds a condition that the code does not show, so check if that condition is true. |
| Stage 2, differs from its group | `Unverified name` | The names in the explanation and in the code do not match, so check them before you trust the text. |
| Stage 2, differs from its group | `Fix not grounded` | The fix names something that is not in the code, so correct the fix before a client reads it. |
| Stage 2, differs from its group | `Contradiction` | The fix asks for something the explanation says is already done, so correct one of the two. |
| Stage 2, differs from its group | `Evidence unverified` | The quoted code was not found in the file, so check this row before you decide its group. |
| Stage 2, differs from its group | `In test code` | It is in test code and not in the app itself, so decide if it matters at all. |
| Stage 2, differs from its group | `Could be intentional` | Someone may have written it this way on purpose, so find out before you confirm it. |
| Stage 2, differs from its group | `Wording flag` | The text tells how the problem was found and not what is wrong, so reword it before a client reads it. |
| Stage 2, empty cell | `(empty)` | The second AI reviewer left no remark in this column or did not read the row, so judge it by the rest of the row and the code. |
| Stage 2, empty cell | `(empty, another severity in the detail)` | The second AI reviewer gave another severity than the first AI reviewer, so open the row and compare the two ratings. |
| Marker | `held` | This row stops the export, so decide it before you make the package. |
| Marker | `Check open` | How severe this row is depends on a check nobody has made yet, so make it and write the answer here. |
| Marker | `Possible false positive` | There is a reason to doubt this row, so check that it is real before you confirm it. |
| Marker | `ESC` | This row is on the list of rows a person should look at, so decide the rows with this mark first. |
| Marker | `candidate` | This row is worth a look but the list of rows to look at was full without it, so take it after those. |
| Marker | `over` | The list of rows to look at was full but this place may not be left out, so decide it with the others on the list. |
| Marker | `outlier` | Something sets this row apart from its group and a group decision can leave it out, so decide it on its own. |
| Marker | `new since` | This row came after you decided its group, so it needs a decision of its own. |
| Marker | `stale` | An earlier decision or edit no longer fits this row, so apply it again, discard it or decide anew. |
| Marker | `moved` | The code of this row changed place since the earlier inspection, so check that it still shows the problem. |
| Marker | `Possible duplicate` | It may be the same problem as another row, so compare the two before you decide both. |
| Marker | `carried` | Another row at this place covers this rule, so decide it there unless you want to decide this rule alone. |
| Marker | `edited` | Someone changed a text or a value of this row by hand, so open it to see what changed. |
| Marker | `also match` | Other rules found something at this place too, so a decision here can cover them as well. |
| Marker | `added` | Someone added this row by hand because the engine did not report it, so decide it like any other row. |
| Why a row is held | `junk text` | The text of this row is broken or empty, so correct it or rule the row out. |
| Why a row is held | `evidence unverified` | The quoted code was not found near this line, so open the file and decide if the problem is there. |
| Why a row is held | `put back after the engine threw it out, no decision` | You put this row back after the engine threw it out, so now decide it. |
| Why a row is held | `split out of a ruled-out problem, no decision` | This row was split from a problem you ruled out, so it needs a decision of its own. |
| Why a row is held | `a part of its check is missing` | The check of this row was saved or taken back only in part, so open the row and finish it. |
| Why a row is held | `merged with no decision record` | This row is merged into another but nobody gave a reason, so confirm the merge or undo it. |
| Why a row is held | `Engine Check said No, no correction yet` | You said No to this row in the Engine Check, so correct it or decide it. |
| Why a row is held | `critical, no decision` | This row is critical and has no decision yet, so decide it before you export. |
| Why a row is held | `high, no decision` | This row is rated high and has no decision yet, so decide it before you export. |
| Why a row is held | `the finder was unsure, no decision` | Something about this row is uncertain, for example because it is test code, so read the code and decide. |
| Flag on a text | `The summary does not name a place that differs` | The place named here differs from its group and the summary does not say so, so open that row and decide it on its own. |
| Flag on a text | `The summary gives a count that the inspection does not have` | The number in the summary is not the number of rows, so trust the rows and correct the summary. |
| Flag on a text | `The group review of this rule could be read only in part: some of what it said is missing` | Part of the second AI reviewer's answer was lost, so read the rows of this rule yourself. |
| Flag on a text | `The explanation adds a condition that the finding does not state` | The explanation adds a condition that the finding does not have, so check the code and correct the explanation. |
| Flag on a text | `The explanation leaves out a name that the finding states` | The finding names something that the explanation leaves out, so check that both are about the same code. |
| Flag on a text | `The fix names something that was not found in the code` | The fix names something that is not in the code, so correct the fix before a client reads it. |
| Flag on a text | `The fix asks for something that the explanation says is already done` | The fix asks for something the explanation says is already done, so correct one of the two. |
| Flag on a text | `The fix says how the problem was found and not what to change` | The fix tells how the problem was found, so write what to change in its place. |
| Flag on a text | `The text starts with a stand-in word` | The text looks unfinished, so read it and rewrite it if something is missing. |
| Flag on a text | `The explanation calls the finding a stand-in` | The explanation calls this row a stand-in, so check that there is a real problem. |
| Flag on a text | `The summary (or another text) says how the problem was found` | This text tells how the problem was found, so reword it or the client package leaves it out. |
| Flag on a text | `The summary (or another text) cannot be shown to a client` | This text is broken or empty, so write it anew or the client package leaves it out. |

## 3b. The finder: agent or engine, and the stage models

An inspection first has to **find** problems, then **review** them. The finder is the part that
finds. Camerata has two.

| | Engine finder | Agent finder |
|---|---|---|
| Setting word | **Engine (rule by rule)** | **Agent (one model reviews each part)** |
| How it works | The scan passes check the code rule by rule (batches of rules over chunks of code), then the calibration model (stage 1) rates each problem. | The code is cut into **pieces**. One model agent reads each piece in a small **review room** with the selected rules as its **checklist** and writes its problems as files. |
| Which models | The **Scan model** and **Calibration (stage 1)**. | The **Finder model**. The scan passes, the alternatives stage and calibration are replaced by it. |
| Coverage | Recorded in the scan ledger. | From the **tool trace** only (what the agent actually read). |
| Current default | Opt in per project. | **Yes.** A new project starts on Agent (`ProjectFinder` defaults to Agent), and so does a project saved before the setting existed, with the note "This project was saved before the finder setting existed, so it now opens on the Agent finder." under the Finder row until a finder is picked. Also the command line default (`--finder agent`). |

Everything after the finder is the same for both: the possible-duplicate check, the group reviewer
(stage 2), the fix stage, the review screen, the release gate and the package.

### How to choose it

- **In the app:** open **Review** (§3a), then the **Settings** tab (key `5`) and pick **Finder**:
  **Agent (one model reviews each part)** or **Engine (rule by rule)**. The row's note reads "agent:
  one model reviews each part; engine: rule by rule". The choice is saved on the project the moment it
  is picked, and it can be changed only while no run is in flight. The **Review** button appears once a
  scan has produced a result. A deterministic-only scan (untick **AI architectural review**) calls no
  model, so it can be used to get to the Review screen before the first paid scan.
- **On the command line:** `camerata inspect` (the default finder is `agent`; `--finder engine` picks the scan passes instead). `--finder-model
  <ID>` sets its model. The command line refuses `--finder agent` together with `--consensus`, and
  refuses an incremental re-inspection ("--finder agent needs a full inspection ... Pass --full"), so
  add `--full` when an earlier inspection of the same code exists. The app does not show that refusal
  and needs no action: **an Agent run is always a full run.** The app reads the stored baseline only for
  the Engine finder (`uses_prior_manifest`), so an Agent scan reviews every file whether or not
  **Full scan** is ticked. `--finder-force-pieces K` is for internal runs only.
- A saved run keeps the finder it started with: a resume prints "The finder stays on agent, the one
  this run started with." even if the project's setting changed since.

### What the agent finder does

1. **Pieces.** The code is cut by folder, in path order, so the same code gives the same cut every
   time. A piece aims for about 6,000 lines (240,000 bytes of files the model may see). A repository
   at or a little over that size is one piece; a larger one is several. Today the unit is one
   repository (a piece never crosses a repository). A repository up to 1.25 times the target stays one
   piece; a last piece of one or two files is merged into the one before it.
2. **The review room.** Each piece gets a small in-memory file tree: the piece's files plus some
   context files around them (a file tree, a list of neighbours; at most 30 percent of the piece's
   bytes), all read-only, and the checklist. The agent has six tools: **Read**, **Glob**, **Grep**,
   **LS**, **Write** and **Edit**. Write and Edit touch only the output folder `_camerata/out/` (Edit
   changes a file the agent already wrote there, once, and only if the text it replaces occurs exactly
   once). A path that is not in the room does not exist for it. There is no shell and no network.
   On the command line backend, a piece whose agent named a path outside its room does not count as
   reviewed. It is started again by itself, once, in a fresh room, unless you stopped the run or the
   spend limit is reached. Nothing of the first attempt is used, its cost counts, and the run's
   record says that it was discarded and why. If the second attempt does the same, the piece is a
   failed part. On every backend, a piece whose list of problems cannot be read, not even after the
   agent was asked once to write it again, is started again the same way, and so is the look at the
   joints between the pieces. A piece gets one such second attempt altogether, so what it can cost
   has a limit. If the second attempt does not end as a reviewed piece either, or may not start, the
   piece is a failed part. The report then keeps the problems of the attempt that named more of them,
   or of the first when both named as many, and says how many the other one had named.
   When the second attempt named a path outside its room, only that is said, because nothing of it is
   used.
3. **The rules checklist.** The rules the operator selected for this repository (routed by the rules'
   own "applies to" scopes, the project's chosen option for a multi-option rule) become the agent's
   checklist (`checklist.md`). For every rule the agent must give one of four answers: **problems**
   (with the places), **clean**, **not applicable** or **not a problem here** (one place and one
   sentence: the letter of the rule is not met, but it is harmless there; it makes no row). A rule
   with no usable answer is asked about once more; one that still has none is recorded as not
   completed for that unit and is never shown as clean. A rule that every piece judged not applicable
   or harmless is never recorded as verified clean either.
4. **Problems.** The agent writes each problem as JSON with: path, line, end line, severity, title,
   the code, what is wrong, why it matters technically, why it matters to the client's business, the
   fix, `sure` (yes or **unsure**, with one sentence saying what the code it could see does not settle),
   effort and a short label. When one thing is wrong in several places it writes it once and lists the
   other places, and the review shows each place as its own row. A problem that cites no rule keeps an
   id that starts with `AI-` and its label; rule fit may then put it under a library rule (§11a, "Findings the finder named itself: rule fit and rule candidates"). A row from the agent keeps the model's own severity (see the severity line in §3a).
5. **Coverage is read from the tool trace only.** For every file of the piece the engine records what
   the agent really did: **read in full**, **read in part** (the line ranges) or **not reviewed**. A
   file the agent did not read in full is **sent again once** (the engine shows it to the model in a
   follow-up and proves from the transport that the whole text was sent). A file still unread after
   that is reported as not reviewed, with the reason, on the **Not checked** sheet. Nothing the model
   says about its own work changes a state: its own `unread.json` list is only compared to the trace.
   A step that did not finish reviewed nothing.
6. **Joints (large code).** A repository cut into two or more pieces gets one more agent call, the
   **joints** call. It is given every piece's card, every lead (a thing an agent noticed but could not
   settle inside its piece) and the list of problems already reported, and it reviews only what shows
   **across** the parts. Code checks that every lead is answered either by an existing problem or by
   a new one. A lead with no answer becomes a problem that needs a decision, so a lead is never
   dropped in silence.
7. **The repair turn.** When a piece's output cannot be used (a malformed file or a field that is not
   allowed), the agent gets **one repair turn** with the reasons. The
   joints call gets one too. A second failure makes that part a failed part (below).
8. **Secrets never reach the model.** Every file is passed through the secret redactor before it goes
   into a room, and every request body is redacted again, so a secret the model echoes in a tool call
   is gone from the next request. **The finder writes a credential line as its variable name only**:
   for a line that holds a credential, the `code` field is only the variable or key name, stopping
   before the `=` or `:` (for example `STRIPE_SECRET_KEY`). With several credential lines it is the first name only
   and the others go in `places`. For a key with no name (a PEM block or a key inline in code), it
   is the part of the line before the value. It still reports the problem. The finder also writes no
   step-by-step exploit instructions, working attack payloads or ready-to-run attack code.
9. **Isolation.** A client's own `.claude/`, `CLAUDE.md` and `.mcp.json` are **reviewed as plain
   files and never loaded**. On the API transport the tool list is closed and every tool reads the
   in-memory room, never the disk. On the command line transport (internal runs only) the room is
   written under the run's state folder, never inside a repository; the session runs with the room as
   its working directory, loads the project's settings only (`--setting-sources project`), and
   `CLAUDE_CODE_DISABLE_CLAUDE_MDS=1` is set so no instruction file is discovered at all. A client
   engagement is refused on the command line transport before a room is written. A tool name the
   model invents is answered with a refusal and does nothing.
10. **Limits.** Pieces run three at a time on the API and one at a time on the command line. Each
    piece has a turn limit, a time limit, its own spend ceiling and a context guard (it stops before a
    request would fill more than 90 percent of the model's context window). A piece that hits one
    fails and is retried by **Run what remains**; a piece that stopped for a cause that would repeat
    (the turn limit, its own ceiling, a reply cut off twice, a full context window, a request too large
    or a provider that did not answer in time) is run again in two halves, and so is a piece the model
    refused. A single file the model refused is asked for once more at each press. Paid turns are always counted: a failure after a request was sent still
    records what that request cost.

The agent finder reviews with the rules as a checklist, so it needs the rules the operator selected,
as the engine finder does.

### The rule index (experimental, off by default)

The **Rule index** row sits under **Finder model** in the project's Inspection settings ("Finder and
models", on the inspection start screen, in Settings > This project and in Review > Settings). It is
shown for the Agent finder only and offers two choices: **Off (the whole checklist)**, which is
the default, or **On (experimental: an index, each rule opened when relevant)**. The choice is saved on the project the
moment it is picked, like the other rows. On the command line, `camerata inspect --finder-rule-index`
turns it on for that run (and for a resume of it).

- **Off** is the agent finder exactly as described above: every rule's full text is in the checklist.
- **On**, the checklist is a short index instead, one entry per rule with its id, title, its stacks,
  the file that holds its text and when it applies (shown only when the rule has its own line saying
  so). A long entry goes on over indented lines. Each rule's full text (its directive, severity and options) is a
  file of its own in the review room, `_camerata/rules/<rule id>.md`, which the agent opens when the
  rule matters for the code it read. The answers are the same four. A **problems**, **clean** or
  **not a problem here** answer counts only when the tool trace shows the agent read that rule's
  whole file (a read of its first line only does not count); otherwise the rule is asked about once more, naming the file, and a rule still unopened after
  that is recorded as not completed for that unit, never as clean. A **not applicable** answer may come
  from the index line alone, with its one sentence saying what is absent.
- If the agent asks for a rule's text it cannot get (a rule that is not on that part's list, or a
  rule file that returned nothing), the run's notes name the part and the file. A problem the
  agent ties to a rule that is not in the inspection's rules is kept under its own label, never
  under that rule.
- A line the agent could not read whole (over 2,000 characters, which a long "when it applies" or a
  project's own rule can have) is wrapped onto shorter lines, in the index, in each rule's file and
  in the whole checklist, so no answer rests on rule text the agent was shown cut. If a part's room
  still could not take the rule files, that part uses the whole checklist instead, and the run's
  notes say so.
- With it on, `camerata inspect --plan-only` sizes each part as the index plus every rule's file,
  the most rule text a part can be given, so the plan stays an upper bound.

It is experimental: it aims to use fewer tokens per piece, and it stays off by default until graded
runs show it finds as much as the whole checklist does. Until then it is for your own development
only. On a client engagement the row refuses **On**, and an inspection or a resume with it on is
refused before anything is read, with the reason: "This is a client engagement, so the agent
finder's rule index is refused ...". On the command line `--finder-rule-index` needs `--internal`
and `--finder agent`.

An inspection keeps the setting it started with: if you change the row while an inspection is
unfinished, **Run what remains** still reviews the rest the way it started and notes "The rule index
stays off, the setting this run started with." (or on). An inspection on the Engine finder gets no
such note, since the engine never reads a checklist.

If **Run what remains** is refused because the inspection is now a client engagement and the
inspection started with the rule index on, the message says the run keeps the rule index it started
with: "The run being resumed keeps the rule index it started with (on). Start a new inspection with
Rule index Off, or turn off Client engagement if this is your own development and not client work."
Turning the row Off does not change an inspection already started. On the command line the advice
is to start a new run without `--finder-rule-index`, or with `--internal`. The advice about the
backend and the models is shown only when a model is what was refused, on screen as well: the banner
shows the rule index refusal with no sentence after it.

With it on, the run's ledger holds a rule index entry for each repository, beside the finder's
coverage: the rules asked, the not applicable answers and how many of those came from the index
line alone, the figure graded runs judge the index on.

### The estimate with the agent finder

With the agent finder on, the pre-scan estimate is the finder stage, the group review, the rule fit
judge, the duplicate check and the fix stage, added up, and a line under the figure gives each one:
"Finder stage about $4.20, group review about $0.40, rule fit judge about $0.30, duplicate check
about $0.50, fix stage about $0.60." A line under it names the fix stage's model: "Fix stage on
Claude Haiku 5.5." The server resolves that model from the same settings the inspection runs with:
the Fix model setting when one is set; else Haiku 5.5 while the `fix_on_haiku` efficiency measure
is on (the default); else the calibration model, else the scan model. The estimate names and prices
the model the server reports, so the figure changes with the setting. A fix model the app cannot
price is named as not priced, never counted as free. If the server does not report the fix model,
the screen says the model is unknown and prices no fix stage rather than guessing. With several repositories, each has a line of its own with its
share and its pieces. The finder stage is built from the number of pieces and the counted lines in
them (the same lines `camerata count` reports: blank lines are left out, so a repository has one size
everywhere in the app), and it is an estimate, not a quote. The stages after the finder are priced
from the same plan the way the engine finder's figure prices them: the problems a run of that size
usually finds, at each stage's model and effort. The rule fit judge and the duplicate check run on
the project's **Rule fit model** and **Duplicate check model**. When a duplicated code rule is
ticked, its clone judge is counted too, two small calls for each repository. The screen, the
pre-flight, the command line and a saved inspection's offer read one figure for one run (with the
engine finder the screen can be a few cents lower, see point 8 below).
A stage the app cannot price (its model has no list price, or a repository's rules are not
chosen yet) is named as not in the figure, never counted as free, and the screen, the pre-flight
and the command line then say "at least". The app shows the basis under the
figure: "At API prices. The finder stage is not batched: each piece is a live conversation." The
command line's pre-flight prints the whole figure ("finder: agent. Estimated cost: about $6.00.
The finder stage is about $4.20, most likely between $2.52 and $7.56; the group review about
$0.40, the rule fit judge about $0.30, the duplicate check about $0.50, the fix stage about
$0.60"). It prices the rule fit judge and the duplicate check from the problems a run of that size
usually finds, one invented id for the rule fit judge per problem (with the check of the rules it
names and a small share of second calls) and, for the duplicate check, what
recorded inspections needed, at each stage's own model. Its range is the finder stage's. The
finder stage is priced for the Finder
model picked: recorded inspections show how many tokens a piece uses for each 1,000 counted lines and for the
piece itself, and those tokens are priced at that model's API prices, so the figure changes with the
model. When few recorded inspections used the model, the figure is fitted on the inspections of every
model and says why it is less certain ("Less certain for this model: few recorded inspections used it,
so the figure is fitted on the recorded inspections of every model."). A model the registry has no
prices for is priced at the default Finder model's prices, and one sentence says both ("No prices are
known for <model> and few recorded inspections used it, so this figure is less certain: it is fitted
on the recorded inspections of every model and priced at the default Finder model's API prices."). The
command line prints the same sentences. The finder stage is not
batched: every piece is a live conversation, so `--batch` does not apply to it (the command line
says so).

### The group reviewer (stage 2)

After the finder (and, on the engine finder, calibration), the group reviewer reads each rule's
problems together. It is **one structured call per rule** (a rule with over 150 members is read in
chunks cut along its rule group hints, plus one short rule-level summary call). On a batch run on the
API it runs as a Message Batch; otherwise the calls run in real time, in parallel. Its default model is
Opus 5.5. It is offered the rule groups that the engine's first grouping pass made as **hints**, and may
keep, merge or split them. It does **not** decide what is a duplicate (the duplicate check does) and
does **not** build Patterns across services. A **Fix** is made afterwards, from the rule groups: rule groups
whose places are equal, or whose places sit inside another's, become one Fix. What it **decides**, and
writes into the review:

- **The summary** the operator reads at the rule's node.
- **The causes**: it sorts the members into rule groups by shared cause. Each has a
  label, a cause, a summary and the two why texts (business and technical).
- **The outliers**: places that do not belong with the rest, each with one reason from a closed list
  (the list on the outlier marker in §3a).
- **The escalation picks**: the places the architect should read in person, each with one reason
  from a closed list (unauthenticated reach, secret exposure, data loss, cross-tenant access,
  authorization bypass, injection, conflicting verdicts, a likely false alarm at high severity, an
  outlier in its group, a rule misfit, unverified evidence, a need for more code) and a rank and a
  sentence. **The escalation line and budget** then decide how many reach the queue: by default 1
  place per 1,000 counted lines with a floor of 20 (**Escalation formula** in the settings, or
  `--escalation-rate` and `--escalation-floor`). The severe reasons go past the budget (see the "May
  exceed the budget" checkboxes), and so does any place with unverified evidence.
- **The reasons**: every disagreement with stage 1 (it can disagree on severity or on whether the
  problem is real) is stored **beside** stage 1's answer, with its reason.

What it **never** does: it never removes a place (every member index is in exactly one rule group; an
index the reply leaves out lands in the rule's "unplaced" rule group and is named in the ledger, and an
index the reply invents is counted and ignored); it never overwrites stage 1's answer; and it never
writes a count (the numbers shown come from the tree, and a number the prose states is checked
against it). Its reply schema is closed: a field with no home is refused. A reply the engine turns
down is asked for once more.

**Reply tolerances.** The reviewer's reply is a JSON object, and the engine reads it generously
before it gives up. Added **2026-11-18**: (1) a stray colon after a reason value, as in
`"reason": "needs_more_code": "", "rank": 2`, is repaired, but only when the reply did not parse and
only for the known escalation and outlier reason names; (2) a **lone rule group** that leaves out
`members` holds every index of its part (every index of the chunk, on a chunked rule); two or more
rule groups still need members. Already read: JSON inside a code fence or prose; when several objects
appear the last whole one counts (a valid object followed by a malformed correction is refused, never
read as the stale first one); an escalation with no rank keeps the engine's order. A reply that is
still not usable after the last try is a failed part, with a reason that says where the JSON broke.

A reply that is not in the right form is asked for again, at most twice. From the second reply on, a rule
group or an outlier that cannot be read is left out and the rest counts; the rule then carries a flag such
as "The group review of this rule could be read only in part: 3 places stay as they were grouped before".
When remarks about single places were lost, the flag names up to five of the places and counts the
others, so you can look at them yourself. A business or technical reason that cannot be read is left out
in the same way, and its rule group stays.
An escalation or a disagreement is never left out: when one cannot be read, or stands in the wrong list,
the whole reply is refused, and after the last try the rule is a part that failed and the inspection is
incomplete.

### The stage models (the settings of the table)

Every model the engine calls can be set on the project, one row each, in **Review > Settings >
Stage models**. Each row is a select; a change saves at once. The first option of a row that has a
run-time default is **(not set)**, which clears the project's setting so the default applies. The
default is **not** written into the project, so a change in the built-in default is picked up
automatically.

| Row | What it does | Built-in default | (not set) |
|---|---|---|---|
| **Scan model** | The engine finder's scan passes. With the agent finder it is not used for finding. | Claude Sonnet 5.5 | no (always set) |
| **Calibration (stage 1)** | Rates each place: real or not, severity, effort, a reason. Note: "per site, batched". Engine finder only. | Claude Opus 5.5 | no |
| **Group review (stage 2)** | The group reviewer above. Note: "one call per rule, in real time". | Claude Opus 5.5 | no |
| **Fix model** | Writes the fix for each problem after review. | Claude Haiku 5.5 (or the calibration model when the `fix_on_haiku` measure is off) | yes |
| **Finder model** | The agent finder's model. Note: "used when the finder is agent". | Claude Opus 5.5 | yes: "not set: Claude Opus 5.5" |
| **Rule fit model** | The rule fit judge: for each finding the finder named itself, is it what one library rule describes? It names a rule, then checks that rule's full text. A fit moves the finding under that rule; no fit leaves it as found and lists its name as a rule candidate (§11a, "Findings the finder named itself: rule fit and rule candidates"). Effort is fixed at medium. | Claude Sonnet 5.5 | yes: "not set: Claude Sonnet 5.5" |
| **Duplicate check** | The model that checks each candidate pair of problems for the Possible duplicate hint (is it the same flaw written twice?). | Claude Sonnet 5.5 | yes: "not set: Claude Sonnet 5.5" |
| **Clone judge** | The duplicate-code checker, which judges code the clone rules flagged. It runs only when a clone rule is selected. | The project's fast model band (Claude Haiku 5.5 unless changed) | yes: "not set: the project's fast tier model" |
| **Chat model** | The in-app assistant while this project is open (§8), including **Ask** on a row. The chat box's model select shows this row and a pick there saves it here. **Router (picks a model per question)** is a choice of its own: the chat asks the router and does not use the app's chat model. In a client engagement it must be an Anthropic model like every other row. | The app's **Chat assistant model**, else Claude Sonnet 5.5 | yes: "not set: the app's chat model" |

(The **Finder** row sits below the stage rows and the models note. It is the agent or engine choice, not a model.)

**Precedence (where a model comes from).** In this order: (1) a command line flag
(`--model`, `--calibration-model`, `--group-review-model`, `--fix-model`, `--finder-model`,
`--dup-check-model`, `--rule-fit-model`, `--clone-judge-model`), then (2) the project's setting, then (3) the built-in
default. **Never the environment**: no environment variable and no `.env` file picks a model. In the
app there are no flags, so the project's setting, else the default. A model the operator picks per
run on the scan screen (the **Audit model** and **Calibration model** selects) wins over the project
default for that run only. A resumed run keeps the group review model it started on.

**The client lock.** A client engagement (the default for a project, **Client engagement** in the
project's Settings) runs **only Anthropic models on the Anthropic API**. A model id counts as an
Anthropic API model when it starts with `claude-` and has no `/` or `:`. Before any file is read or
any model is called, the engine lists **every model the run will call** (the scan, calibration,
group review, fix, the rule fit judge, duplicate check, the finder when it is the agent finder, the deep tier when it is
on and the clone judge always) and refuses the run if the backend is the CLI or any one of them is
not an Anthropic model. The refusal names each one ("group review is set to `...`") and ends
"Nothing was read and no model was called." The lock decides by the id's shape, not by a lookup, so an
OpenRouter id cannot slip through when a model list is empty.

**How to run a project with Opus 5.5 as the finder and the group reviewer.**

1. Project **Settings** (nav): **Backend** is **API**, the Anthropic API key is saved and **Client
   engagement** can stay on (Opus 5.5 is an Anthropic model).
2. **Review** (after any scan result) > **Settings** tab.
3. **Finder**: choose **Agent (one model reviews each part)**.
4. **Finder model**: choose **Claude Opus 5.5**.
5. **Group review (stage 2)**: choose **Claude Opus 5.5**.
6. Leave **Calibration** alone: the agent finder does not call it, but on a client engagement it is
   still checked by the client lock and the price check, so it must still be a Claude model. It also
   becomes the fix model when the `fix_on_haiku` measure is off. Leave the rest on their defaults.
7. **Full scan** makes no difference to the Agent finder: an Agent run always reviews every file (the
   baseline the app keeps after a scan is read only by the Engine finder).
8. Set a **Spend limit (USD)**. A client inspection does not start without one (§3c step 4). An
   internal session may leave it blank; the run then goes to completion with no Cost panel.
9. Run the scan (§3c).

**The same run for an internal session (the operator's own development).** Project **Settings**:
**Backend** CLI and **Client engagement** off. Pieces run one at a time on the CLI, so it is slower.
Claude Code must be new enough for the models a run calls (a model such as `claude-fable-5-2` needs 2.1.290 or newer; see §22). The built-in defaults are Opus 5.5 and Sonnet 5.5.
Then Review > Settings: **Finder** Agent, **Finder model** and **Group review (stage 2)** Claude Opus
5.5 and run.

On the command line the same run is `camerata inspect --repo <PATH> --client "<CLIENT>" --finder agent
--finder-model claude-opus-5-5 --group-review-model claude-opus-5-5 --full --export <OUT.zip>`. With
`--backend cli` it is for internal runs only (add `--internal`).

---

## 3c. Running a scan: the estimate, the spend limit, the live cost, run to completion

This is the order of a paid run, with every control the scan screen shows.

**1. Set up before the scan.**

- **Backend** (project Settings): **API** with an Anthropic key for client work (§0). A client
  engagement refuses the CLI backend and any non-Anthropic model before any file is read (§3b).
- **Client name** (a field above the cost estimate on the scan screen, placeholder "Required before
  export"; saved with the project when the operator leaves the field; "Client name saved." toast).
  The export is refused without it (§11a).
- **Finder** and the stage models: §3b.
- **Rules**: tick the rules to check (§3). The finder reviews only the selected rules.

**2. The scan settings** (under the heading that starts "Step 2" and ends "audit the code against your selected rules (optional)"):

| Control | What it does |
|---|---|
| **Audit model** | The model for the scan passes of this run (hint: "Faster models finish sooner; stronger models catch more."). Wins over the project's Audit model for this run only. |
| **Calibration model** | The model for stage 1 of this run ("Recalibrates severity + flags low-confidence findings. Default = the scan model; pick a stronger one for cheap-scan-plus-smart-verify."). Also wins for this run only. Not used by the agent finder. |
| **What to scan** | Two checkboxes, both on by default: **AI architectural review** and **Deterministic scans (floor + linters)**. Untick AI for a free, token-free pass. At least one must be ticked; unticking both runs both. With **Checks to run** on **Deterministic checks only** no key is needed: the run calls no model, plans no AI review part, ends complete and its package exports. |
| **Scan mode** | A select: **Default (batch on the API backend, else parallel)**, **Parallel (real time)**, **Sequential (real time, slower, gentlest)**, **Background job (walk away, default mode)** or **Batch (50% off, async, API key required)**. The app picks for the scan's size and marks it "✓ auto-selected for this scan's size": Background job for more than one repo or more than 150 files, otherwise Default. The agent finder is not batched (each piece is a live conversation). |
| **Full scan** | Tick **Re-scan every file (ignore the incremental cache)**. Off by default: a re-scan sends only files changed since the last scan and reuses the rest. The first scan is full regardless. It has no effect when the finder is Agent: an Agent run always reviews every file. |
| **Spend limit (USD)** | Required for a client inspection; optional when **Client engagement** is off, where blank is "no limit". See step 4. A value that is not a positive amount is refused with "The spend limit "x" is not a positive dollar amount. Enter a number such as 25, or clear the field for no limit." A leading `$` and thousands commas are accepted. The pre-flight (step 3a) suggests a limit. |
| **Deep security review (opt-in)** | Adds about three extra whole-repo passes (SOC-2 gap analysis, deep security audit, threat model). The most expensive option; advisory only (§11). |

**Inspect code against selected rules** (the button at the rules table) opens the pre-flight (step
3a); **Start inspection** in the pre-flight sends the inspection, and the button then shows
"Inspecting..." while it runs. With no rule ticked a toast says "Select at least one rule (tick its
checkbox) to inspect against."

**3a. The pre-flight before Start.** The panel headed **Pre-flight** shows what
`camerata inspect --plan-only` prints for the same inspection, worked out by the server with no model
call (the one credential it looks at is whether an Anthropic API key is saved, never its value): the lines and the files admitted, each repo's files left out by reason,
the projected cost (projected, API prices), the suggested spend limit, the spend limit the run would go under and every
warning (a file over the read limit is one). **The plan as the command line prints it** opens the full
text. The suggested limit is 1.5 times the larger of the run's projection and the lowest limit the check
accepts, rounded up to the cent and never under one cent, so typing it into **Spend limit** never gets the
refusal "The lowest limit this run accepts is". When a model the run uses has no list price, no limit
can be enforced, so the panel says "Suggested spend limit: none, because" and names the model without
showing a figure. (`camerata count --estimate` keeps its own figure, 1.5 times its full-scan estimate, which is
on the earlier engine's basis and which the check may not accept.) **Start inspection** is off while the
pre-flight is worked out and when the server says the start would be refused, with the reason shown in
the panel:

- a client inspection with a blank spend limit: "This client inspection did not start: it needs a
  spend limit. Enter a spend limit above zero in US dollars (the pre-flight suggests one), then start
  again. Nothing was read and no model was called."
- a spend limit under the projection, refused as the command line refuses it: "This inspection did not
  start. The pre-flight says a real run would refuse to go on: the spend limit is under the
  projection..." followed by the amount a limit must reach.
- no Anthropic API key saved, on a project whose Backend is **API** with the AI review on: "This
  inspection needs an Anthropic API key and none is saved. Add the Anthropic API key in Settings,
  then start again. Nothing was sent to a model." The panel shows the **Go to the Anthropic API key**
  button under it: it opens Settings with the **Anthropic API Key** row in view and its field ready
  to type in. Paste the key and press **Save**; press **Inspect** again and the pre-flight no longer
  names it. A project on **CLI** needs no key, and neither does a run with the AI review off.

While the pre-flight is worked out the panel says "Working out the pre-flight... Start is off until it
is ready." Changing a run choice (the checks, the mode, Full inspection, the spend limit or Deep) or the
ticked rules makes the pre-flight an old one. The panel stays and says so ("The spend limit changed. Work out the
pre-flight again before you start."), and **Start inspection** is off, so the inspection sent is always
the one the pre-flight was shown for. Press **Work out the pre-flight again** in the panel: it takes the
choices and the ticked rules as they are then. The earlier figures stay readable under "What follows is
from before the change."
**Back** closes it without sending anything. The server makes the two spend checks again when a start
reaches it (`POST /api/onboard/audit/start`, the only scan start), so a start from any client is
refused the same way. It has no check of its own for the Anthropic API key: on the API backend with
the AI review on and no key saved, a start that does not come through the pre-flight goes ahead with
the AI review off and shows the "AI review did not run" banner with the reason. The pre-flight itself is `POST /api/onboard/plan`, with the same
body as a start.

**3. The pre-flight estimate** (the audit-cost box above the button, before any model call).
"Estimated cost ~$X, ~N tokens, P pass(es), S rule(s)". With several repos there is a line for each
("repo: 360000 characters in 41 file(s), ~$1.23 (4 model calls)"; a repo whose rule choice is not
known yet says "rules chosen: unknown. Open this repo's rule list to include it in the estimate."
and is left out rather than priced on a guess; a repo that could not be read says "could not be read
(...). It is not in this estimate."). **It is an estimate, not a quote, and it can overestimate.** It
is **at API prices** whatever the project's backend, with the prompt caching and the batch discount the
engine really applies, never at CLI backend prices. A line under the figure says so: "At API prices
with prompt caching. The batch discount is applied: the scan is half price." when the run is priced as
a Message Batch (**Default** or **Batch** on the API backend), and "At API prices with prompt caching.
The run is real time, so the scan is full price." otherwise (Parallel, Sequential and every mode on
the CLI backend, which cannot batch). On the CLI backend one more line says "On the CLI backend the run
can cost more than this figure: the tool adds its own text to each call and can store it at twice the
price." The note under it says why in the operator's own situation:
output tokens (found issues) dominate; prompt caching across batches keeps the input side down, so the
real bill can land below the figure; an **incremental** scan bills only changed files ("Scope:
INCREMENTAL"), a **full** scan bills everything ("Scope: FULL"); the deterministic floor is free; a
repeat run on an unchanged tree reuses findings. With the **Deep** tier on, the note says it is
included and is the most expensive option. With the agent finder, the figure is the finder stage, the
group review, the rule fit judge, the duplicate check and the fix stage (§3b). Each
stage is priced at the effort set for it under **Inspection stage effort** (Settings, This project,
Limits): a stage set above its default may think more on every call, so its share rises, and a
stage set below its default keeps its default share. The fix stage is priced at the model the
server reports for the inspection: the Fix model setting when set, else Haiku 5.5 while the
`fix_on_haiku` efficiency measure is on, else the calibration model, else the scan model. The
estimate names that model, and a fix model with no list price reads "not priced" rather than
counting as free. If the server does not report the fix model, the box says the model is unknown
and prices no fix stage rather than guessing. If a saved limit cannot be read, the box says
"Estimate not available." with the sentence naming it, as the run would not start. After the run, the box is replaced by
**Actual cost**: the run's tokens at list prices, with calls and "est. was ~$Y"; if some calls reported
no cost the dollar figure shows "n/a" rather than understating. The words follow the backend the calls
really ran on, also after a resume or a changed setting. On the API it is "Real billed usage for this
run". When it ran through Claude Code, or a part of it did, it says so. Camerata does not know how that
program is signed in: a subscription covers the run within its limits, and with an API login (a Console
account or a cloud provider) or with usage credits it can be billed. A second sentence has the prompt cache written and read. A token
written costs 1.25 times the input price on real-time API calls, and "up to 2x" where the cache can be
kept for an hour (Claude Code and a Message Batch).

**4. The spend limit.** A client inspection (the project's **Client engagement** on, or no project)
does not start without a spend limit above zero; the job fails at once with the reason and nothing is
read. A limit under the pre-flight's projection is refused the same way. The scan stops between passes
once its actual AI spend reaches the limit, lists every pass it did not run and marks the result
incomplete (§11a). Passes already started finish, so a run can end about one pass over. Every model the
run uses needs a known price, or the run refuses to start and names the model. On an internal session
with **no limit the run goes to completion whatever it costs**.

**5. The live cost panel.** The **Cost** panel needs a spend limit: with no limit there is no panel. With
the **agent finder** and a limit, it appears once the first piece finishes; its spent figure then
follows every call of the run (the joints call and the stages after the finder included).
With the **engine finder** it appears only if the run pauses before a later stage because the
projection would pass the limit. When shown, it reads
`Spent $130.00 of $260.00 approved` with a bar, `Projected $200.00 for the finder stage` (or "with the
group review", or "with the <stage> stage") and `3 pieces done, 4 left`. The **approved amount is the spend
limit**. The projection is the spend so far plus the pieces left at
the average cost of the pieces finished (or the pre-flight figure before any finished) plus the
stages after the finder. **When the projection goes over the approved amount, the run pauses before
it overspends** (it is the spend-limit stop, with a different reason, so the pieces left are parts a
resume retries). The panel then says: "Paused before going over the approved amount. Approved $260.00,
spent $231.40, 4 pieces left. New estimate $318.20 (+$58.20). Approve to continue: resume with a spend
limit of at least $318.20." Two buttons:

- **Approve and continue.** Hover: "Asks you to confirm the new spend limit. Nothing is sent yet." It
  is disabled until the run's job has ended and is saved ("The run can be approved once its job has
  ended and it is saved."). Clicking it asks "Resume this run with a spend limit of $320.70? Work
  already paid for is not paid for again." with **Confirm and resume** (the only click that resumes)
  and **Back**. The advised limit is the new estimate plus a reserve for the pieces in flight, rounded
  up to the cent.
- **Stop here.** "The run stays paused. It can be resumed later." with a **Back** button.

**6. During the run.** "Camerata is auditing your code..." with a **■ Stop inspection** button (it ends
the inspection as Cancelled). A job shows a progress bar and `done/total passes · N finding(s) so far` (with
`· M NOT RUN (spend limit)` when the limit stopped some). A multi-repo run lists the repos in scope,
scanned one at a time. The **Deterministic scan** box shows per-tool progress. After about two
minutes with no progress an amber warning reads "No progress for 2m ...: the inspection may be stalled" with
its own **■ Stop inspection**; it is informational and the inspection continues until stopped or finished. An **Agent
activity** drawer shows the AI's live prompt and output. The background animation (the Bombe) runs
while the scan runs (the Bombe toggle is in Settings, §17).

**6a. After a crash or a Stop: open the app again and Run what remains (#1188).** Every inspection is
saved as it runs. If the app is killed, the machine loses power or the operator presses **■ Stop
inspection**, the next time the app opens nothing is lost: open the project, press **Continue where
you left off** on "Onboarding in progress" (the rules proposed before the stop come back as they were)
and the Inspection screen offers "This inspection was interrupted" with **Run what remains** above
them, even though the restored rules are open. Press it, read the plan and its estimate, press
**Start: run only these parts**, and the inspection finishes on the parts that did not run. No finding
is lost and none is counted twice: the findings are the ones an uninterrupted inspection of the same
code gives. The offer is shown once: when the screen already holds an inspection's own results, the
**Run what remains** in their **Incomplete** banner is the one to use. If proposing the rules again on
the way back in fails (the service cannot be reached, a repository folder is gone), the screen says why
in a red notice with a **Retry** and the inspection keeps running; **Retry** brings the results.

**7. If a part fails: run to completion.** A client deliverable never carries a failed portion.
Every inspection is saved part by part; failed or unrun parts are retried, not skipped. The rules:

- **A short network drop costs minutes, not the run.** When a call cannot connect to the AI service
  or loses its connection, it waits for the network and sends the same request again: after 30 seconds, then 1, 2, 4 and 8
  minutes, about 15 minutes in all, after the service's own quick retries. When the network is back the run goes on by itself and
  ends with the same result as a run that was never interrupted. A login or billing failure never
  waits: waiting does not fix a key or a balance. A reply that went silent or timed out after the
  request was sent is not sent again by this wait (the service may already be billing it), and an
  error answer from the service (a 5xx) does not wait either: each counts toward the outage stop.
- A part that fails after its retries makes the **run incomplete**. A run that hit an outage (about
  15 minutes with no answer from the AI service while no other call got through, three failed calls
  in a row or a login or billing failure) stops at once and keeps its parts for later: a call that is
  still waiting for the network sends nothing more. The command exits with code 6, the same code as
  any run that `--resume` finishes, and the run's `run.json` says why it stopped (its
  `incomplete_reasons`, for example "the run stopped because the model provider could not be
  reached").
- **Once a run is incomplete or stopped, no later stage starts.** The group reviewer and the
  possible-duplicate check read every repository at once, so they wait until every repository's
  finder and fix text are complete; a resume runs them once, over all of them. Two failures do
  not hold them back, because `--recheck-saved` finishes them later: a rule fit judge call that
  failed (not an outage) and a clone check part whose reply could not be read. **After an outage
  stop nothing is exported**, not even with `--internal`: the run is saved, the command exits 6 and
  says "nothing exported", and `--resume` finishes it. This holds wherever the stop comes, the group
  review and the possible-duplicate check included. Nothing else runs after the stop either: the
  preview checks, the runtime end of life check and the dependency audit are noted as not run, and
  the resume runs them. The saved run and `camerata integrity-gate` list every rule checked by an
  external tool (Semgrep, ESLint and the like) as not run, never as run with nothing found. The
  line on the error output names why the run stopped: the service could
  not be reached, it kept answering that it was over its rate limit or it refused the request for
  billing.
- **A client export is refused** while any part failed or did not run. Nothing is written and the run
  stays resumable. With `--internal` (and no outage stop) an export is still written but is **marked INTERNAL INCOMPLETE**
  (on the cover, which is the PDF's first page, in the first row of every workbook sheet, in
  `json/inspection.json` and in the README) and is **not for a client**. The marking names every
  part that failed or did not run, by repository and part, so the export can never be mistaken for
  a finished run (PO ruling, 2026-12-01). The release gate
  refuses any package that carries that marking ("this package records an inspection that did not run
  to completion, so it is not for a client"), so an incomplete package cannot pass as a client one.
- The scan screen shows an **Incomplete: N pass(es) or stage(s) did not run** banner (a compact line
  beside the export button, and an expandable list of each part: repo, pass, class, files and the
  reason, with **Copy as JSON**). "A clean result here does NOT mean the missing parts are clean."
- **Run what remains** (button) shows the plan and estimate first ("Show what would run again and
  what it should cost. Nothing is sent until you confirm."). The plan has a field "Spend limit in
  dollars (change it to raise the limit for this resume)" and **Start: run only these parts**.
  Only what failed or did not run is sent again; work already paid for is not paid for again. The
  spend limit counts the whole run, stored replies included (the agent finder's finished pieces
  too) and what a failed part cost, so raise it by what the operator will allow for what remains.
- **A raised limit is only for a run the spend limit stopped** (a hard stop or a pause at a cost
  checkpoint). On any other run the app refuses it: "a new spend limit can be set only on a run the
  spend limit stopped; this run was not stopped by its spend limit". A run that stopped because the
  model provider refused it for billing (credit) is resumed at the limit it had, once the credit is
  back.
- **A limit approved on a resume stays the run's limit.** The limit a resume runs under is saved
  with the run, so a later resume that names none (after the credit ran out, say) continues under
  it, not under the limit the run was first started with. The confirmation shows the limit the run
  was last approved at. A newer limit replaces it. A limit below what the run has already spent is
  run as it always was (the resume pauses again at once, with no new work) and is then the run's
  limit, so the next resume must raise it. `camerata inspect --resume --max-cost-usd` saves its
  limit the same way. A resume that is refused (the client lock, a model version check) saves no
  limit.
- **A raised limit still under the projection pauses again, before any new piece is sent**, exactly
  as `camerata inspect --resume --max-cost-usd` does. The cost panel then names the limit that
  covers what remains ("resume with a spend limit of at least ..."). The export stays locked until
  every part is done.
- **Reinstall** with a tool's name (button, under the list of parts) shows when a tools part
  failed because the tool's install changed after Camerata installed it: it installs that tool
  again, keeping the changed copy under `changed/` in the tooling folder (see "A changed install is
  not run" in §3). Click **Run what remains** after it to run the tools part again.
- **Make a diagnostic bundle** (button, under the list of parts) saves the bundle a developer needs
  to fix a failed part: counts, rule ids and hashed paths from the run record and the inspection's
  own ledger and failure report, never client code. It is the bundle `camerata diagnose bundle`
  makes, with the same leak check. The banner shows where it was saved on this computer and its
  preview; read the preview before you pass it on. Nothing is sent anywhere. When the leak check
  refuses a bundle, nothing is written and the banner shows the reason.
- **`--resume` refuses** (in plain words) when its stored answers would no longer fit: the repository
  is at another commit, a file was edited or added, the models or the rules differ, **or this is
  another version of Camerata**. It refuses while another process works on the same run. A complete
  run says so and does nothing. A run started in the app is resumed in the app; one started with
  `camerata inspect` is resumed with `camerata inspect --resume <ID|latest>`. If the saved run is gone
  the banner says "This scan was not saved, so it cannot be resumed. Run it again."
- If the app closes mid-scan, the next open of the project shows **This inspection was interrupted**
  (or **did not finish**) with **Run what remains**. Details and exit codes are in §11a.
- **The build that starts an inspection finishes it.** Every unfinished inspection the app lists says
  `Started on build <12 characters>`. One started on another build of Camerata shows why it cannot be
  continued here (and, when known, the folder of the build that can) in place of **Run what
  remains**. For one started in the app, **Start again on this build** starts it again from scratch
  as a new inspection on this build: nothing the other build stored is reused, so every call is paid
  for again, and the old run is left as it was. It makes the same spend checks as **Start**: a
  client inspection with no spend limit, or with a limit under the projection, is not started
  again, and the message says why. The button has a **Spend limit (USD)** field, filled in with the
  limit the inspection was saved with: change it to start again under a new limit (the old run
  keeps its own). It is checked as the scan screen's limit is: blank is no limit, and a value that
  is not a positive dollar amount is refused under the field and nothing starts.
- A run sent as a Message Batch checks the spend limit before each batch is submitted, because a
  submitted batch cannot be cancelled cheaply. It counts what the run's estimate says is still to
  come, so a batch is not submitted when the estimate says the run would pass the limit: "batch NOT
  submitted: spent $X plus a projected $Y would pass the $Z limit". The app and the command line
  check the same way, on a new run and on **Run what remains** or `--resume`; a resume counts the
  estimate of the work that remains (on the agent finder, the finder's pieces still to run). A
  batch resume under a spend limit whose saved estimate is missing or cannot be read is not
  started ("This inspection was not resumed: ... Nothing was sent to a model."); start it again
  as a new inspection.
- A run started from the app saves its pre-flight estimate, as a command line run does. On the
  engine finder the estimate shown for **Run what remains** is priced from it. On the agent finder
  (the default) **Run what remains** prices the finder's pieces still to run, and the group review
  and the fix stage still open from the figures the pre-flight gave them, less what the run already
  spent on them, so the figure reads "up to" the whole remaining cost. The rule fit judge and the
  duplicate check are counted at the pre-flight's figure while the finder or the group review is
  still open, and a clone judge while no finder piece has been kept, so an inspection that stored
  nothing is offered at the number its pre-flight showed. A stage still open whose
  stored calls already cost its whole pre-flight figure is named as not priced, and the figure then
  reads "at least". A run whose pre-flight kept no figure for the rule fit judge and the
  duplicate check (one started before this release) names them as not in the figure while the
  finder has still to run. A run started
  before this release kept no figures for those stages, and they are named as not priced.

**8. CLI backend or API backend.** The **API** backend calls the Anthropic Messages API directly,
is metered, and can use the **batch discount** (a Message Batch, roughly half price, results
asynchronously). The **CLI** backend drives the operator's own Claude Code subscription; it is for
the operator's own development only (a client engagement refuses it), it has no batch discount, and
each call is its own subprocess. Every estimate is at API prices for either backend (on the CLI
backend it is the real-time run's API price, since that backend cannot batch): the figure above the
button, the pre-flight, the command line's plan, the lowest spend limit that is accepted and a resume
all show the same one. With the engine finder the figure above the button can be a few cents lower than
the others: it takes each repository as one group of rules and leaves out the clone judge. What a run has spent is counted from its tokens at the same list prices. On the
CLI backend a run sends more tokens than the estimate counts, because the tool adds its own text to
each call and stores it for an hour at twice the price, so it can cost more than the estimate. The
suggested spend limit leaves room for that. On the command line
`--backend api` is the default and `--backend cli` is an explicit choice for internal runs.

---

## 3d. Review a command line inspection in the app

The review screens open only inspections in the app's own store. An inspection run with
`camerata inspect` saves its sealed report in its run folder (`runs/<run id>/report.json` in the
state folder); `camerata run import` brings it into the app:

```bash
camerata run import --run <RUN-ID>
```

- **Close the app first.** The app reads its store when it opens, so an import made while it is
  open shows only once the app is opened again. The app can import a run itself, with no restart:
  open the project whose repositories are exactly the run's and press **Import into a project** on
  the run's row on its Inspection screen (see "Runs outside every project" in section
  5a for a run no project holds yet).
- **Which project.** The inspection goes into the one project whose repositories include every
  repository of the run and no other. When there is none, create the project in the app with
  exactly those repositories; when there are several, name one with `--project <PROJECT-ID>`.
  The project and the run must also agree on client engagement: a client inspection goes only into
  a project set up as a client engagement, and an internal one only into a project that is not,
  because the app chooses the client or internal export from the project's setting.
- **What it checks.** The run must be complete (finish it with `camerata inspect --resume <ID>`)
  or held (see "A held inspection" below).
  Its engine pin must name its build. The saved report must be the one that build made for this
  run: the same run, the same Camerata version and the same rule selection the run was started
  with. That selection is the rules the report says the scan assessed plus the rules the run
  started with that a scan never assesses (rules about how the team works, such as writing a
  regression test with each fix, which the report does not list), each with its default
  directive. The rules come from the copy the run kept in its own folder, the ones it ran with,
  so a rule library that has gained or changed rules since does not stop the import (the review
  screens and every export read that same copy). A run whose kept rules are missing or damaged
  is refused; for a run saved before runs kept their rules, the refusal names the
  `camerata run snapshot-rules` command that saves them, then you import again. The report must
  be there and readable. Each refusal says which of these failed, writes
  nothing and exits 1. A run saved by an earlier build imports the same way; it needs no rerun.
  A run started from the app with an option other than a rule's default is refused here; the app
  already holds that inspection.
- **What it does.** The report goes through the same steps an app inspection goes through before
  it is stored (the reviewer's restores, the patterns across services and the secret sweep), then
  opens on the review screens like an inspection run in the app.
- **Nothing changes in the run folder.** Importing the same run again says it is already in the
  app and changes nothing. A run goes into one project only.

### A held inspection

When every part of a client inspection is done and the client release gate refused only because
reviewer decisions are missing (it names the rows), the command stops with exit code 3 and the run
is saved as held. Nothing is lost: the sealed report and every stored reply are kept. A refusal for
any other reason (for example a key in a file name, or an export file that could not be written) is
not a held run: the run is incomplete and its reason names what refused, so it is never offered for
review as if it only needed decisions. The reason is written in the same record as the run's status,
so an interrupted write cannot leave a run that looks held. A run saved by an older build, which did
not record why its export was refused, is not offered either: `camerata run import` tells you to run
`camerata inspect --recheck-saved <RUN-ID>` once on this build, which runs the gate again and
records the answer. That recheck is refused when the questions Camerata asks the model changed
since the build that made the run, or, for a run saved before runs kept their rules, the rule
library changed (a recheck never asks a model again), and then both the import and the recheck say
so and name the way on: run the recheck on a build and
rule library that match the run's, then import it again, or run a new inspection. An unreadable
Engine Check file is a file to restore, not a decision, and is never a held run.

A recheck that is killed, or whose last write fails, changes the run's record as soon as it opens
the run (it is marked running and its attempt number goes up), and the report in the run folder may
already be the newer one. The run still reads by what it was: a held run stays held (a resume is
still refused, a recheck is still accepted, the import still takes it), and a run whose export was
refused stays a run to recheck. If the gate now refuses for another reason, the run stops reading
as held before the report is replaced. If the record cannot be written at the end, the message says
what the run reads as and which command to run next.

1. Import it: `camerata run import --run <RUN-ID>`. A held run is accepted although it is not
   complete.
2. Open the app, triage the rows the gate named (decide each one), and export the client package
   from the app. The app's export runs the same release gate with your decisions.
3. `camerata inspect --resume <RUN-ID>` refuses a held run and says so: every part is done, decide
   the held rows in the app, then export there.

If a later build changes the final checks, run `camerata inspect --recheck-saved <RUN-ID>` on the
held run. It runs the final checks and the export again with no model call and saves the run held
again when the gate still refuses for decisions. Then import the run again with the same command.

**Importing a rechecked run again.** The rechecked report replaces the earlier import in place (same
inspection), and your decisions, edits and rulings carry over only when each one still lands on the
same row. The import is refused, with the count of each kind of reviewer work affected and nothing
changed in the app, when:

- a site you decided or edited is gone from the rechecked report, or the rows that look the same as
  it (same file and same code) are now a different number, so its decision would land on another row;
- a text edit of a group's summary or of a fix's explanation names a group the rechecked report no
  longer has, or a ruling on a standard names an option the rechecked report no longer has;
- a split you made (a move of rows into a rule group of their own) has lost rows: the rule group
  itself is built from your label, so it carries over while its rows are still there;
- an alternatives rescan was merged into the inspection in the app (the run's report does not hold
  that work, so it would be dropped);
- the project no longer holds exactly the run's repositories, or its client engagement setting now
  differs from the run's;
- a process is working on the run right now (wait for it to finish).

Only work on sites the stored inspection holds counts. The model sessions the app recorded are kept.

If the inspection was already exported from the app, it stays exactly as you released it. The
rechecked report comes in as a new inspection beside it, in the same project, under the same checks.
Your decisions carry over to it by site, so only its new rows need a decision, and the held count
counts only those. Its package is made through the release gate, like any other.

---

## 3e. Schedule health: the scheduler entry

Scheduled inspections run on your own Mac. So that they also run while Camerata is closed, one
small launchd entry checks every 60 minutes, and once at login, whether a scheduled inspection is
due. Installing it changes your Mac, so Camerata never installs it on its own and the command line
never installs it: you install it with a click, you see exactly what is installed, and you can
remove it.

Open **Inspection** and click **Schedule health** beside the **Guided inspection** switch. The view
opens under the heading; click the button again to hide it. Its **Scheduler entry** row shows one
of these:

| Status | What the row says | Buttons |
|---|---|---|
| Warning | Not installed. Scheduled inspections run only while Camerata is open. | **Install scheduler entry** |
| Pass | Installed. Checks every 60 minutes and at login. | **Show entry**, **Remove** |
| Blocked | The entry points at a Camerata program that is no longer there. | **Show entry**, **Reinstall**, **Remove** |
| Blocked | The entry differs from what Camerata installs. | **Show entry**, **Reinstall**, **Remove** |
| Blocked | The entry file is there but launchd is not running it, so scheduled inspections run only while Camerata is open. | **Show entry**, **Reinstall**, **Remove** |
| Blocked | Camerata could not ask launchd whether it is running the entry. | **Show entry**, **Reinstall**, **Remove** |
| Not available | Scheduling when the app is closed is available on the Mac only. | none |

The entry is one per Mac, not one per project, so every project shows the same row.

**Install.** **Install scheduler entry** (or **Reinstall**) only opens a dialog; nothing is written
yet. The dialog shows the file's full path under `~/Library/LaunchAgents`, its label
(`com.cantusworks.camerata.scheduler`), its complete text in a read-only box with **Copy**, what it
runs (`camerata schedule run-due`, every 60 minutes while you are logged in, once at login and once
right after you click **Install**, as you and not as an administrator), and the log file its output
goes to (`~/Library/Logs/Camerata/schedule-run-due.log`). It holds no key and no client data. The one
environment value it sets is `CAMERATA_FEATURE_SCHEDULED_INSPECTIONS=true`, because macOS starts the
check without the environment the app was started with. An entry installed before that value was
added reads out of date: click **Reinstall**. Models and rules come from the project settings each
time it runs. Click
**Install** to write the file, register it with launchd and read it back; the row then reads
Installed. **Cancel** writes nothing.

If writing or registering fails, the dialog stays open with "Not installed: " and the system's
reason, and nothing is left half done: the entry is unregistered and its file removed again. If even
that clean-up fails, the sentence says what may be left (for example that the entry may still be
registered with launchd), so you are never told Not installed about an entry that may still run. A
failed **Reinstall** leaves no entry at all, the old one included; click **Install scheduler entry**
to try again. Until the scheduled run command (`camerata schedule run-due`) is part of your
Camerata, **Install** is refused with that reason, so the row never says Installed for an entry that
would run nothing.

If you opened Camerata straight from your Downloads folder or a disk image, macOS may run it from a
temporary copy that is gone once the app quits. **Install** is then refused and asks you to move
Camerata to Applications and open it from there. The same goes for a Camerata opened from a disk
image or another disk under `/Volumes`: the entry would point at nothing once that disk is
ejected, so **Install** says "Camerata is running from a disk image or another disk under /Volumes"
and asks you to move it to Applications.

**Reinstall** can take up to a minute if a scheduled inspection is running at that moment: the old
entry is stopped first.

**Show entry** opens the same dialog read-only, with the file exactly as it is on disk, and
**Copy**.

**Remove** first asks "Remove the scheduler entry? Scheduled inspections then run only while
Camerata is open." **Remove** in the question unregisters the entry and deletes its file; **Cancel**
changes nothing. If launchd refuses, the question stays open with "Not removed: " and the reason,
and the file is kept. Removing the entry never changes a schedule; the log file stays for you to
read.

**Out of date.** When the entry runs a Camerata program that is no longer there (the app moved or
was deleted), or its text is not what this Camerata installs, the row is Blocked. **Show entry**
shows what is on disk; **Reinstall** opens the install dialog with the current text.

**Not running.** Each time you open the view, Camerata also asks launchd whether it is running the
entry, so the row never says Installed just because the file is there. If launchd has let it go
(it was unloaded with `launchctl`, or launchd refused it at login), the row is Blocked with "The
entry file is there but launchd is not running it"; **Reinstall** registers it again. If launchd
does not answer, the row is Blocked with "Camerata could not ask launchd whether it is running the
entry." and launchd's reason under it; open the view again to ask again.

The other Schedule health checks (the API key, read access, the spend limit, last checked and next
due) come with the schedule health story.

---

## 4. The Rules view (manage the ruleset)

The Rules page is **rules-only**: model configuration lives in Settings (§17), not here.

Two tables:
- **Project rules**: the rules saved to the project, in one table, **filterable by repo** (a repo
  single-select), with project-level rules shown too. The rules ticked on the Inspection screen are
  used for the inspection there and are saved here by **Complete onboarding**; until then the table
  is empty and says so. Click a rule to switch its chosen option; remove
  a rule from a repo. Edits persist to the project's ruleset.
- **All rules**: the full corpus (**500 rules across 22 domains** as of 2026-12-26: Rust,
  Python, Go, JS/TS and its frameworks, Java/Spring, C#/ASP.NET, Ruby/Rails, SQL, fullstack, plus the
  always-on security floor, the agentic governance rules and the AI built into a client app), viewable even when unassigned. The rules of a language that is switched off (see "Languages with rules of their own") are left out, and a line above the table names those languages. Each row
  shows **which repos it's applied to**, with **"Add to repo"** (add a rule to any repo it's not yet
  on, directly here) and a jump to the project-rules table for editing.

**Call, data and limit rules.** Some rules are read by the reviewer only and have no mechanical
check: calls that could run together, work that blocks an async server, failures that nothing looks
at, queries the schema does not hold, database changes that lose data and limits that only the screen
checks. They are offered to every language they cover. The reviewer answers "not determined" where
the code does not settle the question. The same holds for the rules on how a page behaves (a double
press, an old answer that arrives late, a failed save that still shows), which need a frontend
framework, for 15 of the 16 rules on AI features, which need an AI library in the app, and for the
general rules on how code holds up in use (settings checked at the start, limits on requests and on
waiting work, a clean stop, imports that go in a circle).

**Rule tables are grouped by domain** (derived from the rule's folder in the corpus), collapsed by
default. Clicking a group header expands it; clicking a row opens a **rule-detail modal** showing the
decision question, all options and their rationale, the sources the rule is grounded in and the
enforcement kind. Tables use the dark Bletchley amber theme.

The Rules view also hosts emit, reconcile, suppressions, custom rules, import/export and the
repo-path **health check** (§5).

### Scope decides where a rule lives (and where it's emitted)

Every corpus rule carries a **scope**, set by the rule's author. It is inherent to the rule, not a per-project switch. Scope sorts each rule into one of two levels:

- **Repo-local rules** are emitted straight into each chosen repo's governance files (`AGENTS.md`, `CONVENTIONS.md` and the checks manifest), scoped to exactly the repos the operator picks for them.
- **Project-level rules** (process rules like branch/commit format, and cross-repo API contracts) apply **project-wide** and are **never written into an individual repo's files**. The gates read them from the project itself. They apply everywhere in the project, always. As of 2026-07-05 (GAP-2 fix) the commit and PR gates are **enforced at server chokepoints**: a human-initiated commit or PR whose metadata violates a configured process rule is **hard-blocked** before git is touched. Previously these rules were configurable but had no enforcement path.

**Adopting a rule by picking an option:** click a rule and choose an option. For a **project-level** rule the target is unambiguous (the whole project), so the pick alone selects it and it appears in the **Project rules** table. For a **repo-local** rule the pick does **not** select it on its own (there would be no way to know which repo the operator meant), so the operator chooses repos separately (see §10).

### Some rules are emitted but never scanned, on purpose

A handful of corpus rules govern **how a team or an agent works**, not what the code looks
like: model tiering, budget self-monitoring, commit-message format, "document the decision when
the operator makes it". Nothing in a file tree can confirm or refute those, so scanning for them produces
silence, and silence used to be indistinguishable from "we checked and it was clean", which
meant a client report could open its healthy list with a rule about how *Camerata* runs its
agents, presented as a verified property of *their* codebase.

Those rules now carry a flag (`inspectable = false`) that separates the two roles. **28 of the
500 corpus rules are emit-only.** For the operator, that means:

- They are still proposed, still selectable and still written verbatim into the repo's
  `AGENTS.md` / `CONVENTIONS.md`. As governance directives they are unchanged.
- They are **not** scanned, so they never appear in a finding, never appear in "what's
  healthy", and are not counted in the Start here sheet's "we checked N rules" line. They are
  also not listed under "rules that did not run this scan"; they were never scan rules.
- So the number of rules the operator selected and the number the report says were checked will
  legitimately differ, and the second is the honest one. On a TypeScript repo the checked
  count dropped from 167 to 145 when this landed; nothing stopped working, the report stopped
  over-claiming.
- Two of the 28, the runtime end-of-life rule and the known-vulnerable runtime rule, are the one
  exception to "never appear in a finding". They are not scanned by the AI pass either, but their
  findings come from a dedicated check of the versions a repository declares (see "Runtime and
  framework end of life, and runtime vulnerabilities" below). They still never appear in "what's healthy": a runtime with
  nothing wrong produces no finding and no claim.

The flag is set by the rule's author in the corpus, not per project. It is not a switch in the
Rules view.

### Emit rules locally (with optional escalation to a branch / push / PR)

The **"Emit rules locally"** button in the Rules view regenerates `AGENTS.md`, `CONVENTIONS.md`,
`.camerata/checks.toml`, and `.github/workflows/camerata-gates.yml` from the current ruleset.
Emit is **local-only by default**: it writes the governance files straight into each repo's local
clone with no commit. A governance file that is a link in the repository, or sits in a linked
folder, is not written: the emit stops and names it. Three **cascading** toggles escalate from there, each one requiring the
previous to be checked:

1. **Save emits on a new branch**: commit the emitted files onto the managed governance branch.
2. **Push to GitHub**: push that branch to origin.
3. **Open a PR**: open a pull request for it.

Unchecking a level clears the deeper ones, so a request can never push without a branch or PR
without a push. On a client engagement, ticking **Push to GitHub** or **Open a PR** is refused with
nothing sent (see "Delivery to a client's repository"); the local levels still work. **Push and Open-a-PR require a connected GitHub token**; local-only and branch-only
emits do not. Custom rules are always carried through. (There is no longer a separate
"Emit ruleset to repos (re-emit)" PR button; this single button covers local writes through PRs.)

Click it after editing rules (adding/removing rules, switching options, adding custom rules) to
bring the governance files up to date. It is always safe to re-run (it regenerates from the current
ruleset each time). It requires at least one repo to have a resolved local path; if no local
workspace is configured it reports an error rather than silently doing nothing.

### Reconcile with repos

The **"Reconcile with repos"** button reads what is **actually applied in the repos** and pulls it
back into the project. It reads each repo's emitted gate config (the **local working copy first**,
falling back to the **GitHub governance branch** for repos without a local clone) and matches every
rule id back to its source in the rule-bank, so the operator sees each rule's alternatives and context, not
just the adopted directive. Reconcile then **adopts** the repos' rules into project state: base
selections are mirrored and **custom rules are merged in**, so after reconciling the project
reflects what the repos really enforce (including custom rules). Rules found in the repos that are
not in the corpus are flagged as **"not in rule-bank"** (drift).

**Opt-in rules are not pre-checked.** Rules with the `opt_in_only` flag (currently the two security-
scan rules) appear in rule tables as **"Available"** only: no pre-checked checkbox, no recommended
badge. The operator opts in deliberately by checking them.

**Custom rules.** Beyond the built-in corpus the operator can author their own rules. A custom rule is a
**free-text directive**, not a corpus-shaped rule: it carries a short **name**, a **directive body**
and a **repo multiselect** ("Applies to:") that scopes which of the project's repos it targets.
**Leaving every repo unchecked applies it to all repos** (a project-level custom rule). Adding a name
that already exists edits it.

It has none of the corpus decision/options/enforcement-kind shape, so there is no alternative to
choose and no amber needs-choice gate; it simply emits as a `### CUSTOM-{name}` block alongside the
selected rules in each repo it applies to. The operator can **create, edit and delete** custom rules from the
Rules view; deleting one removes it from any repo it was on.

**In practice a custom rule is always a prose or structured rule**: an advisory directive the agent
follows and a human reviews. It can never be `mechanical` or `architectural`, because Camerata has no
off-the-shelf linter mapping or bespoke checker for a rule the operator just invented. To make a custom rule
deterministically enforced, the operator would open a story / development task to build that enforcement (a
linter mapping or a custom AST checker); until then it is guidance, not a gate. (See §13.)

### Suppressions registry (read-only)

The Rules view hosts a **central suppressions registry**: an informational, **read-only** listing of
every finding the team has waived across the project's repos (inline `// camerata:allow` waivers and
baseline entries). It is **hidden by default**: nothing is fetched until the operator presses **Refresh**,
which **fast-forward-pulls each repo first and then lists** what is waived. The table has a **Repo**
column (alongside Rule, Source, Location, Reason, Accepted by, Status) and an internal scroll so a
long list stays capped. A waiver is flagged **"stale"** when it no longer matches any live finding
(a dead waiver that is safe to remove).

### Export / import the ruleset

The ruleset JSON is the source of truth and can move between projects or machines:

- **Export** shows the full ruleset JSON and a **"Save JSON…"** button to download it to disk.
- **Import** updates the **project only** (the repos are unchanged until the operator emits). Paste a ruleset
  JSON; an **"Apply imported rules to:"** repo multiselect lets the operator re-scope the imported rules
  (leave it empty to keep the scoping baked into the JSON). Custom rules are preserved. Because the
  import does not touch the repos, the operator must **"Emit rules locally"** afterward to apply it (the UI
  warns the operator of exactly that on a successful import).

---

## 5. Repo paths (resolution + health)

Each repo resolves to a **local folder**: repos can live anywhere; the path is machine-local and is
**never exported**. The Rules view runs a continuous **health check**: any repo that doesn't point at
a valid local git checkout (common right after importing a project) is flagged with a warning + a
per-repo **Resolve…** button to browse to its folder. A repo is "broken" when its path is unset,
missing, or not a git checkout whose origin matches `owner/repo`.

**The readiness banner (a paused project).** A project whose repos do not all resolve to a local
clone is **paused**: an amber banner reads "Paused", then a dash on screen, then "link this project's repo before you can
run it." (no repo resolves) or "Paused", a dash, "N repos still need a local clone before this project
can run." (some do not), with a **Link repo** button. Every action that needs a repo (start a run, scan,
apply, publish a design) is disabled until the project is ready, and a disabled action says "This
action is paused until the project's repo is linked. Use "Link repo" above to resolve it." The
button, or opening the project, opens the **Link this project's repo** dialog. For each unresolved
repo it says "This project is coupled with `owner/repo`, but no local match exists. Clone it now, or
select a local clone you already have?" and offers **Clone it now** (pick a destination folder; it
clones there) or **Select existing clone...** (pick the folder; a folder whose origin does not match
is rejected with the reason; a clone that would change the folder another project reads for the
repo asks first, naming those projects, with **Change for all** and **Cancel**, as in onboarding). **Dismiss (stay paused)** closes the dialog and leaves the project
paused. A repo whose source was deleted (§5a) says so instead: "Source for owner/repo was deleted on
<date>. Re-fetch source from the Workspace tab to rescan."

### 5a. Delete a client's source code, and fetch it back

When an inspection has been delivered, the client's code should not stay on the operator's machine. Each repo
card in the **Workspace** tab has a collapsed **Danger zone** with **Delete source code from this
machine**. Findings, the review screen and every export stay. The code goes, and with it your chat
conversations about this repo's findings, because an answer can quote the code.

**What the card tells the operator.** Next to the repo name the card says where the code stands:

- *Source at `3f2a9c1` (the inspected commit)*: the code on disk is exactly what was inspected.
  **Rescan changes** is offered here too, because the rules can change when the code has not. With
  neither changed it says "Nothing changed since the inspected commit." When rules the inspection
  ran with were corrected since, it says "The code hasn't changed since the last inspection, but
  3 rules have. Run a full inspection to use them." and lists the changed rules that have findings
  in that inspection, with how many. It names ten rules at most and says how many more
  there are. When the record of the rules it ran with can't be read, it
  says they can't be compared and why. **Run a full inspection** opens the **Inspection** tab.
  Nothing starts by itself and the saved inspection stays as it is. A changed rule the inspection
  did not use is not mentioned, and neither is a new version number or review date on the same text.
- *Source at `9b7e21c`, 14 commits newer than the inspection (`3f2a9c1`)*: the operator has moved on. The
  primary button is **Rescan changes**, which inspects only what changed since the inspection and
  keeps the findings for everything else. **Full re-inspection** runs the whole scan again.
  When rules changed since the inspection too, the rescan says how many and what happens to the
  files that did not change. When a rule the inspection was asked to check changed, every file is
  inspected again. When only other rules changed (the checks that always run report under rules
  nobody selected), the AI reviewer reads only the files of this rescan and its findings in the
  other files stay as they are: run a full inspection to have every file read again.
  What the inspection said of each rule stays true for the files that are not read again. A rule
  that did not apply, that was not checked in full or that the AI reviewer saw broken without
  calling it a problem says the same after the rescan, in the app and in the client package. When an
  older inspection did not record that, the rule is not shown as clean and the reason is given: run
  a full inspection to have it checked.
  A finding that is kept has the severity that today's rules give it. No AI is asked for that.
  A problem goes when its file was deleted, and the rule stops counting it.
  How your code does something is counted over all files, also after a rescan. A file that does it
  another way than most of the code is a departure. When less than two thirds of the places still
  follow the way, the rule has no single way. The few files of a rescan never make another way the
  way of your code. When no counted place of the way is left, the rule is neither a problem nor clean.
  Three things stay until a full inspection, because only that reads every file: "No single way", a
  row such as "3 more places follow X" whose places were not recorded, and a problem that names no
  file, also after you fixed it. "No single way" goes earlier when all places that
  were counted do it one way.
  The inspection lists up to ten places of each way. When there were more, a rescan cannot tell which
  of them changed. It then says what most of the code followed "in the earlier inspection" and gives
  no number of places, or says it of today when the listed places alone show it.
  The sheet "Rules checked" of the client package keeps the way chosen for each rule and the place
  that shows it. A row with older numbers names the commit they were counted at.
  Beside it, **Also read files that import a changed file** (off by default) widens the rescan
  by one step: each file that did not change but imports a changed file directly is read too.
  The search follows Rust, TypeScript, JavaScript and Python imports inside one crate or
  package: Rust `crate::`, `self::` and `super::` paths; TypeScript and JavaScript relative paths
  and `tsconfig.json` aliases, including aliases a `tsconfig.json` inherits through `extends`
  (a `tsconfig.json` with comments or trailing commas, as `tsc --init` writes, is read; the
  checks that read imports, such as layer boundaries and dead code, resolve these aliases the
  same way, so a package config that only extends a base config still gets the base's aliases
  and the findings through them);
  Python imports that exactly one file matches. It also follows an import through another
  crate's or package's name when the name leads to one file of the repository: a Rust workspace
  crate that the importing crate's `Cargo.toml` lists as a dependency with a `path` (directly or
  through `[workspace.dependencies]`), and an npm, pnpm or yarn workspace package, through its
  `exports`, `module` or `main`. Not followed: a name that leads outside the repository (a
  registry crate or package, an `extends` of a registry config), to a built file the inspection
  does not read (a package whose entry is in `dist/`) or to more than one file (two packages of
  one name, a `module` and a `main` that are different files); a name defined in a manifest the
  inspection does not read or cannot parse (a workspace root left out of the project's scope, a
  `Cargo.toml` with a syntax error, a `tsconfig.json` that is not valid even without its
  comments); a Python
  import more than one file could match. So a file can import a changed file and still not be
  read; the report says so. When the search could not read a `Cargo.toml`, `package.json`,
  `pnpm-workspace.yaml`, `tsconfig.json` or a config one extends, the report's message names it
  with the reason ("does not parse" or "packages list not read", and "comments or trailing commas
  are not read" for a `package.json`), up to five files and then how many more. The started rescan's header adds "plus 3 files that import a changed file (120
  lines)", the report's message says how many were read per repository and how many lines they
  hold, and the PDF cover says how many of the files re-audited were read for that reason.
  Past the **Importer files** limit (Settings, This project, Limits) the rescan does not start and
  says so. A unit's own **Rescan changes for** a repository (the Fix verification) never offers
  the box. `camerata rescan-changes --project <ID> --repo <OWNER/NAME>` asks the running app for
  the same rescan from the command line and prints the same answer.
- *the inspected commit is not in this clone (history was rewritten)*: only **Full re-inspection**
  is offered, and the finding code views for that inspection are unavailable.
- *Source deleted on 24 Oct 2026*: the code is gone. The card says what was removed ("2,729 files,
  182.9 MB removed") and offers **Re-fetch source** and **View deletion record**.

**Deleting.** Open the Danger zone and press the button. Camerata first checks that the folder really
is a clone of this repo (the same `owner/repo` as GitHub says) and shows the list of everything it will
remove: the checkout, any worktrees, its scan caches, the command-line cache, any scan mirrors (the
private copies of the code a scan that was stopped part way left behind), the old copies a
state folder move left behind (shown in the record as a count of untraceable working copies), your chat
conversations about this repo's findings and the Claude Code
session files that hold the code it sent to the model, including those of a scan that failed, was
stopped or never saved an inspection (Camerata lists each session on disk before the model call is made, and removes the session files first: the saved run that holds the list stays until every session on it is gone, so if one cannot be removed, the card then reads **Source deleted** with **Finish deleting**: type the repo name and press it to remove what was left, chat conversations that could not be removed included; the deletion record stays one record and shows both attempts with their dates). If the operator has uncommitted changes, or commits
that are not on GitHub, it says so in amber and the button stays off until the operator also ticks **Delete
uncommitted work too**. Type the repo name exactly (`acme/app`) to enable **Delete source code**.
Nothing is removed until then (and not while a scan or a governed run is still working on the repo: wait for it or stop it). It is also refused, with nothing removed, while a saved run of the checkout is being worked on, in the app or in a `camerata inspect` started from the command line: the message names the run ("A saved run of this repository is being worked on right now: run-... (process ...). Wait for it to finish or stop it, then delete again. Nothing was deleted."). Camerata locks each saved run before it deletes it, so a run that starts or resumes after the dialog opened is never deleted while it writes; **Finish deleting** works the same way. Nothing is removed from any folder that is not this repo's clone
(a symlinked path, the operator's home folder, a different repo or Camerata's own folder are all refused with
the reason).

When it finishes the operator gets the **deletion record**: what was removed, from where and when, with the
inspected commit. Use **Copy record** or **Save record as .txt** to hand it to the client. The same
record is under **View deletion record** on the card afterwards.

**A saved run that belongs to no project.** A run made from the command line that nobody imported keeps its own list of Claude Code sessions. A project's **Delete source** takes the saved runs that covered its checkout (a command line run included) with their sessions, and **Delete project and all its data** does the same: its confirmation first says "This also removes N command line runs of the same checkout" and names them. No delete of a project touches a run that covered none of its checkouts. Under a project that holds every repository the run inspected, the Inspection screen lists the run under **Saved runs with Claude Code session files** with **Delete source**: press it, read what will be removed (the session files that hold the code the run sent to the model; its findings and reports stay), press **Delete source code**, and the line under the run says "The Claude Code session files of run X were removed from this machine. Its findings, reports and any checkout stay." A run with no session file reads "Run X had no Claude Code session files on this machine. Nothing was removed." A run that covers a folder in no project, and every pass of `camerata repeatability`, is listed on the Projects home under **Runs outside every project** (see below). A run imported into a project has no button: delete it through that project. Running Camerata on the Claude Code subscription with no place to keep the list (for example the state folder cannot be written) is refused before anything is sent to the model.

**Runs outside every project.** A run that no project lists (made on the command line over a folder no project holds, or a pass of `camerata repeatability`) and that nobody imported is listed at the bottom of the Projects home under **Runs outside every project**. So is a run made in the app before runs recorded their project, when no single project now holds its repositories (two projects hold them, or none holds them all): its row reads "... Claude Code subscription, app." with the note "No single project holds this run's repositories." and offers **Delete source** only; placing such a run in a project is not offered yet. Each row says when the run started, its repositories, whether it is complete, its backend and where it was made ("2026-12-01T10:00:00Z on acme/widget: complete. Claude Code subscription, command line."), then whether its Claude Code session files remain ("Claude Code session files remain on this machine: 2 of the 2 sessions listed." or "No Claude Code session files are listed for this run."). A run that keeps a list of sessions has **Delete source**, with the same confirmation and result line as on the Inspection screen and on the command line; once it is done the row is read again and says that no session file is listed. A run made by `camerata inspect` also has **Import into a project**. A run is in this list because no project holds its repositories, so here the import is refused and the line on the row names the repositories a project needs ("No project in the app holds exactly the repositories of run X (acme/widget). Create a project with exactly these repositories, open it and press Import into a project on this run's row on its Inspection screen."). That is the way to import it: create a project with exactly those repositories, open it and on its Inspection screen find the run under **Command line runs to import into this project** (or, when it kept Claude Code sessions, under **Saved runs with Claude Code session files**). Press **Import into a project** on its row, read "Camerata will import this run's findings into this project for review. The run's saved files stay as they are." and press **Import**. It is the same import as `camerata run import`: the run must be finished, and a refusal is shown on the row with its reason. When it goes through, the row says what was imported ("Imported run X into project Acme (...) as inspection ... with N findings. Open the project to review it.") and offers the import no more. The import goes straight into the open app, with no need to close it. A saved run whose record cannot be read (it was damaged, or saved by a version of Camerata that reads it differently) but that keeps a list of Claude Code sessions is listed here too, by its id, with the note "The run record could not be read." No project can place such a run, so this is the place to remove its session files: it has **Delete source** and no import. Once its session files are removed nothing is left to list, so its row leaves the list and the result line ("The Claude Code session files of run X were removed from this machine. ...") stays above the list. The list is empty, and not shown, when there is no such run. On the command line the same list is:

```bash
camerata run outside
```

It prints one block per run (its id, when it started, its repositories, its backend and where it was made, then the line about its session files) and the two commands that delete a run's session files and import it. `--json` prints the rows as JSON. It reads only and changes nothing.

**`camerata repeatability` on the Claude Code subscription.** Each of its two passes is a saved run of its own, so its Claude Code sessions are on that run's list like any run's. The report names each run ("saved as run <run id>") and ends with the line "Each run's Claude Code sessions hold the repository's source. Remove them with `camerata run delete-source --run <id>` for each saved run above." Run that command once per run; a project's **Delete source** also removes them when the project holds the repository. These runs have no report and are never resumed: `camerata inspect --resume latest` passes over them, no project lists them and the Projects home lists them under **Runs outside every project** (with **Delete source**, and no import, since they have no report). Given by its id to `camerata inspect --resume`, `--rerun-deterministic` or `--recheck-saved`, such a run is refused with words that say it is a pass of `camerata repeatability` and what to run instead: `camerata repeatability` again to measure again, or `camerata inspect` for a report. If the state folder cannot hold the two runs, the command is refused before anything is sent to the model and says to make the state folder writable. On the API backend no session file exists, so nothing is saved.

If the operator linked the repo to a folder themselves (Repo health, "choose the folder"), Delete works on
that folder. It can aim at any clone, anywhere on disk, whose `origin` is the project's repo: that
is by design, so a second clone can be removed through its project. The uncommitted-work and
unpushed-commit checks still apply to that clone, and a folder that is itself a linked worktree of
another clone is refused ("delete that clone instead").

What is kept, on purpose: the findings with the lines of code they quote, because they are the
deliverable. The record says so. It also says what it cannot cover: Claude Code session files
from inspections that ran before Camerata recorded session ids, sessions of governed development
and of the chat assistant on the projects home that read the repo's code (a project's chat and its
development console steps are recorded and removed with the project's data), files left under an old path if the operator moved the
checkout, and other projects' scan caches for the same repo (only when they exist). Clear those by
hand if the client requires it (Claude Code keeps sessions under `~/.claude/projects`).

**While the source is deleted.** The project keeps working. Findings, triage, the PDF, the Excel
workbook and the product package all regenerate from the stored inspection. Anything that needs the
code (scan, rescan, adding rules to a repo, emitting rules locally, opening a pull request, governed
development) is switched off, and says "Source for acme/app was deleted on 24 Oct 2026. Re-fetch source from the Workspace tab
to rescan." In a finding, the code area reads "Source deleted on 24 Oct 2026, re-fetch to view" with
the quoted line still shown above it.

**Re-fetching.** **Re-fetch source** asks GitHub for the repo's default branch and offers two choices:
the latest code, or exactly the commit that was inspected (to reproduce or dispute a finding). The
clone has full history and goes back to the same folder. It needs a GitHub token (Credentials); if
the token is missing, revoked or cannot see the repo, the dialog says which. After it finishes the
card is back to one of the states above. If GitHub now calls the repository something else, the card
says so; the project still records the old name.

---

## 6. Governed Development (work items → Units of Work → governed dev)

The **Governed Development** view is built around two objects:
- A **WorkItem** is the requirement/story pulled from a tracker (the normalized model). Today the
  provider is **GitHub Issues**; the WorkItem model is provider-agnostic, and Jira / Azure DevOps /
  GitHub Projects are **planned per-provider adapters, not yet shipped**.
- A **Unit of Work (UoW)** is the dev lifecycle that references a WorkItem.

### Project settings

All project-level configuration lives in the **Settings** nav item (§17), not on the Governed
Development page. The settings that affect runs are:

- **Loop guard**: how often one run's automatic checks send its work back before it stops. It is a
  Run limits row in Settings, This project, Limits (§17), right after **Review rounds**, which
  counts reviews and not this.
- **Model configuration**: the full tier-map, suggested profile, helper-agent models, Designer band
  toggle, and L3 AI code review config (see §17).
- **Stall thresholds**: two numeric fields (in seconds) that control how long a run can be idle
  before Camerata considers it stalled:
  - **Watched (interactive)**: default 120 s. Applies to dev runs the operator is actively watching. On
    stall, an amber warning appears in the run panel; the run keeps going and **the operator decides** what to
    do (alert-only, never auto-cancelled).
  - **Routine (autonomous)**: default **1800 s (30 min)**, a deliberately generous grace period.
    Applies to walk-away autonomous runs (scheduled routines). Because no one is watching them,
    autonomous runs **auto-cancel on stall by default**: on stall the run transitions to **Failed**
    with the stall reason recorded (idle time + threshold). A background sweep enforces this; watched
    runs are never swept. Both values must be positive integers greater than zero; saving zero is
    blocked.

These are project defaults, not per-UoW knobs. Per-run model overrides stay on the UoW card; they
default from the project tier-map and override only that one run.

### Issue Management: pull work items

At the top of the view, an **Issue Management** panel shows the GitHub connection status (`● GitHub
connected`, or a no-token notice). Click **Pull work items** to do a **manual** pull (the work-item
table is **never auto-refreshed**) that pulls **all open issues across every repo in the active
project** into a **WorkItem table with a Repo column**. Click any row to read the full work item
(title, body, state, labels and an **Open issue ↗** link to the source). (Separately, once the operator has
Units of Work, a quiet background check watches the board for changes to those specific issues (see
**Assignees, Assign to me and update notifications** below).

### Create a Unit of Work from a work item

From a work item's detail, click **Create Unit of Work from this issue**. This is **deduped by
external reference**: if a UoW already exists for that item the button reads **Open Unit of Work**
and selects the existing one instead of making a duplicate.

### Assignees, Assign to me and update notifications

Once a work item is a Unit of Work, the UoW surface keeps it in step with the board:

- **Assignee display.** The UoW detail header shows **Assigned: `<login(s)>`** (or **Unassigned**),
  and each left-nav UoW card shows a compact assignee chip. Assignees come from the source issue and
  are populated when the UoW is opened or after a **Pull latest** (the underlying issue's assignee
  list is not carried by the lighter bulk pull).
- **Assign to me.** When a GitHub token is configured, the header shows an **Assign to me** button. It
  resolves the GitHub login (once, via `GET /api/me`, cached server side), adds the operator as an assignee on
  the source issue, and updates the displayed assignee on success. The button hides when there is no
  token (no identity to assign) and shows that the issue is already assigned to the operator once the operator is on the issue. A delivery
  refusal on a client engagement shows the notice under the button; any other failure toasts rather than silently doing nothing.
- **Update notification + Pull latest.** A **quiet background poll (~60s)** checks whether any of this
  project's UoW issues changed on the board (it is a passive check: it never runs an agent and never
  spams toasts; a failed poll is silent and keeps the prior state). When an issue's last-updated time
  is **newer than what the operator last saw**, that UoW is flagged **changed**: a 🔄 change icon appears **both**
  on the UoW's left-nav card and in the UoW detail header. Click **Pull latest** (or the header's
  **🔄 Updated** affordance) to re-fetch the issue, refresh the displayed metadata and clear the flag;
  the "last seen" baseline is reset to what the operator just pulled, so the next change is measured from there.
  The baseline is captured when the operator opens a UoW or pulls it, so opening a UoW never leaves it falsely
  flagged.

### Author a story from a blank UoW with AI

The operator doesn't have to start from an existing issue. The left nav's **New Unit of Work: author a story** button creates a
**blank draft UoW** and opens an **authoring panel**:
- A **clarification chat**: describe what the operator wants; the AI drafts an issue title + body and, when the
  requirements are ambiguous, **asks one clarifying question** back (as a structured question with
  options and benefits/drawbacks, see Structured clarifications below). Keep chatting to refine it.
- A **live draft preview** of the title and body as they take shape.
- A **target-repo picker** (the active project's repos) and a **Push to board & link** button.

Clicking **Push to board & link** opens the story as a **GitHub issue** in the chosen repo and **links**
the draft UoW to it; the draft then becomes a normal linked UoW and the standard dev controls take
over. This path is **LLM text generation only**; it drafts an issue, it does **not** write code, so
the governance gate isn't involved here (same class as the chat assistant); the gate stays on the
governed dev run after the UoW is linked. Pushing to the board needs a GitHub token; without a token
(or with Claude unavailable) the chat still saves the operator's turns and tells the operator AI drafting is unavailable
rather than failing.

### Multiple concurrent Units of Work

The operator can run **multiple Units of Work at once**, even on the same repo. Each UoW operates in its own
**isolated git worktree** (a separate working directory off the repo's shared `.git` object store),
keyed by its branch. Worktrees live at `<clone>/.camerata-worktrees/<branch-name>`.

What this means in practice: two UoWs on the same repo can run development, update-branch and ship
operations simultaneously without git checkout conflicts. The gate and all governance rules are
unchanged; worktrees change WHERE the agent works, not WHETHER it's gated. Two UoWs editing the
same lines still produce a normal merge conflict at PR/merge time (expected, resolved at merge).

Worktrees are cleaned up automatically on sign-off. A startup sweep reclaims any that leaked through
crashes. A **disk headroom guard** (default: requires 10 GB free; override with
`CAMERATA_MIN_DISK_HEADROOM_GB`) refuses to create a new worktree if disk space is low; this
protects against the `target/` multiplier when developing a large Rust project with several concurrent
UoWs.

### Structured clarifications (auto-saved, resumable)

Whenever Camerata or the AI needs input from the operator, during story authoring, investigation and other
lifecycle phases; it presents a **structured question**: multiple options each with a short
benefit/drawback description, an "Other" free-text escape and optional multi-select. This mirrors
the `AskUserQuestion` design: the operator picks from concrete options rather than typing free-text into a chat
box.

Everything is **auto-saved**: open questions and the answers survive a restart. The operator can close the
app, come back later and resume exactly where the operator left off. The cross-UoW **NEEDS YOU** queue (in the left rail of
the Governed Development view, with a count) lists every open question across all stories, so the operator never misses a
waiting pause point.

The investigation phase can **pause mid-run** when the agent raises a question, park the run at
"Awaiting clarification," and **resume** (re-spawn the gated agent with the Q+A in context) once the operator
answers. The **development** phase can likewise pause (for a human-review *escalation*) and resume
from a checkpoint (see the next section).

### Human review escalations (a run pauses, the operator decides, it resumes)

Beyond clarifying questions, a governed **development** run can pause for a **review escalation**: a
decision only the operator should make. This happens when the agent's work meets the escalation condition of a
rule the operator selected (for example, modifying an existing test, which `AGENTIC-NO-TEST-TAMPER-1` calls for
review on). Instead of failing, the run **pauses**: it checkpoints its state, leaves the worktree
intact, and parks in an awaiting-review state and shows a **NEEDS YOUR REVIEW** badge

The paused run shows up in the same **NEEDS YOU** queue. Open it and the operator gets a review panel:

- **What happened**: the rule, what specifically met its condition and the agent's reasoning.
- A **chat** with the lead-engineer assistant to discuss it (chatting never decides anything).
- Three decisions:
  - **Approve & resume**: the change is fine; the agent resumes from where it stopped and continues.
  - **Amend & resume**: give a free-text correction; the agent resumes with the operator's directive applied.
  - **Reject & revert**: the change is discarded and the run stops cleanly.

Approve and Amend **re-spawn the agent from the checkpoint** (its partial work is still on disk), so it
continues rather than restarting. A toast notifies the operator when a run pauses while the operator is on another tab.

Which rules escalate, and whether a condition **hard-pauses** (stops for the operator) or **soft-flags** (logs
and continues), is driven entirely by the rule corpus: any rule whose selected option carries an
escalation condition triggers this, not just test-tamper. The agent self-reports when its work meets a
condition; a deterministic backstop catches the test-tamper case mechanically: an existing test or
fixture that was modified, deleted, moved or renamed. After **Approve & resume** the approved test
changes do not pause the run again, a test changed later does. See
`docs/ESCALATION_RESUME_DESIGN.md` (the as-built design) and `docs/RULE_AUTHORING.md` (how to add an
escalating rule).

### The 3-phase Development cockpit

The Governed Development surface for a selected UoW is a **three-phase cockpit** with free
navigation between phases. The three phases are:

> **Intake → Investigation & Refinement → Development**

Unlike the old strict-sequence lifecycle strip, the operator can navigate between phases freely. Status
within each phase is **informational**; the cockpit does not lock the operator into the current phase.
The underlying `UowStage` server state (Intake / Investigating / DecisionsApproved / Development /
AwaitingQa / SignedOff) still gates the actual AI runs, but the UI surfacing is free-nav.

Each phase has a **Finish / Reopen** control that marks it done (a visible tick) and persists that
flag so it survives a restart. Finishing a phase is informational; it does not advance the stage
automatically, and the operator can always reopen.

#### Phase 1: Intake

The Intake phase renders the whole story inline (no separate modal). The page layout from top to
bottom:

- **Update-branch notice**: any pending upstream branch update is shown at the very top.
- **Repos in scope**: the repos-in-scope selector sits directly under the update-branch notice.
  Set which repos the story touches and which branch each targets. This affects the **per-repo Ship
  panel** in Development (only in-scope repos appear); out-of-scope repos are not listed.
- **Context for the investigation agent**: a large free-text field. Add context the story itself
  doesn't capture; the agent receives it at investigation time. The field is **editable and
  deletable** after it is added (it is not locked once saved).

A **▶ Begin investigation** button (with a model select) starts the investigation run from Intake.
The model defaults to the project's strongest tier. Clicking it transitions the UoW to
**Investigating** and starts a single gated investigation agent. On a client engagement it refuses
and the stage stays at Intake (see "Runs a client engagement does not start yet" below).

Without `CAMERATA_LIVE_BUILD=1` the run completes with a placeholder note; with it set and `claude`
connected, a real gated investigation agent runs.

#### Phase 2: Investigation & Refinement

The Investigation phase hosts the investigation agent's output and the prose interface contract.

**Investigation chat and decisions.** The investigation/refinement agent chat is a **live,
project-grounded AI conversation** (not a stub). Each message the operator sends is answered by a real model
call grounded in this story: the investigation note (the agent's written findings) and the approved
decisions. Use it to interrogate the refinement, ask why a decision was made or clarify scope. The
whole transcript persists to the UoW so it survives a reload. If a message fails (the backend or
model is unreachable), an error toast surfaces the reason and the draft is kept so the operator can retry.
Decisions the agent surfaced are listed and can be approved or rejected. When all decision records
are approved, **Approve decisions** advances the UoW to **Decisions Approved**, the gate state the
server requires before development can start.

**Settling the prose contract (cross-repo work).** If the story's work **crosses a contract
boundary** (e.g. two repos need to agree on an API shape), mark **"this work crosses a contract
boundary"** and write the agreed interface contract in the contract text field. This prose contract
is the R3.g artifact, the single authoritative reference that:

- The development agent uses as its primary spec.
- The **integration gate** checks after multi-repo fan-out assembly.

**Contract precondition.** For a story marked as crossing a boundary, the server **blocks
development** until the contract field is non-empty. Attempting to start a dev run without a
contract returns a 400 with an explanatory message. The precondition only applies when
`crosses_boundary = true`; single-repo stories are unaffected.

A **Finish Investigation** button marks the phase done. **Reopen Investigation** is always available.

#### Phase 3: Development

The Development phase is the main run-and-ship surface.

**Begin Development.** Three per-tier model selects appear: **Strongest**, **Balanced**
and **Fast**, each defaulting from the project tier map and overridable for this run only. Click
**▶ Begin Development** to start the governed build.

**Brownfield vs. greenfield.** When the UoW's repo has a local clone (the normal case), the agent
edits the existing codebase in-place on the UoW's branch in its isolated worktree. When there is no
local clone, the runner scaffolds a new app from the plan in a throwaway temp directory (greenfield).
Camerata picks the path automatically.

**Commit and push.** When the agent finishes, Camerata commits its work on the UoW's branch in the
local worktree. What happens next depends on the project:

- **Client engagement:** the run never pushes on its own, whatever GitHub token is set. It stops at
  the local commit, and the run's trail says the push waits for you. The same holds when the
  project cannot be read (for example, no project is active): the run treats it as a client
  engagement. A guarded push of exactly the commit you approved is planned (#408). Until then
  delivery to a client's repository is closed (see "Delivery to a client's repository" below) and
  you push the branch yourself.
- **Your own project** (Client engagement turned off): the run pushes the branch when a GitHub token
  is set, so it is ready for CI and a pull request. With no token, the commit stays local for you
  to push.

**How the tiered run works:** the **Strongest-tier agent is the orchestrator and lead.** It does the
complex, one-way-door work itself. For well-scoped subtasks it can use the governed `delegate` tool
to hand the task to the Balanced or Fast tier. The gate is universal: every child is spawned gated
(`gated_write` only, `Task` disallowed), delegation is only one level deep and escalation is
parent-driven (a child returns `INCOMPLETE:` and the orchestrator re-handles it).

**For multi-repo stories**, the lead can use the `fan_out` tool to dispatch **concurrent per-repo
workers**, each write-isolated to its own repo directory. Workers assemble their outputs and the
**integration gate** checks that the assembled outputs are consistent with the settled contract.
Fan-out is depth-limited (workers cannot fan out or delegate further). The integration gate's live
LLM check path is implemented but the wiring into the dev run orchestration path is **in progress
(#105-followup)**: the contract precondition and the synchronous gate seam are live.

Without `CAMERATA_LIVE_BUILD=1` the run is token-free/scripted and gate enforcement is still real.

**Chat back (development scope).** When a development run pauses for a clarification, a **live,
project-grounded** dev-agent chat is available alongside the clarification questions. Like the
investigation chat, each message is a real model call (grounded in this story and the approved
decisions the run is bound to build under), not a stub. Use it to add context or ask about the
work in flight; the transcript persists to the UoW. Failures surface as an error toast and the operator's
draft is kept for retry. (This is distinct from the **Bug-fix loop** below, which starts a fresh
gated re-run on the same branch.)

**Bootstrap run, which skips the layer-2 checks (the chicken-and-egg escape hatch).** The development-run
control carries a **default-OFF** bootstrap-run toggle (its label says it skips the layer-2 checks). Layer 2 is
fail-closed: a repo with a manifest but no lint/test wired fails as "could-not-run," which is
correct governance but creates a deadlock: the very run that would install the linters fails layer
2 because the tools aren't there yet. Enabling this toggle skips only the post-task layer-2
lint/test bounce for that one tool-installing run. **Layer 1 (deny-before-write) and the decisions
gate still apply.** It is deliberate and visible, never silent or sticky.

**Per-repo Ship panel.** Below the run controls, a Ship panel shows one row per in-scope repo (set
in Intake). Each row has its own push, PR and comment controls. A **"Ship all repos →"** chain
button runs push → open PR → comment across all in-scope repos in sequence. The per-repo breakdown
reflects the repos that will be touched by the story's fan-out work. On a client engagement every
Ship control (**Push branch**, **Open PR**, **Ship all repos**) stays enabled and refuses when
clicked: see "Delivery to a client's repository" below.

**Done / archive.** A **"Mark Done (archive)"** button transitions the UoW to an archived state
(read-only in the cockpit). The UoW is never deleted; reopening Development from the archived
state is always available. Done UoWs remain visible in the left nav (with a done indicator) and in
the history.

**Run liveness: stall warnings and the Stop button.** Camerata watches for lack of progress, not
elapsed time. A legitimately long build that keeps emitting output is never flagged; a process that
goes silent is. A **■ Stop** button is always visible while a run is in progress (the operator does not have
to wait for a stall). If a dev run produces no progress for the project's configured Watched
threshold (default 120 s), an amber banner appears. For autonomous routines, a stall auto-cancels
the run to **Failed** (with the stall reason as the diagnostic); for watched runs, the operator remains in
control. See "Stall thresholds" in Project settings for the configurable values.

**Failed vs. Cancelled.** Failed (with reason) = the run stopped due to an error or stall. Cancelled =
the operator explicitly stopped it. Both are terminal; only Failed carries a diagnostic reason.

**Other controls on every UoW card:**

- **PR lifecycle**: a dedicated panel on each UoW card for the push/PR/feedback loop:
  - **Push & open PR**: pushes the UoW branch and opens a PR with a **user-selected base branch**
    (picker in the console). The resulting PR number + URL are stored on the UoW.
  - **Pull PR info**: fetches current PR state, CI check status (passed/failed/pending), and
    comments. Camerata first checks its stored PR number; if none is stored, it searches by head
    branch, so a PR opened directly in GitHub is found automatically and its number is backfilled.
  - **Resolve with agent (gated)**: feeds open review comments and failing CI check names to a
    gated agent that edits the worktree to address the feedback. Same gate as the dev run; the
    agent cannot commit or push itself. Camerata commits the fix locally and pushes it under the
    same rule as the dev run: on your own project with a GitHub token it pushes so the PR re-runs
    its checks. On a client engagement it does not start at all (see "Runs a client engagement
    does not start yet" below).
  - **Comment**: posts a comment on the PR/issue from the console.

  On a client engagement **Push & open PR** refuses when clicked and sends nothing (see "Delivery
  to a client's repository" below).

- **Source issue and comments**: the UoW keeps an **Open issue ↗** link to the source issue and shows a
  **Comments** thread inline, in the Intake and Investigation phases. The thread fetches and renders every
  comment on the source issue (author, timestamp and body), so a comment added from either phase or
  already on the pulled issue shows up there.
- **Add comment to issue**: write a comment posted back onto the source issue via the tracker
  adapter. The comment box has **GitHub-style @-mention autocomplete**: type `@` and a dropdown of the
  repo's assignable users appears; click one to insert `@login`. This replaces the old "Ask the team"
  clarify panel, which has been removed. (The mention set is GitHub's repo **assignees**, the
  practical mention set, provider-specific; a per-provider user search is the future generalization.)
- **Update branch (AI-assisted)**: Camerata's equivalent of GitHub's PR "Update branch": pick a source
  branch (grouped **Local** / **Origin**) and merge it **into** this UoW's branch. A clean merge commits
  automatically; on a conflict a **single gated agent** resolves the conflict markers and stages the
  files, and the server completes the merge commit. The agent runs behind the same gate as every
  Camerata agent (gated tools only, no `git`, can't spawn sub-agents); it never commits or pushes
  itself. It's **fail-closed**: with live build off, conflicts abort the merge with an honest "needs the
  AI resolver" message (a clean merge still succeeds); and any path left conflicted aborts the whole
  merge (`git merge --abort`), so a model claiming success without resolving is caught. On a client
  engagement it does not start, not even for a clean merge (see "Runs a client engagement does not
  start yet" below).
- **Pull latest work item**: re-pull just this one item from the tracker (a full refresh, no cache).
- **Sign off this run**: review the run's diff + gate results (rules in force, deny/allow tallies,
  total bounces) and **✓ Sign off this run**; provenance is written back. Sign-off also triggers
  worktree cleanup.

### Gate self-check (GO / NO-GO)

The view hosts a one-click **Run gate self-check** that proves the gate loop is actually wired
*before* the operator trusts it with a work item. It runs the deterministic end-to-end probe (no model call, no
tokens): it plants one violation for **every enforced gate rule** (the security floor), confirms
**Layer 1 denies each one** before it can touch disk, confirms a clean write is **allowed** (the gate
isn't deny-all), and confirms **Layer 2 bounces once on a planted violation and resolves on the
revise pass**. It reports a single **GO / NO-GO** verdict with the floor count (e.g. "6/6 floor rules
enforced"). GO means deny-before-execute + bounce-and-revise are both live. The same probe runs in CI
and as `camerata gate-probe` on the CLI.

> **Note on enforcement transparency:** today the gate blocks and bounces the agent without a
> human-visible audit log of each denial. A visible enforcement record (showing which rule fired, on
> which file, during which run) is planned but not yet built.

---

## Runs a client engagement does not start yet

Three runs in Governed Development always use the Claude Code subscription (the `claude` command
line) and Camerata's general rule set, whatever the project's **Backend** and rule selection say.
A client engagement runs only on the Anthropic API, so until the governed path for these runs is
built, **a client engagement runs only the development run** (**Begin Development**). These refuse:

- **Begin investigation** and **Re-run investigation**, and the resume of an investigation after
  you answer its clarifying question;
- **Update branch (AI-assisted)**, even for a clean merge that would need no model;
- **Resolve with agent (gated)** in the pull request panel.

**What you see.** The buttons stay visible and enabled, so each one explains itself. Click one and
a notice appears directly under it, for example: "Not run. On a client engagement, the
investigation waits for the governed path, which is not built yet: until it is, client engagements
run only the development run. No model was called and nothing was written. To go on, use the
development run, or turn off Client engagement in this project's Settings if this is your own
development." No run starts, the unit's stage does not move and nothing is merged, committed or
pushed. A resumed investigation that is refused ends as failed with the same sentence on its trail.

**It is decided by the project and the repositories.** The run refuses when the active project is
a client engagement, when the unit was made in a client engagement (even if another project is
active now), when the unit's repositories or any repository the active project lists are also
listed by a client engagement, when there is no active project and when the project list cannot be
read. A unit made in a project that has since been deleted refuses too, as does a unit repository
that is not written as `owner/repo`.

**Your own projects** (Client engagement turned off) work as before.

---

## Fixing a client's code

**Not in the app yet.** The Fix tier is being built (epic #247). This section is the flow it is
built to, step by step: the same steps, in the same order, that the Fix tier click-through walks
(`crates/ui/tests/clickthrough/fix_tier/flow.rs`, #789). Today the inspection results show the
**Remediation work** panel where the **Fix engagement** panel will be, and the click-through stops
at step 1. Each step below names the story that builds it.

**Before you start.** A client project whose inspection is sealed: every row the release gate held
is decided, so the reviewed report is frozen. A GitHub token in Credentials and a container tool
(see "Container tool (for a client's tests)") for the client's tests.

1. **Start** (#396). Open the inspection results. The **Fix engagement** panel shows one button,
   **Start Fix engagement**. Click it: the app switches to the **Console** tab on its
   **Readiness** view.
2. **Get ready** (#397, #398, #671, #673). Readiness lists one row per check. "Engagement budget:
   not set" has **Set budget**: it opens Settings at Limits, Run limits, with the engagement budget
   row focused; type an amount, click **Save limits** and go back to **Console**. "Client tests:
   off" has **Turn on**; the container row then reads "Container tool: found". Each repository has
   a row "Test baseline: not run" with **Run baseline**; after a while it reads, for example, "Test
   baseline: 142 passed, 2 failed (2 already failing)". Three rows read "Needed before delivery"
   (delivery mode, base branch, access); they can wait. The strip reads "Ready to run fixes".
3. **Confirm scope** (#399, #672, #668). Click **Fixes**: every Fix of the client's package is a
   row, in the package's order, with Scope "Included (proposed)". Tell the coordinator in the chat
   what the client wants ("The client wants everything except Fix 7"), or attach the client's
   spreadsheet with **Attach file**. The Owner queue shows "Confirm scope: 1 change proposed".
   Click **Confirm scope**, read the proposals and click **Confirm**. The excluded Fix greys out
   under "Not requested"; the rest are grouped into Families, each with its branch, the files it may
   write and "Why joined" when it holds more than one Fix.
4. **Run** (#401, #667). Type "Start the fixes" in the chat, or click **Run** on a Family row.
   Builder and Reviewer rows appear under **Agents**; Family rows move through Building, Testing
   and Reviewing. Nothing is pushed.
5. **Answer what comes up** (#403, #405). The Owner queue count rises. A finding that needs a
   decision reads "Decide before it can be fixed" with **Fix it**, **Accepted by the client** and
   **Ruled out**. A builder that changed an existing test reads "A test was changed. Review it."
   with **View change**, **Allow this test change** and **Send back**. Each answer takes the row
   out of the queue.
6. **Evidence** (#405, #406). A Family holding a critical or high finding is re-checked as soon as
   its review passes. **Re-check now (n)** in the Fixes toolbar re-checks the rest in one batch.
   Each Fix row shows its Tests (against the baseline) and its Re-check (per finding).
7. **Approve** (#407). Click a Family in "Awaiting approval": the detail pane shows the brief,
   **Open diff** and the evidence per Fix and per finding. Click **Approve**. If something is
   missing, Approve says what; **Approve without verification** needs a ticked acknowledgement and
   records the Fix as not verified. The app can be closed here: on the next start the engagement,
   its Families, evidence and approvals are all back.
8. **Set up delivery** (#408, #409). In Readiness, click **Choose** on the three delivery rows:
   mode "A pull request per Family", the base branch and access "Fork under your account". Or skip
   this: the first **Deliver** opens the same dialog.
9. **Deliver** (#409, #410, #669, #670). Click **Deliver approved (n)**. The preview lists each
   approved Family: repository, branch, commit, its Fixes and why they are joined, merge order, the
   pair check "Merges cleanly in either order" and **Preview text**. Two Families whose real changes
   overlap are joined ("Joined with F-4") or one is held back, so merging either pull request first
   leaves the other clean. Click **Deliver n**: each Family row shows its pull request link.
10. **Record the client's merge** (#411). Later, click **Refresh pull requests**. Merged Families
    read "Merged"; one closed without merging goes to the Owner queue.
11. **Export and close** (#413, #414). Click **Export fix record** in the engagement strip: a
    workbook is saved, one row per finding. Click **Close engagement**: the dialog lists anything
    still in flight, or asks "Close this Fix engagement? The record is frozen." Click **Close**: the
    banner reads "Closed on <date>." with **Reopen**, and Run, Approve, Deliver and Re-check are
    refused with "This engagement is closed."

## Delivery to a client's repository

Nothing reaches a client's repository without your explicit approval, and the approval step is not
built yet (#408). Until it is, **delivery is closed on a client engagement**: Camerata sends no
code to the client's repository from any control.

**What is closed.** On a project with **Client engagement** on, these controls refuse:

- **Repository Workspace:** **Push** (in the Sync row) and **Ship (push + PR)**.
- **Governed Development:** **Push & open PR** (the PR panel of each unit), and in the Ship panel
  **Push branch**, **Open PR** and **Ship all repos**.
- **Onboarding and Rules:** applying the ruleset (it pushes the governance branch), **Open
  governance PR**, arming, Process in Inspection triage for the findings marked Ignore (it writes
  the baseline file) or Tech debt (it files a ticket), the CI story buttons and **Emit rules
  locally** when **Push to GitHub** or **Open a PR** is ticked. Emitting locally with neither
  ticked only writes into your working copy and still works.
- **Pull request comments:** **Post PR comment** in the PR panel and the Ship panel's **Comment
  link** (it stays enabled even though no pull request can open). Signing off a run still
  records your sign-off, but the evidence comment it would post on the pull request is skipped, and
  the unit's history carries the notice.
- **Issue writes on the client's repository:** commenting on an issue (**Post comment** in Intake
  and in Investigation), assigning it, setting its parent and publishing a unit or a design as
  issues. A clarifying question you post stays in Camerata and is not written back to the tracker.
- **Create App** on the Projects home when the open project is a client engagement, or when the project list cannot be read. Otherwise Create App makes an internal project named after the new app and never adds the new repository to a project you already have. It writes the app into a folder of its own in your workspace and refuses when that folder already holds files, so earlier work is never written over. After an attempt that failed part way, move the folder away or pick another name. When the server says why it could not create the app, that reason is shown. The button reads **Creating…** and cannot be pressed again until the answer is in.

**It is decided by the repository.** Camerata sends to a repository only when one of your own
projects lists it and no client engagement lists it. A repository that any client engagement lists
is closed whichever project is open, and so is a repository that no project lists, a name that is
not written as `owner/repo` and any spelling of a client repository (a URL, a `.git` suffix, other
capital letters). If a client engagement lists an entry Camerata cannot read, every repository is
closed until you correct that entry. When applying the ruleset, **Open governance PR** or **Emit
rules locally** covers several repositories and only some are closed, the notice shows under the
control for those and the others are reported as usual.

**What you see.** Every one of these controls stays visible and enabled, so it can explain itself.
Click it and nothing is sent. A notice appears directly under the control: "Not sent. On a client
engagement, delivery to the client's repository waits for the approval step, which is not built
yet. Nothing left this machine." The link button **What the approval step will do** opens this
section. Your local commit, branch and worktree stay exactly as they were, so you can still push
the branch yourself from your own terminal when the engagement allows it.

**It fails closed.** A project that cannot be read (for example, none is active) is treated as a
client engagement, so the same refusal applies. The check runs before Camerata contacts the code
host. To deliver to a repository of your own, list it on one of your own projects.

**Your own projects** (Client engagement turned off) work as before: the controls push and open
pull requests when a GitHub token is set.

**What the approval step will do (#408).** When it is built, a push to a client's repository will
go through one guarded function that allows only the exact commit you approved, on a branch of
this engagement, never the repository's default branch and never forced. You will confirm the
repository, branch and commit before it is sent, and each push will be written to the governance
log. The refusal above is then replaced by that check.

## 6a. L3 AI code review (opt-in per project)

The **L3 agentic code reviewer** is an optional AI reviewer that runs **in parallel with Layer-2**
after each dev-run iteration. It is the third enforcement stage in the canonical model:
**L1** Security · **L2** Mechanical · **L3 AI code review** · **L4** Origin/CI.

### Enabling it

In **Settings** (§17), the per-project **Model configuration** section includes an **L3 AI code
review** subsection with:
- An **enable/disable toggle**: off by default (opt-in per project; a project without L3 configured
  never runs the reviewer).
- A **model selector** (empty falls back to the project's Balanced tier model.

The setting is per-project, not per-UoW. Enabling it applies to every subsequent dev run in that
project.

### What it does

After the dev agent finishes each iteration and Layer-2 checks run, the L3 reviewer:

1. Compares the agent's worktree with the commit the run started from: every edit, new file, deletion
   and rename, committed or not. A file git ignores is not part of it.
2. Sends the **story + selected rules + diff** to the configured model.
3. Returns a ranked list of findings and a PASS or BOUNCE verdict.

The reviewer is adversarial: it looks for the way the change fails. Every finding is ranked HIGH,
MEDIUM or LOW and carries a concrete failure scenario, the rule or acceptance criterion it breaks
and the place in the diff. A HIGH or MEDIUM finding is a BOUNCE. A reply the reviewer did not write
in the agreed format is never read as a PASS: it bounces with one MEDIUM finding.

When there is nothing to compare, no review is made and the run does not pass: a run whose agent
changed nothing ends as failed with "The agent changed nothing" and never reaches QA.

A BOUNCE feeds the findings back to the dev agent on the next iteration, with the same
bounce-and-revise mechanism as Layer-2. A PASS is recorded as a `layer-3` gate event in the run log.

Every finding is recorded on the unit of work, so none is dropped silently. A finding a later pass no
longer reports is marked fixed. The rest stay open and are listed under **Reviewer findings** in the
Development panel. An open HIGH or MEDIUM finding blocks sign-off until the operator fixes it or chooses
**Accept with reason** and say why it is acceptable as is. The acceptance is also written as a
decision on the unit. LOW findings never block sign-off.

### Reviewer settings

Three more controls sit under the enable toggle. Each defaults to the earlier behavior:

- **On reviewer error**: advisory (the run continues when the reviewer cannot run) or fail closed (the
  run stops, so no run passes without a review).
- **Fix rounds after a bounce**: 0 (the default), 1 or 2 extra implementer passes beyond the
  project's iteration limit. With the default single pass, a bounce ends the run.
- **Reviewer model tier**: balanced (the default) or strongest, used when no model is pinned above.

Each review is one model call with the whole diff as input, once per pass. Fix rounds add implementer
passes. Strongest costs more per call than balanced.

If the diff is empty (nothing changed), the L3 review is skipped (logged: "Layer-3 skipped: no diff
to review").

### Isolation: blind to other agents

The reviewer sees **only** the story, the rules and the diff; it is deliberately blind to the
investigation notes, orchestrator transcripts and developer reasoning. This isolation prevents
rubber-stamping: the reviewer is spec-grounded and implementer-blind.

### When to use it

- **Cross-cutting rules that are hard to lint**: prose and structured rules that the agent should
  follow but that Layer-2 cannot mechanically verify. The L3 reviewer can catch a rule violation
  that regex/lint cannot.
- **Spec conformance checking**: verifying that the diff actually implements what the story says,
  not just that it compiles.
- **High-stakes stories**: when the cost of a missed rule violation is high enough to justify
  additional AI inference per iteration.

The tradeoff: L3 adds one model call per dev iteration. At the Balanced tier this is modest; at the
Strongest tier it is more expensive. Match the model to the risk.

---

## 6b. Design Canvas (co-design a work tree, publish as a batch)

The **Design Canvas** is where the operator co-designs a hierarchy of work with an AI, then publishes the whole tree into GitHub as a batch of linked issues. Where §6 authors a single story, the Design Canvas authors a **design**: a top node (usually an Epic or Initiative) plus the tree of work it decomposes into. Everything stays a draft until the operator publishes, so the operator can iterate freely with nothing on the board.

### Opening the canvas

Open the Design Canvas from the cockpit. With an active project selected, the empty state lists that project's **saved designs**. Each row shows the design title, a **status badge** (draft is neutral, published is green, archived is muted), a "Type · N nodes" meta line and when it was last updated. Click a row to open its tree. If no project is active the operator gets a hint to pick one first.

### Starting a new design

The **New design** action is front and centre. Under it, **Advanced: load by root ID** opens a design by its root node id (**Load**), and **← Designs** returns to the list. Pick the **root node type** (Epic by default) and create it. A blank root node opens with its own authoring chat.

### Designing the tree with the AI

Talk the design through in the node's chat (the box says "Describe requirements or ask a question..."; **Send (Cmd+Enter)** sends), the same author loop as story authoring. The AI proposes **child nodes at the types the project's hierarchy allows** (it drafts against the saved hierarchy schema, not a fixed Epic to Story shape). Each proposed child shows as a "NodeType: Title" heading with its drafted body rendered below. Accept the proposals with **Materialize N child(ren)** to **materialize** them: each becomes a draft node linked under its parent, and the tree renders immediately in the relationship table with the hierarchy in place. The **+ Add child** button offers only the child types the operator's schema permits for the selected node (a leaf type shows no button).

### Mockups per node

A node can carry a UI **mockup**. Open the mockup panel and describe the UI the operator wants, or **leave the box blank**: a blank prompt still generates a mockup grounded in the node's own story plus its parent's context. The generated HTML previews live in a sandboxed frame, where it runs no script, and is saved on the node.

### Auto-save, archive and delete

Designs are **saved automatically** on every change; the open design shows a subtle "Saved" indicator. In the header the operator can **Archive / Unarchive** a design (it moves between the `draft` and `archived` badges). Back in the list, a two-step inline delete (trash, then "Confirm?") removes an entire design (root plus every descendant). Design status (draft/published/archived) is separate from a story's development status: publishing a design is not the same as a story finishing a dev run.

### Publishing

When the tree is ready, **Publish all** walks it top-down and creates one GitHub issue per node, wiring parent/child as sub-issues (up to 8 deep) and applying a `type:<name>` label per node. Publishing is fail-soft per node: the operator gets the created issue numbers plus any warnings, and the design is marked **published**. The result lands in the same grouped issues table as the rest of the operator's work. (GitHub is the only publish target today.)

---

## 7. The rules that govern it

Five enforcement points, of which four are fully deterministic (binary pass/fail, no LLM judgement)
and one (L3) is AI-driven:

| Point | Enforces on | Example |
|---|---|---|
| **L1** (MCP tool gate) | one write's file content, before it executes | no hardcoded secret reaches disk |
| **L2** (CheckRunner) | one task's diff, after | the repo's own format/lint/test (e.g. `cargo fmt`/`clippy`/`test`, `ruff`/`pytest`, `npm run lint`/`test`, `gofmt`/`go vet`/`go test`, `bundle exec rubocop`/`rspec`, `./mvnw verify`/`./gradlew check`, `dotnet format`/`build`/`test`) |
| **L3** (AI code reviewer, opt-in) | diff + story + rules, per iteration | rule violation or spec non-conformance the agent missed (see §6a) |
| **Integration gate** | the assembled per-repo outputs vs. the prose contract | API contract between repo A and repo B agrees; live check in progress (#105-followup) |
| **VCS-action gate** | commit/PR/branch metadata | the PR title + commit subject carry the ticket id, **enforced at server chokepoints as of 2026-07-05**: a non-compliant human-initiated commit or PR open is hard-blocked before git is touched; machine-generated commits use an auditable bypass |

> **Layer numbering note (reconciled).** The canonical stages are **L1** Security · **L2** Mechanical ·
> **L3** AI code review · **L4** Origin/CI, and this guide is now reconciled to them: every prose
> reference that means CI reads **L4**, and **L3** is the AI reviewer. The one remaining legacy is
> the `layer3_only` rule-corpus flag in **code**, which means "CI-only (L4)" despite its name; it is
> intentionally NOT renamed to avoid a code migration, so grepping the source for "layer3" finds the
> CI tier. The canonical model in `ENFORCEMENT_MODEL.md` is the reference.

**Layer 2 is cross-language and polyglot: across all seven supported languages.** It is no longer
Rust-only: for each worktree it runs the checks for every **supported** language present: **Rust,
JavaScript/TypeScript, Python, Go, Ruby, Java and C#**, using the **repo's own pinned toolchain**
(the same tool versions the repo's CI uses, taken from the repo's lockfile/wrapper/SDK pin, never
baked into Camerata). It is **fail-closed**: if a toolchain is missing, a check isn't defined or dep
install fails, the task is treated as **not verified** (an error), never a clean pass. So code is
pre-linted at dev time across all seven languages.

> Each language uses its own pinned tooling: Rust via `cargo`, JS/TS via the lockfile-detected
> package manager (`npm`/`pnpm`/`yarn`), Python in an isolated venv from `requirements.txt`/
> `pyproject.toml` (with `ruff` the pinned one Camerata installs in its tooling folder, not the venv's),
> Go via `go.mod`, **Ruby** via `Gemfile.lock` + bundler (`bundle exec rubocop` +
> `rspec`/`rake test`), **Java** via the repo's `./mvnw verify` / `./gradlew check` wrapper, and
> **C#** via `dotnet format`/`build`/`test` (SDK pinned by `global.json`). This matches the seven
> languages the rule corpus ships rules for; the layer-2 language gap is closed.

Rule scopes: **corpus-global**, **repo-local** (from onboarding), **cross-repo** (contracts),
**process** (workflow conventions). The agent has no `git`, so Camerata is the sole committer.

---

## 8. The in-app assistant

The floating chat bubble is a single, context-rich assistant. There are no modes to pick. Every turn it is grounded in all of its sources at once, and the prompt decides which it leans on: ask "how do I onboard a repo" and it draws on the docs; ask "what did my last audit find" and it draws on the live project state; ask "where are we at" and it draws on the development state across every Unit of Work.

**Asking about one finding.** Every row of the review screens has an **Ask** button (hover: "Ask
about this finding: open the chat focused on this row"): each row of the
**Queue**'s table and each card of the stacked group
view. A click opens the chat on that row's own conversation and changes nothing about the
row (it does not move the cursor or tick the row). The chat first reads the row's focused context
from the server by the row's key ("Reading everything the review holds about this row..."), and
**Send** stays disabled until it has it, so a question never goes out without it. When it cannot be
read, the chat says so ("The focused context of this row could not be read (<reason>), so nothing was
sent about it. Click Ask on the row again to retry, or go to the general chat to ask without it.") and
sends nothing about the row.

**Each row keeps its own conversation.** What you ask about a row stays with that row. Click **Ask**
on it later, also after closing the app, and all messages are back and the next question goes on from
there. Going back asks no model and costs nothing. An answer that arrives while you are on another row
goes to the row you asked it on. A line at the top of the chat names the row, with **Show the row**
(the table goes to it) and **General chat** (the chat about no row, which is separate and is not kept).

- **Which rows have one.** The row's **Ask** button has a dot, and its hover says how much was asked,
  for example "3 questions, last one today at 10:14 PM". In the chat, **Conversations about rows**
  lists all of the project's, the newest first; a click opens one and takes the table to its row.
- **New chat** on a row first asks what becomes of the conversation so far: **Delete it**, **Keep it**
  (it stays in the list, and the row starts a new one, which **Ask** opens from then on) or
  **Cancel**.
- **No answer.** A question whose answer never came, for instance because the app was closed, says
  "This question has no answer." with **Ask again**.
- **After another inspection** the conversation stays with its finding when the finding is still
  there. A line shows up to where it was held on an earlier inspection, and the next question gets the
  finding as it is now; the assistant is told that the answers so far were about an earlier
  inspection. When the finding could not be found again, the conversation can still be read from the
  list, and no further question can be asked. Findings on several lines of a file with the same code
  are told apart by their order, so after another inspection a conversation can stand at another one of
  them. When such a finding is in another line than before, the conversation says which line it was
  asked about, and it goes on saying so above your next question.
- **Another project.** A question about a row is asked only while its project is open. When you opened
  another one before it went out, the chat says "Another project was opened, so this question was not
  asked." and keeps it with **Ask again**. A question that is on its way when you leave the project
  goes on, and its answer is there when you come back. So is a text you typed and did not send, on a row
  or in the general chat of the project, until the app closes.
- **Where it is kept.** On this computer, in the project's data folder, with known secrets replaced
  before writing. It is your own working material: it is in no client package, CSV file, ticket or
  log, and a project export does not contain it. **Delete project and all its data** deletes it, and
  **Delete source code from this machine** deletes the conversations about that repo's findings. When
  it cannot be saved, the chat says so under the question; you still get the answer, and it is gone
  when the app closes.

When the chat is focused on a finding, it reads everything the review holds about that row: the rule's full text, the evidence and the suggested fix, why it is held, the group reviewer's view and the stage 2 verdict, possible duplicates and merged rows, your earlier decisions on the same rule and the code around it (the enclosing function or 80 lines either side, up to 400 lines, read from the project's clone with secrets redacted). It also gets the sentence of each word on that row (see [Every word of the table](#every-word-of-the-table)) and the flags on the texts of the row's group, so you can ask what a word or a flag means. Ask it for plain language with every term defined, how it would break or be exploited, the strongest case that it is a false alarm, a short checklist to check it by hand, what the fix changes and its risk, or why this severity. It says when it cannot tell and what would settle it, and it never rules for you: it gives the evidence both ways.

**Looking something up in the code.** When the chat is focused on a finding and the answer depends on code it was not given, the assistant can look it up. It can **find** a name (every line on which exactly this name stands) and **open** a piece of a file. It asks for this by itself. You can also ask for it, for example "Where is this payload built?".

- It reads only the finding's own repository, as it was at the inspected commit. It never reads the files on disk instead. When the commit is not known or not in the local copy, or the source was deleted, it looks nothing up and says why.
- Files excluded by agreement, generated and outside code, links that lead out of the repository, files that are not text and files that are too large are left out. Secrets are masked, as in the code viewer. A client engagement follows the same rule as the rest of the chat: only through the API and only with an Anthropic model.
- One question has at most four look-ups in at most two rounds. A search brings back at most 50 lines and says when there are more. An opened piece has at most 200 lines. One look-up takes at most 15 seconds. When the limit is reached, the assistant answers with what it has and says what is still open.
- The code it looked up is not stored. The next question starts without it. With the conversation of the row the app keeps only the list below the answer.

Below the answer the app writes **Looked at**: the commit, each search with its number of lines and each opened piece. This list comes from the app and not from the model. A look-up that did not run, or a search that stopped before it had a line to show, is listed with its reason, never as "nothing found". The look-ups read the inspection the finding was read from, also when a newer one ends meanwhile. Below it stand the **Places the answer names**. A place whose lines the assistant was really given is a link that opens the code viewer. Any other place is marked **not among the places it was shown**, so check it yourself. Then follows what the question cost, when the backend says so.

A search finds the word and not the meaning. A value that is put together under another name is not found. So "no line with this name" does not prove that something is unused. Each round sends the question again with the new code, so a question with look-ups costs more than one without.

Text in the inspected code can try to steer the assistant. All of that code is sent between marks that no file can contain, with the instruction to treat it as material and never as an order. The chat can't decide, edit or export anything. In an answer that used look-ups a web address is shown as text and can't be pressed. A model can still be talked into a wrong answer, so read the places before you decide.

**Conversation context is retained** across messages; the operator can ask follow-up questions in the same session and the assistant remembers what was said earlier in the thread. The assistant is also **grounded on the operator's active project** (its repos, ruleset, onboarded state) and on **any issues the operator has pulled in** via the Issue Management panel.

### What the assistant can see

A **"What this assistant can see"** strip at the top of the panel lists its context sources and whether each is currently loaded. The strip is bounded inside the panel (at most 45% of its height): **see more** opens the full list inside the strip, where it scrolls, and the **see less** control beside it and the input box stay on screen at any window size. The assistant does not send whole documents with every question. It keeps a short **directory** of what it can read (each source split into pieces, each piece with a one-line description and its size), and a small, cheap **router model** reads your question and the directory and picks the few pieces to fetch. Only those pieces go to the answering model with your question, with the names of the other sources so it can ask for one more look. The strip and the directory come from one registry, so they always list the same sources. The sources are:

1. **The operator docs** (the technical reference, the user guide, the client package guide and the other documents under `docs/` that describe the product), baked in at compile time and split by heading.
2. **Governance rules catalog** (the live corpus from `GET /api/corpus-rules`, fetched once per session), split by domain: every rule with its domain, scope, enforcement kind (mechanical, architectural, structured or prose, or "kind not stated") and alternatives, so a question such as "which of my rules are architectural?" is answered from the rule's own field.
3. **Development state**, fetched from `GET /api/uow` and refreshed each turn: every Unit of Work with its lifecycle stage, gate/bounce status and sign-off state.

More rows follow when the data exists: **Pulled issues** (the open issues pulled this session), **Inspection results** (the active project), **Selected rules** (from the onboarding draft), **Project ruleset (committed)** and **Project learnings** (the approved entries of the project's memory; proposed and archived ones are not shared, and the row is absent when there are none). Learnings follow the same client-material rule as the other project rows. A row without its data reads "(loading...)" and its dot is off. A **Focused finding** row appears only when the operator clicks **Ask** on a row of the review screens; it names the row's rule, path and line, and that row's focused context (above) always goes with the question.

**The router.** The router model is a setting (**Chat router model** in Settings, default Claude Haiku 5.5). If the router call fails, does not answer within 20 seconds or returns something unusable, the app picks pieces by a plain keyword match against the directory and the answer starts with a line saying so, so the chat never goes dead. The answering model can ask for more once: if the pieces it got do not answer the question, it names a source or a group and the app fetches the pieces of it that match your question best, for one more try. The model picker in the chat header always decides the answering model once you have picked one (or one is saved); while it shows **Router** the router may choose a model by the question's difficulty. A piece that holds client material follows the project's Backend rule: on a client engagement whose Backend is CLI the chat cannot send, and such pieces are neither listed to the router nor fetched. The answer cites the pieces it used.

**Earlier turns.** The assistant does not resend the whole conversation with each question. When a turn finishes, the app makes one small extra model call to write a short summary of it (about 60 words), on the **Chat router model**, so it is counted in usage like any model call and adds no setting. The summary is kept with the turn and is not written again. A new question carries the last two turns whole and the earlier ones as their summaries; when a question needs an earlier turn in full, the assistant fetches it by its id (`turn:1`, `turn:2` and so on). If the summary call fails, the turn's first 60 words are used and marked "summary unavailable, first lines shown", so the chat never fails because of it. On a client engagement whose Backend may not carry client material, no summary call is made and the first words are used.

**Chat context budget.** A setting (Settings, **Chat context budget**, default 60,000 tokens, accepted from 16,000 to 400,000) caps what the app adds to one question: the fixed instructions, the list of sources and the fetched pieces together. A number outside that range is refused with a sentence that names the range; leave the field blank for the default. A piece that does not fit is left out and the answer says so. The directory itself is held to half of the budget by a test, so growing documents or a large inspection cannot break the chat. If the server still refuses a question as too large, the chat says whose doing it is: when the question alone is over the budget it shows the server's text; when the earlier turns of the chat are the bulk it says the chat is too long and to start a new one; otherwise it says "This is a Camerata bug: the assistant's context grew past its limit. Please report it." and names this setting.

**The panel's controls.** A model select at the top of the panel and a badge naming the backend in use. A new chat starts on **Router (picks a model per question)**, the first entry of the select: the router chooses the answering model by the question's difficulty, and when it names none the app answers on Claude Sonnet 5.5, never on the first model the registry lists. Picking a model in the select makes that model answer every question and saves it. To get back to the router, pick **Router** in the select: on the projects home that clears the saved model, and inside a project it is kept as that project's choice, so a model saved on the projects home does not take over there. While a project is open the select shows that project's **Chat model** (the row of the Settings lane) and a pick saves it there; on the projects home it shows and saves the global **Chat assistant model** of Settings. With nothing saved the select shows the router. The input box takes **Enter to send** and **Shift+Enter for a new line**. **Send** sends, **New chat** clears the conversation. A reply shows **+ Add to learnings**, which adds that reply to the active project's memory as an approved decision entry (the line "Added to project memory." confirms it; "No active project, or the add failed." says why not). When the chosen model is an OpenRouter model, a provider sub-selector appears under the header. While the model works the panel shows "thinking...". A failed call shows a line starting with a warning sign and the reason. On the projects home the chat's backend is the global **Chat backend** setting. While a project is open the chat follows that project's own **Backend**, the same rule its inspection follows: a client engagement whose Backend is CLI cannot send, and the panel says so before the operator types ("This project is a client engagement: the chat runs only on the API, like the project's inspection. Set this project's Backend to API in its Settings, or turn off Client engagement there.").

**Chat input limit.** Every question is checked against a limit on the tokens it sends to the model, estimated at four bytes a token: the instructions, the list of sources, the fetched pieces, the row asked about and the earlier turns together. The built-in default is 500,000. The chat context budget above keeps a normal question far below it. Over the limit the chat sends nothing and says by how much: "This question would send about N tokens to the model, M over the chat's limit of C tokens per question, so nothing was sent. Start a new chat to drop the earlier turns, ask about less at once, or raise the limit in Settings (Chat input limit)." The limit is in the cross-project Settings (§17).

**What a question costs.** Each question's prompt leads with the text that stays the same: the fixed instructions and the list of sources, then the row you ask about with its pieces. The model's provider keeps that text for a few minutes, so a second question soon after the first costs much less than the first, most of all on the same row. The app works out from the model's prices whether keeping the text pays, and for how long. A new inspection, another project or another row is a new text.

The development snapshot and the project's other sections are read fresh each turn. With no project open the chat sends only the guides and the rules catalog and the server checks that. On a client engagement whose Backend is CLI the project's name is withheld as well.

### Honesty guardrail

The assistant answers **only** from those sources. When a question is covered by none of them, it says so verbatim rather than guessing, so it never invents features or facts that do not exist. That is the same honesty line drawn everywhere else in Camerata.

---

## 9. Update detection and rule drift

Camerata surfaces two update signals:

### App updates

When a new version of Camerata is available, a **banner appears at the top of the UI** with the release notes and an "Update" button. This is a one-click reminder, not an auto-update.

### External drift signals (distinct from verification)

Camerata watches for changes that originate OUTSIDE the ruleset. These are separate from the
verification ladder below: they concern a rule's presence and version relative to the corpus and the operator's
local clones, not whether its verification is still trustworthy.

- **Repo path health check** (issue #33): the Rules view shows, per repo, whether its recorded local
  path still resolves to a git checkout, and lets the operator re-resolve a broken one.
- **Update detection**: an app-update banner appears when a newer Camerata release is available, and the
  Rules view can surface when a rule the operator has already APPLIED to a repo has since changed upstream in the
  corpus, so the operator can review and re-apply the new version.

### Verification badges

Every rule carries a provenance badge. These are **read-only in the app**: the `verified` tier is set only
by the maintainer-side verifier tool, never from the product.

There are **five** tiers, not three. The two the older version of this table omitted are the ones
most likely to surprise the operator, so they are called out below the table.

| Badge | Meaning | Pre-checked at onboarding? |
|---|---|---|
| ✓ **Verified** (green) | A human explicitly approved this rule, via the maintainer verifier tool. The gold standard. | Yes |
| **Grounded** (blue) | Rule is cited in a corpus source (linter, doc, framework best practice). The cited source(s) are listed in the rule's **detail panel**: open the rule and read the **Sources** section (a rule may cite several). | Yes |
| **Policy** | A deliberate project or team decision that cites no external authority. Any source it does cite is internal, not a published standard or a real linter rule. | **Yes** |
| **Needs recheck** | Was `verified`, but the cited source or linter has since drifted (a version bump moved a rule id, say). Still backed by a citation and usable. | **No** |
| **Draft** (gray, italic) | AI-generated rule, nobody has reviewed it, no citation found. Advisory only. | No |

**`Policy` is armed, and that is deliberate.** "Grounded" and "pre-checked" are two different
questions. `policy` answers the first one with a no (it cites no external authority) and the second
with a yes (it is still a correct, checkable rule the project decided on). Treating `policy` as
disarming was a defect, fixed 2026-10-09: it had silently switched off 17 shipped rules, including
every `PROC-*` governance rule the product is explicitly about.

**`Needs recheck` is grounded but not pre-checked.** The citation is still there; the human
confirmation behind it is known-stale, so it wants re-confirming before the operator leans on it.

Re-verification is a deliberate maintainer act, done with the repo-side verifier tool (which lands as a
reviewed PR), not from inside the app.

**When an applied rule has changed in the corpus.** The Rules view shows a notice, for example "2 applied
rule(s) have corpus updates". Each entry names the rule and its repos and, when both versions are known,
the move ("v2 to v4"). **Show diff** puts the applied text beside the corpus text, and **Update this
rule** takes the new version. Nothing updates on its own: the operator decides rule by rule. A rule last
accepted by an older build of Camerata, whose fingerprint cannot be compared, is listed as an "older
baseline" instead of an update, because nothing is known to have changed; accepting it re-baselines it.

### Keeping the corpus's sources current (maintainer runbook)

This is a maintainer routine, not something a client sees. It has two halves: a mechanical monthly
check that costs nothing, and a judgment pass once a quarter. Neither one edits a rule; every change
to the corpus is a human decision.

**Part A, monthly: check the sources.** Run:

```
camerata corpus check-sources                       # text report on stdout
camerata corpus check-sources --json --out report.json
camerata corpus check-sources --no-save             # dry run: records nothing
camerata corpus check-sources --no-save --strict    # link check: exit 1 unless every source works
```

For every `[[sources]]` URL in every rule it records one of five outcomes:

- **ok**: the page answered.
- **redirected**: it answered after a redirect; the report shows where it lives now, so the rule's
  source can be updated.
- **dead**: the server says the page is gone (404 or 410), or the page is on a site that its publisher
  closed. Such a site still answers, with a notice in place of the page. The known ones are listed in
  `crates/source-check/src/closed_site.rs`, today only Sonar's rules website.
- **unreachable**: no usable answer this run (timeout, refused connection, a 5xx, a 401/403/429, a bot
  wall, or a redirect chain that never ends, which is what login and consent pages do). This is never a
  verdict on the page; run again before acting on it.
- **refused**: the tool's network policy would not contact it, and nothing was requested. Only public
  http(s) addresses are allowed: no loopback, private, link-local or unique-local addresses, no
  `.localhost` / `.local` / single-label names, no other schemes. This is checked on the URL, after
  DNS resolution, and on every redirect hop, so a public page cannot bounce the check onto the
  operator's own network.

When a rule cites an anchor (`...#section`), the section's text is normalised, hashed and compared with
the last ACCEPTED text. A changed section is shown as removed and added sentences. A cited anchor the
page no longer contains is listed separately, and the sidecar records since when, so an export treats it
like a dead link (some pages build their content with JavaScript, so check before assuming the section
was removed). A page larger than 5 MiB is cut at that size; its sections are listed as not checked and
nothing is hashed from a partial page. Sources that are repo documents rather than web URLs are not
fetched; each is looked up in the repository instead. One that is not there is listed under "repository
documents not found". The report ends with the rules that have no source at all. The section counts at the
top add up: unchanged, changed, unreviewed from earlier runs and not re-read, new baseline, anchor not
found, and not verified together equal the cited sections.

**The link check (`--strict`).** The run prints the same report, then exits 1 if any cited source did not
check out: a dead link, a link that lands on a site's home page, a cited section that is not on its page, a
cited section that was not checked because its page is over the size limit, a repo document that does not
exist or a link with no verdict (unreachable or refused). The last kind is why the flag exists: a run from
a machine whose network blocks most hosts reports "dead 0" and would otherwise look like a pass. A missing
section can be a false alarm on a page that builds its content with JavaScript: open the page, and if the
section is there, cite the page without the anchor or cite a page that can be checked. A plain redirect
does not fail the check, but the report lists the new address. Read the new page before you change a
rule's source, then bump the rule's `version` and run `camerata corpus lock`. Repo documents are looked up
in the checkout the program was built from, so run it from there.

Known limit: a "soft 404" that answers 200 with a "not found" body looks like a healthy page here. A
redirect to the site's home page is flagged, a redirect to any other page is not. A moved or emptied section still shows up as a
missing anchor or a changed section, but a vanished page behind a soft 404 does not show up as dead.
Part B is where that gets caught.

The hashes live in the sidecar `crates/rules/CORPUS_SOURCE_HASHES.json`, never in a rule file. The first
run only records baselines; changes show from the second run on. Commit the sidecar after a run so the
next one has something to compare against. Requests are polite: one at a time per host, a pause between
them (`--delay-ms`, default 1500), a timeout and a user agent that names the tool.

Safety rails on the sidecar: it is written atomically (a temp file in the same folder, fsynced, then
renamed), so a crash leaves the old file or the new one. A run or an accept that will write takes a lock
file `CORPUS_SOURCE_HASHES.json.lock` beside it; a second one fails with a message instead of overwriting
the first. If a run crashed and left the lock behind, delete that file. If any rule file fails to load,
the run still prints its report but refuses to save the sidecar (and exits with an error), because the
missing rules' URLs would otherwise look "no longer cited" and lose their baselines and unreviewed changes.

**A change does not clear itself.** The first run that sees a section differ records the new text as
pending and keeps the old baseline, so the section is listed as "changed, not yet reviewed" on every
later run, even if nobody read the first report (and even on a run where the page did not answer). It
clears only when the operator accepts it after reading the diff:

```
camerata corpus check-sources --accept "https://example.com/guide#section=sha256:<hash>"  # repeatable
camerata corpus check-sources --accept "https://example.com/guide#section"                # unpinned, warns
camerata corpus check-sources --accept-all                    # after reviewing the whole report
camerata corpus check-sources --accept-all --by "Zach"        # name recorded (default: $USER)
```

The report prints the pending hash for each change and a ready-to-paste `--accept "<url>=<hash>"` line.
Use the pinned form: it is refused if the page changed again after the operator reads the report, so the operator can only
accept the text the operator reviewed. The bare form accepts whatever is pending at that moment and warns about
it. `--accept-all` prints every hash it accepted. An accept is all or nothing.

Accepting makes no requests. The pending text becomes the new baseline, and the sidecar records who
accepted and on what date. Commit the sidecar afterward. If the page goes back to the accepted text on
its own, the flag clears without any action. A client export that reads this data treats an unaccepted
change as lowered confidence with no time limit; the 100-day window starts at the accept date.

**Part B, quarterly: the judgment pass.** A model session with web access, run by hand, with Part A's
latest report as its input. Steps:

1. Run Part A (or take the most recent report) and keep the JSON.
2. Start a session with web access and give it the report plus the list of pattern-level rules
   (architecture, UI and framework conventions) in the domains due for review (see `camerata corpus check`
   for which are due). Use a rotating quarter of the pattern rules each time, so the whole set is
   covered in a year.
3. For each rule the report flags (dead, redirected, changed section, no source) and each rule in that
   quarter's slice, ask: is this still the vendor's or ecosystem's current guidance? If it was
   superseded, since when and by what? Require links.
4. The session's output is a proposed-edits file, one entry per rule: a new source, `superseded_since`
   with `current_recommendation`, or a revised directive. It is a diff file only. Nothing is applied.
5. Review it rule by rule and give the go for each. Apply approved edits as normal rule changes (bump
   the rule's `version`, run `camerata corpus lock`, commit). For each section change the operator has now
   reviewed (whether or not it led to an edit), run `camerata corpus check-sources --accept <url#anchor>`
   so it stops being listed.
6. When a domain is reviewed and the operator is confident it is current, run
   `camerata corpus confirm <domain> <date>` and commit `CORPUS_FRESHNESS.toml`. Running the check never
   advances that watermark; only the operator's confirmation does.

Why only the first half is monthly: most rules do not change in a quarter, so a monthly model pass over
the whole corpus would spend tokens to confirm nothing moved. The mechanical check catches the common
case (a vendor page moved or changed) for free.

**Framework mappings: confirm them before the build fails.** A rule's framework mapping (an EU AI Act
article, an OWASP entry) carries the day a person last checked it against the publisher's page. Once
that day is older than its window (90 days unless the domain sets another), every branch's build fails
until someone checks it again. `camerata corpus check` lists what is about to do that, under the domain
groups:

```
FRAMEWORK MAPPINGS AND REGISTRY:
DUE SOON (confirm again before the window passes):
  FRAMEWORKS.toml [frameworks.eu-ai-act]: confirmed 2026-09-21 (80 days ago, window 90). Due in 10 days; it is past its window on 2026-12-21.
```

Each line names the mapping (rule id, position, reference and framework) or the registry entry, its
`confirmed` date and the day it passes its window; for a mapping, that is the day the build starts to
fail. Items within 14 days are listed, and any already past their window are listed as OVERDUE. To clear
one, open the publisher's page, check the reference and title still match, then set `confirmed` to
today in the rule's `[[frameworks]]` block or in `crates/rules/FRAMEWORKS.toml` and commit. When
nothing is due the command prints one line saying so.

---

## 10. Single-rule editing (project and repo scope)

The **Rules view** (§4) allows fine-grained rule editing at three scopes:

### Editing a single rule

Click any rule in the **Project rules** table to open its **detail modal**. The operator can:
- **Switch its chosen option**: if the rule has multiple alternatives (e.g., "no hardcoded secrets" vs. "secrets vaulted"), select a different one. The choice is per-repo.
  - An update can remove an option or start to count one as a problem. The operator is told in the
    rule drift notice and in a line on the next inspection. A project that had chosen a removed
    option gets the rule's default until the operator chooses again.
- **Add custom sub-options**: for rules that support local overrides, the operator can tack on a custom directive (e.g., "allow X in this repo only").
- **View the rule's full definition**: the decision question, all available options + rationale, the sources it's grounded in and the enforcement kind.

### Repo-scoped overrides (choose repos right in the modal)

A repo-local rule applies to **all the repos the operator scopes it to**. The operator chooses those repos **right in the rule detail modal**: open the rule and use the **"Applies to repos"** section, which shows **one checkbox per project repo**.

- **Check a repo** to add the rule there (if the rule wasn't selected yet, checking a repo selects it with its default option).
- **Uncheck a repo** to remove it. Unchecking the **last** repo drops the rule entirely (removing every repo is the same as unselecting the rule).

The older per-row **"Add to repo..."** dropdown in the **All rules** table still works; the in-modal picker is simply a second, more direct path. To carve out a single repo the operator can also add a custom rule that applies only to that repo (a rule the operator authors locally).

### Project-level rules (always apply everywhere)

Some rules are **project-level** by their scope and apply to **every repo** in the project:
- Examples: **process** rules like commit format (`AB#{id}`) and branch naming, and **cross-repo** API contracts.
- They apply project-wide and are **never emitted into an individual repo's governance files**. The gates read them from the project itself. The commit and PR variants are enforced at server chokepoints (see §7).
- In the rule detail modal they show a static **"Applies project-wide (all repos)"** line instead of the per-repo checkboxes.
- The operator edits them only in the **Project rules** table, and the change flows to all repos on the next emit.

### Custom rules

Beyond the corpus the operator can author **two kinds of custom rules**:
- **Repo-scoped**: applies to a single repo; lives in its `.camerata/AGENTS.md`.
- **Project-scoped**: applies to every repo; lives in the project store (cross-repo rules read it).

Both custom types flow through the Rules view editor and the emission system. A custom rule is a free-text directive (name + body + scope) and carries **no enforcement kind**, so it is **prose or structured in practice**, never mechanical or architectural unless the operator opens a development task to build a linter mapping or custom checker for it (see §13). Deleting a custom rule removes it from any repo it was on. Editing one changes only that rule.

---

## 11. Deep-report Markdown export

When the operator runs an audit with the **Deep security review (opt-in)** checkbox ticked (the line reads "Run SOC-2 gap analysis, deep security review and threat model"), Camerata runs three advanced analysis lenses over each repo:

1. **SOC-2 gap analysis**: maps detectable practices onto SOC-2 Common-Criteria controls and reports **gaps** (what controls appear to lack implementation). This is a **gap analysis, never a compliance report or certification**; it is advisory and model-inferred. **Note:** the SOC-2 lens is behind the `soc2` feature flag, which ships **OFF** (§12); it runs only if the operator re-enables the flag.
2. **Deep security audit**: a layer deeper than the deterministic floor: authorization on write paths, sensitive-data handling, secret flows, trust boundaries. Findings flow into the same triage + tech-debt workflow as the standard audit.
3. **Threat model**: a structured STRIDE-flavored view: entry points, trust boundaries, data stores, sensitive-data paths and threats + mitigations.

### Cost and timing

The deep tier is the **most expensive audit option**: it adds three whole-repo passes on top of the standard audit. It is **strictly opt-in** because of the cost; baseline audits (deterministic floor + AI architectural scan) run by default and are much cheaper. The estimate above the run button includes the deep passes when the box is ticked (§3c).

### The deep-report export

After the audit, the **deep report is rendered as structured Markdown**. The panel **Export deep security review report (internal)** on the findings screen opens it in a viewer titled "Deep security review report (internal working notes)" with **Save to file** (a `.md` file marked INTERNAL). The panel says the report is internal working notes, not reviewed and not for the client. The markdown includes:

- **Advisory notices**: prominent labels stating the output is model-inferred, a static-code analysis (not a pen test) and not externally validated.
- **Scoped-scan table**: deterministic security findings from the changed files (hardcoded secrets, raw SQL, etc.), the same floor that gates are enforced on.
- **SOC-2 gap summary**: controls it appears the codebase leaves gaps in, with severity rankings.
- **Deep security findings**: architectural + authorization issues, trust-boundary violations, sensitive-data handling gaps.
- **Threat model**: entry points, data stores, trust boundaries and the threats that apply to each.
- **SOC-2 control index**: a deduped cross-reference of all Trust Services Criteria controls touched by the scan.

The export is markdown, so the operator can **paste it into the team's own issue, wiki or readiness notes** for internal discussion. It is never part of the client package (§11a).

### Important: the SOC-2 output is advisory

The SOC-2 lens produces a **gap analysis**, a conversation-starter about what controls may be underimplemented, not an audit-grade report. For true SOC-2 compliance work, pair Camerata's gap analysis with a real readiness review and, if aiming for certification, an accredited assessor. Camerata is a **governance tool**, not a compliance tool.

---

## 11a. The Codebase Inspection deliverable (PDF + Excel + JSON)

This is a different artifact from the deep-report Markdown above. The **product export** is the
client-facing deliverable: a ZIP holding a PDF summary, an Excel workbook, `json/inspection.json`,
`json/decisions.json`, CSV and JSON copies of the workbook's tables, the ticket file, `manifest.json` and
a `README.txt`. [`CLIENT_PACKAGE.md`](CLIENT_PACKAGE.md) lists every file, every sheet and every PDF
section, with the glossary. Export it from the cockpit's export button after a scan, or produce the identical ZIP
from the command line with no server and no UI at all:

```
cargo run -p camerata -- inspect --repo <PATH> --export <OUT.zip> --client "<CLIENT NAME>"
```

**The rules a report carries are the inspection's own.** A run keeps the rules it loaded in its
own folder (the rule snapshot), and the inspection keeps a copy, so the PDF, the workbook, the CSV
and JSON files, the triage log and the review screens all show the rule text the inspection ran
with, even after the bundled rule library has changed. Any later build can export it: wording and
layout changes apply, the rule content stays the inspection's. An inspection whose run kept no
snapshot (one saved before snapshots existed), or whose snapshot does not verify, is refused for
export, and the refusal names the command that saves one: `camerata run snapshot-rules --run <RUN-ID>
--from <RULE LIBRARY FOLDER>`. A review screen with no verified snapshot shows no rule data.

**An inspection does not start when the rule library did not load in full.** That is a rule file
that is not valid TOML, lacks a required field or cannot be read, or a library folder that does not
exist, holds no rule files or cannot be read. Start inspection (and `camerata inspect`,
`camerata inspect --recheck-saved`, `camerata repeatability`, Run what remains, Restart and
**Rescan changes**) refuses before anything is sent to a model and before a run is saved:

> Not started: the rule library could not be fully loaded. <file or folder>: <problem>. Fix it and start again.

Every file that did not load is named, each with its problem. In the app the pre-flight shows the
sentence in place of the figures, **Start inspection** in the pre-flight is switched off (hover it or
tab to it to read the same sentence) and a refusal that names a rule file has **Show**, which opens
the Rules screen at that file: a band at the top names the file and what is wrong with it. **Close**
dismisses the band, and so does asking for an inspection again. **Rescan changes** refuses with the
same sentence and the same **Show**, under its button (on a repository card and on a unit's retest).
Run what remains and Restart show it in the Start inspection error band under "Inspection not
started", also with **Show**. When the problem is the folder itself there is no Show: point the
library path at the rule library folder. The server refuses a start on a broken library even if a
page was left open before the library broke, and `camerata inspect --plan-only` refuses with the
sentence. On the command line the sentence goes to stderr and the exit code is 1. Fix the file (or
the folder) and start again; the runs list stays as it was.

**An inspection saved before that change whose rule library did not load in full cannot be exported
or decided in groups.** Such an inspection started with a rule file that did not parse, with no
library folder or with an empty one. The rules that did not load never ran, so a problem one of them
raises to critical at export would ship as an ordinary row. The export (PDF, package and triage
log), the export panel, a group decision and `camerata inspect --export` refuse with
"The rule corpus did not load in full when this inspection started: ..." and name each file, or the
folder, by its path. An internal export is refused too. Nothing is recorded and no file is written.
Fix the rule corpus and run the inspection again. (The rule corpus is the rule library.)

`camerata run snapshot-rules --run <RUN-ID> --from <RULE LIBRARY FOLDER>` saves the snapshot for such
a run from a rule library folder (for example the `rules/` folder of the Camerata commit the run was
made on). It loads the folder the way an inspection does and writes the snapshot only when the
folder's rule digest equals the one the run recorded; otherwise it refuses, names both digests and
writes nothing. A folder with a rule file that does not load, an empty or missing folder, and a run
with no recorded rule library are refused too. A run that already keeps a snapshot that verifies is
left as it is. A refusal prints the reason and exits 1. The app picks the snapshot up at the
inspection's next export. `camerata run <RUN-ID>` still reads as before.

**Which build made it.** The package names the build of Camerata that made the inspection, even
when a later build exports it. The PDF's last page says "Inspected with Camerata <version> (reference
<12 characters>)." `manifest.json` records the inspection's build (`scanned_with`) and the package's
(`package_built_with`). An internal package's `README.txt` says `Scanned with and package built
with: ...` when they are the same build, or `Scanned with: ...` then `Package built with: ...` when
they differ (`Scanned with: not recorded` for an inspection saved before builds were recorded), with
`(built with uncommitted changes)` after a build that had them. A client `README.txt` carries no build
line. Exporting on another build changes no finding row and calls no model.

**The closing block names who reviewed it.** The PDF ends with the **Prepared by** name. A reviewed
report reads "Prepared and reviewed by: <name>", with the date the report version was sealed below
it. A draft, the
same state that puts the draft banner on every page, reads "Prepared by: <name> (unreviewed
draft)". The PDF never says "signed off": the report is not an
attestation that the code is secure (#1107). The next steps in the PDF offer a retest, in which the
reviewing engineer re-inspects the repo and writes a short addendum showing which items are closed,
and a monthly inspection of what changed. The evidence comment Camerata posts on a pull request
(§6) says **Reviewed**, **Waiting for review** or **Review blocked** in the same way.

**The report says "inspection", never "scan".** Every fixed sentence the client reads calls the work
an inspection (#1129): a run with no problems reads "The inspection found no problems to review in
this run." (when rules were not fully checked the next sentence says how many and that there may be
problems the report does not show), the disclaimer speaks of the code "at the time of the inspection", the cover counts
**Files inspected**, and a check that did not run says it did not run "in this inspection". A run
saved before this change keeps the words it was saved with in the lines written during the
inspection (a preview tool's row, a convention row, a runtime feed that could not be reached, the
reason a rule did not run, the Supabase note on a platform-managed table), but its export prints
them in today's words, so a package from an earlier inspection says "inspection" too. The saved run
itself is not changed.

**Confidentiality marking.** Every PDF page footer and every workbook sheet footer reads
"Confidential, prepared for <client> on <date>" and the first page of the PDF carries a short
handling note: who the report is for, that the client may share it as it sees fit, that it names the
exact places of weaknesses and who may rely on it. It was written for the client alone, and the brand
(or else the preparer) accepts no responsibility to anybody else. The README says the same.
The date is the inspection date: the day the inspection started, in UTC, saved with the run. A run
that is stopped and resumed on a later day keeps the day it started, and so does every later export
of it. A run saved by an older Camerata, which did not record that date, gets it the first time it is
resumed or rerun: the date its saved report states, else the day its run was created; if neither can
be read, the resume or rerun is refused with a message saying so, and the run is left unchanged. The
PDF cover and the workbook's Index label the date "Inspection started". The file timestamps inside the
zip are the time of the export, by design.
The client name is part of the inspection setup: the **Client name** field above the cost estimate
on the scan screen, saved with the project as the operator leaves the field. An export with no client name is
refused with a message saying where to enter it. On the command line, `--client` is required and is
checked before anything is read or spent. A project export file leaves the client name blank, so a
client's name does not travel in a backup, and a project imported from an export starts with no client
name, so a report is never marked for the wrong client. The name is at most 100 characters, and shorter
when it holds many "&" signs, because the workbook footer has room for 255 characters and writes each
"&" twice; a name that does not fit is refused with a message saying so.

**Which model ran each stage.** The PDF's "How this was done" page lists, under **Inspection
models by stage**, every stage of the run that called a model and the model it ran on: the finder
(with the checks across repositories on a project of several repos), rule matching (the rule fit
judge, which decides whether a problem the finder named itself matches a library rule), the group
review, the duplicate check, the clone check, the fix text, calibration, the problem detail, the
alternative options and the deep security review. Every stage of the pipeline has a
place on the list: the list of stages is derived from the code's own list, and a new stage does not
build until it has a place. Each line names the reasoning
effort the stage's calls were sent at next to its model, for example "Finder: acme-scan-model, high
reasoning effort, batch and live." An inspection keeps a fixed effort for each stage; it never
changes on its own. A call to a model that takes no effort setting ran at the model's own default
and reads "default reasoning effort". A call through the CLI backend reads "the Claude CLI's
default reasoning effort": the CLI takes no effort from the request, and the run cannot know its own
setting. Client projects run on the API alone, so only an internal export prints such a line: the
release gate refuses a client package that lists a stage run through the CLI. A run saved before
the effort was recorded says "effort not recorded" once for each stage, never a guessed level.
Each line also says whether the stage ran as a batch or live. A stage that sent any request through
the batch API reads batch, even when it also sent one request live to warm the prompt cache or
tried a failed row again live, so a resumed run reads like the same run uninterrupted; the finder
reads batch and live when its scan passes ran in batch and its agent turns live. A response that
did not say which model answered is never printed as a name and its effort is left unsaid: a stage
with no named model reads "model and effort not recorded". The fix text line says how many
problems use the rule's standard fix instead of a fix written for the codebase. A model the CLI
backend was asked for is marked "(requested)", because the CLI does not confirm which model
answered. A stage that made no model call is left off; a run that called no model says "No model
was called in this inspection." An incremental run that carried problems the models found in an
earlier inspection never says that: when it called no model it says those problems were carried
from an earlier inspection, whose models are not listed, and when it called some it says the list
names only the models this inspection called. The workbook's Start here sheet prints the same list
under the same heading, one row per stage, and `json/inspection.json` carries it as
`provenance.model_stages`. The Glossary's Key terms open with the words to know first; the last of
them, "Model stages", points to this list. The list is read from the run's own record, never from
the current settings, so re-exporting a saved run names the models that run used. A run saved
before this record existed (before #584) names the finder, rule matching and clone check models it
saved, and the calibration and group review models only when its stage record shows those stages
made calls (the saved run names the configured model even when the stage never ran). It shows
"model and effort not recorded" for the fix text, the duplicate check and the deep review when the
run shows they ran, and says the run was saved before the model and reasoning effort of each stage
were recorded. A stage a newer build runs on such a run later (the duplicate check, the group
review, rule matching or a clone check part that `camerata inspect --recheck-saved` asks again)
names the model it ran on. The app's rescan of alternatives on a saved run adds its calls to the
stages it ran (scan passes, alternatives, calibration, detail), beside the models the first
inspection used. Re-exporting such a run makes no model call.

Useful flags: `--backend api|cli` (the same API-vs-CLI compliance setting a project carries; `api`, the
Anthropic API, is the default and uses the Anthropic key the operator saved in the app (Settings), with the
`ANTHROPIC_API_KEY` environment variable only as the fallback when no key is saved there; with no key
anywhere the run fails and tells the operator to add one, it never falls back to the Claude Code subscription; `--backend cli` is an explicit choice for
internal benchmark runs, and the export's `manifest.json` records the backend and provider,
for example `api` / `anthropic`; a client package's `README.txt` carries no model lines), `--batch` (the Anthropic Message Batches path, roughly half the token cost, results
arrive asynchronously, needs `--backend api`), `--realtime` (force real-time calls instead of a
batch; it conflicts with `--batch`), `--model` / `--calibration-model` / `--group-review-model` / `--dup-check-model` / `--rule-fit-model` / `--fix-model` /
`--clone-judge-model` / `--finder-model` (the only ways to choose a model on the command line; with none given, the built-in defaults run, listed under "Where a model comes from" in the model settings section), `--finder engine|agent` (which finder reviews the
code, §3b), `--escalation-rate` and `--escalation-floor` (the escalation budget, §3a), `--full` to ignore
the incremental-scan cache and rescan every file, `--verbose` to print the per-rule coverage
ledger rather than the concise summary, `--max-cost-usd` to cap the spend and `--efficiency` to
switch a saving off (both below), `--consensus` (run the AI audit three times and keep what at
least two runs report; about three times the AI cost; it cannot be combined with `--finder agent`),
`--internal` (not a client engagement: the operator's own development; without it every inspection
is a client engagement), `--run-client-tooling` (opt in to steps that build or run the client's own
code, today the `cargo clippy` preview), `--finder-force-pieces K` (internal runs only: cut every
unit into at least K pieces so the joints step runs on small code; it needs `--internal` and
`--finder agent`), `--compare-with <STATE-FOLDER>` (after the run, compare its problems with an
earlier agent finder run and write the difference as an operator note beside the ledger; never in
the export) and `--resume` (saved runs, below).

Which `claude` the cli backend runs: every cli call launches the program named by the
`CAMERATA_CLAUDE_PROGRAM` environment variable (give a full path) when it is set, and otherwise the
`claude` found on `PATH`. Set it when the copy on `PATH` is old or when several copies are installed.
Before the first model call on the cli backend, the run reads that program's version
(`<program> --version`) and checks it against the models the run will call. Some models need a
newer Claude Code than others: `claude-fable-5-2`, a model a project can pick, needs 2.1.290 or
newer. If the version found is too old, the run is refused before any model call, and the message
names the version found, the version needed, the model and the fix: update Claude Code, or set
`CAMERATA_CLAUDE_PROGRAM` to a newer binary. If the version cannot be read (the program is missing,
does not answer or prints no version number), the run is refused too, with the reason. A run that
calls no model with a known minimum is not held up by an old version. A value of
`CAMERATA_CLAUDE_PROGRAM` that is not an absolute path is refused, and a non-zero exit from
`--version` counts as an unreadable version.

#### What a scan will cost, and how to cap it

Before the first model call, `camerata inspect` prints a pre-flight ESTIMATE: about how many dollars,
over how many model calls, and the basis it is built on (characters of code, number of rules, the
models, the mode and backend). It is an estimate, not a quote. On the API backend it also prints the
exact input size of one scan pass, counted by the API for free. A repeat run on an unchanged tree
reuses the previous findings and costs less than the estimate.

`camerata inspect --plan-only` prints the same figures without starting: what a real run would admit
(files and lines, and the files left out by reason), the pieces, the pre-flight, the full-scan
estimate (the figures `camerata count --estimate` prints), the suggested spend limit for this run
(a figure its own check accepts), the spend limit it would run under and every warning, then exits
non-zero when a real run would refuse (a limit under the projection). It makes no model call, reads
no credential and saves nothing. The app's
pre-flight (§3c step 3a) is the same computation.

To put a ceiling on a run, add `--max-cost-usd 25`. The run stops BETWEEN passes once its actual
spend reaches the limit; it never cuts a pass off halfway. The limit is checked before each scan pass,
each calibration or fix batch and each deep-tier call starts, and once the limit has stopped anything no
later stage starts. Calls already started finish, so a run can end about one pass over the limit (a pass
can include one retry of a reply that was cut off). When the limit stops a run:

- the final report says so, and lists the passes that were NOT RUN (also shown under FAILED PASSES);
- a client export is refused and the run stays resumable; `--internal` still writes one, marked
  INTERNAL INCOMPLETE, and its `manifest.json` says `"cost_cap_reached": true`. No dollar figure is
  put in the export;
- the command exits with status 4, so a script cannot mistake it for a complete inspection.

A limit needs every model the run uses to have a known price. If the scan, calibration, fix, deep-tier
or clone-judge model has none (a model outside the built-in price list), the run refuses to start,
before any model call, and names the model, because the cost of its calls could not be counted against
the limit. Without a limit such a model runs as before.

With `--batch` the limit is checked BEFORE the batch is submitted (a submitted batch cannot be
cancelled cheaply); if the estimate would pass the limit, nothing is submitted and every pass is
reported as not run. The desktop app has the same control as "Spend limit (USD)" in the scan settings.
When any pass or stage did not run, for any reason (the limit, or a failure), the app's results screen
shows an "Incomplete" banner listing them, a short reminder beside the export button and the progress
line counts them as NOT RUN rather than done. A rule that was checked on only part of the code is
listed as such and never counted as clean.

Every saving the product applies is on by default and can be switched off for one run, to find out
whether it caused a cost or behavior change: `--efficiency warm_schedule=off` (repeatable), or
`CAMERATA_EFFICIENCY=warm_schedule=off,result_cache=off`. The measures are `warm_schedule`,
`label_after_prefix`, `batch_long_cache`, `result_cache`, `truncation_retry`,
`fix_prefilter`, `fix_on_haiku`, `terse_output`, `batch_default`, `applies_to_routing` and
`candidates_prefilter` (what each does is in TECHNICAL.md). `applies_to_routing` sends a rule that
declares where it applies (for example, only SQL files) just those files; `candidates_prefilter`
sends some SQL rules only the statements they can be about (for example, only function
definitions) instead of whole files. Switch either off if a run seems to have missed something a
rule should have caught. A misspelled name is an error. Every run prints which measures were on. With
`terse_output` on, the scan writes one-sentence explanations and a separate step
writes the full explanation for each finding that survives the merge; a finding whose full
explanation could not be written stays in the report with `[detail incomplete]` after its short
one, and the report lists the step as incomplete.

To size a repo before quoting it, run `cargo run -p camerata -- count <PATH>` (add `--json` for
machine-readable output). It uses no model and no network, reads the repo through the inspection's
own file filter (gitignore, noise denylist, extension allowlist, tracked files) and prints counted
files and counted lines per language, the totals and how many files and lines were excluded as
noise. That is the number the inspection is priced on; a plain `cloc` differs because it counts
generated and vendored files.

**What a counted line is.** The one definition, used the same way by the count, the estimate, the
quote, the report and the site:

> A counted line is a non-blank line in a file the inspection reads. Files it does not read (generated, vendored, minified, lockfiles, binaries and the listed not-read types) are not counted, even where a deterministic search still covers them (secrets, lockfile advisories). Comments and test files count, because they are read. `camerata count` is the one implementation; the full inspection estimate (`camerata count --estimate`), the Agent finder's estimate, the quote, the report and the site use its number, and the Engine finder's estimate is sized in characters instead.

### Check this inspection for key values

Every export (the package, the PDF, the triage log and the deep report) is checked for the key
values the inspection's secret search found, so a key quoted in some other form never ships. An
inspection saved by an older build kept no record of those values, so every export of it is refused
until the record is made. The refusal says so and shows a **Check this inspection for key values**
button under it.

The button makes the record without running the inspection again: it reads the saved inspection's
repositories with the same search the inspection used, makes no model call and costs nothing. It
reads a repository only when the repository is exactly the code the inspection read, at the same
commit with no uncommitted change; otherwise it says which repository and why, and writes nothing.
When it succeeds it says so; export again and the export goes ahead. If the check found a key that
a file of the export still quotes, that export is refused as for any inspection, naming the file and
the line and never the key. The record notes that it was made by this check, and when.

The check covers the latest inspection of a project only. An earlier inspection opened by its id
shows the refusal without the button, and says so: its exports stay refused. Open the latest
inspection to export.

### The three artifacts have three different jobs

- **The PDF is the summary.** It is a summary of 20 pages at most, written to be read by a person who will not open
  a spreadsheet. It deliberately does not carry every row, and that is not a gap.
- **The Excel workbook is the detail surface.** No sheet shows a problem more than once except All source rows, the raw record. A
  row missing here IS a problem.
- **`json/inspection.json` is the data.** It carries the whole set, every kind included, for anything
  programmatic downstream.

### Tailored fix and Standard fix

Every fix in every file carries one of two labels: **Tailored fix** or **Standard fix**. A Tailored fix
was written for the code and passed Camerata's checks (every name it mentions exists in the operator's
code, and it agrees with the problem). A Standard fix is the rule's own guidance, filled in with the
file and names from the problem. A problem gets a Standard fix when no tailored fix passed the checks,
or when no tailored fix was written for it. Both are real fixes; the label tells the operator which kind the operator
are reading. The label is in the PDF beside the fix, in the workbook's **Fix type** column and in the
`fix_type` field of `json/inspection.json` and of the CSV and JSON files. A problem with no fix text has an
empty label. A problem that ships a Standard fix does not make the inspection incomplete.

### The workbook's sheets

The workbook is ordered by the question a reader asks, in four colour groups and every sheet shows a
problem once except All source rows. The full list, with the glossary, is in
[`CLIENT_PACKAGE.md`](CLIENT_PACKAGE.md).

| Sheet | What is on it |
|---|---|
| **Start here** | The title, a linked list of every sheet with its row count, the Tasks by severity (the headline: a Task is one thing a developer needs to do, it covers one or more Fixes and counts once at its highest severity) with the Fixes by severity under it (the Fixes on the Fix plan, and a package upgrade that covers many advisories is one Fix, so one critical; a Fix that waits for a decision is counted and marked Needs a decision on the Fix plan; a Fix with nothing left to do, because every problem is accepted as risk or covered by a waiver or a baseline record, is stated apart), the scorecard by area and the facts of the inspection. |
| **Glossary** | What every word and column means. It opens with the Key terms diagram: a Task, its Fixes, their problems and each problem's place, set in one step for each level, with the package's own counts ("This report: 14 Tasks covering 31 Fixes. It has 412 problems in all, not counting dependency advisories."). The rows under **Key terms** follow, the few words to know first in plain language; the PDF prints the same list and draws the same diagram, with the same counts, on one page after the executive summary. |
| **Tasks** | One row per Task: one thing a developer needs to do, with its severity, how many Fixes and places it covers, what to do and the list of its Fixes, with a link to the first on the Fix plan. The rules run in this order: the dependency upgrades of a repository are one Task, the lint a tool fixes by itself is one Task for each repository and tool, the same rule in several Fixes or repositories is one Task (it names every repository and each Fix keeps its own text), and every other Fix is its own Task, titled as its ticket is: the rule, then what the Fix's places share. A Task has the same title here, on the Fix plan, in the PDF, in `json/inspection.json` and on its ticket, and the release gate holds a package where they differ or a title reads only "All". A Task that holds a Fix waiting for a decision reads Needs a decision, never First, and its ticket opens with each such Fix's reason. A Fix has one estimate, whatever the number of its places, and a ticket of several Fixes adds them up. `csv/tickets.csv` has the same rows, one ticket each. |
| **Fix plan** | One row per fix, in the order to do them: First, Next or Later, then by severity, by who can use the problem, by whether something else has to be true first and by how sure the review was. The three things on the PDF, the most serious problems, the Tasks and the tickets are in the same order. **What to do** holds the fix written for this code when there is one, and **General advice** the rule's own. **Task** names the Task the fix belongs to and links to its row on the Tasks sheet. A fix is in one repository; the same change in another repository is its own row, named in **Same change in**. **Covers** says what the fix covers, for example "One package upgrade, covers 2,500 advisories in 9 places", counted as the Places column counts (only what is still to fix). |
| **All problems** | Every problem once, at the place it was seen, with every rule it breaks and what to do there. When the rule of a problem relates to a published framework item, a **Framework references** column names each item ("EU AI Act, Article 50 (relates to)", one per line, read from the rules the inspection ran with), so a client answering a questionnaire can filter for one item; the Fix plan has the same column for each fix, and the machine files carry `framework_references`. The disclaimer sits above the header. A package with no reference shows none of it. An open question about a file that nobody has settled is here and on Needs a decision, and in no Fix, Task or ticket. An **Unclassified** row lands here too, deliberately, so a gap in Camerata shows up among the accusing rows rather than being filed away in an informational tab. |
| **Needs a decision** | The problems a reviewer must rule on before the client acts, with why each is waiting. |
| **Your conventions** | Conventions the codebase follows, plus the rules where no convention has been adopted. Nothing is wrong at a place here; a convention that some places depart from says so and points to the Departures sheet. This is the derived decision set. |
| **Departures** | One row per RULE, not per place, because the departure numbers are computed per rule. "2 of 47 places depart from URI-versioned endpoints" is adjacent columns (Places departing, Places checked). Places departing is the number of places under **Where**, and of the places a row counts without saying where, so a departure you rule out is in none of the numbers here, in the PDF or in the machine files. |
| **Dependencies** | The dependency audit. **Decision so far** shows what you decided about an advisory; one you accepted as a risk stays here, on no list of first tasks and on no ticket. |
| **Rules checked** | Every rule the inspection set out to check and what came of it: found, clean, not fully checked or nothing to check. **How we checked** says what ran for the rule in this inspection (Deterministic, Tool, Model-reviewed, several of them or Not checked), never what the rule library plans for it. A rule whose candidates a model judges reads "Deterministic, Model-reviewed". "Nothing to report, not counted as clean" means that the rule was looked at everywhere, no problem was found and still nobody can say that the code keeps it; the line below says why. A rule that found a problem and could not finish says both: how many places it found, and that it was not fully checked. Only places with a problem count: a file that could not be read, a convention the code follows and a repo with no single way of doing it are none, and two problems of the rule on one line are one place, as on All problems and in the tickets. A place whose risk you accepted was found, so it counts here and on All problems, and not in the Fix plan, the Tasks, the tickets or How problems were grouped. In a project of several repos the lines of the repos add up to that number. |
| **Framework items** | Only when a problem relates to a published framework item: one row for each such item, with how many problems relate to it and their Row ids. A very long list is cut: the cell shows the first ids, says how many more there are and names `json/inspection.json`, which lists every one. A problem counts once and a ruled-out problem does not count; an item no problem relates to is not listed. The disclaimer and the limits note sit above the header, and the PDF's executive summary adds one sentence for each framework ("Findings in this inspection relate to 3 items of the EU AI Act."). |
| **Patterns across services** | Only for a project of several repos: how each service follows each rule. "No single way" means that the code of the service does it in several ways and none was chosen: no place has a problem, and it is not clean. |
| **Ruled out** | Everything a reviewer or the engine ruled out, kept rather than deleted, with the reason. |
| **Not checked** | What was not checked: rules that could not be completed or did not run, files not read, tools that did not run. The rows "Rule not run", "Rule checked part of the files" and "Rule checked in part" are the rules every "not fully checked" number counts. "Rule checked in part" means that a model worked on the rule and the rest of its check did not run or did not finish, such as "A model read the code for this rule. The Semgrep check did not run: it was turned off for this inspection." A rule with no file to look at reads "Nothing to check here" and one that read every file it is written for reads "Rule checked the files in its scope"; neither is in that number. A rule whose tool did not run can still have a finding under it from another check. The finding stays among the problems, and the rule stays here, reading "Not reviewed: the Semgrep check did not run. The finding under this rule came from another check, so there may be more." ("The findings under this rule came from other checks" when there are several). Where a model read the code for the rule, the row and the tool's line say "A model read the code for this rule." first and never "Not reviewed". The PDF's "Not checked in full in this inspection" list uses the same words; the app's Incomplete banner says the same with the name of the pass in place of the tool's. Across several repositories the sheet counts the findings of all of them. The count is the final one: a finding merged into another or ruled out by a reviewer is not counted, so the words always match the findings the report lists. When none is left the rule reads "Not reviewed: the <tool> check did not run because <reason>.", with the engine's own reason: a setting turned it off, its tool failed, its tool could not run, its tool was not started or the inspection stopped before it ran. When the rule covers several repositories it names a reason only when the reason is the same for all of them; otherwise it reads "Not reviewed: the <tool> check did not run." and each repository's own line in the PDF's list keeps its reason. An inspection saved before the reason was recorded reads "Not reviewed: the <tool> check did not run." A rule that had no finding when its tool did not run and later gets one (a finder row filed under the rule) reads the "came from another check" text too. A rule never reads as run because another check filed a finding under its id: if its tool was withheld (a client engagement without Run client tooling) or started and failed, the rule is on this sheet as not run whatever other findings carry its id, and the reason (a setting turned it off, its tool failed) is the one listed when no finding is left. Only a tool that ran with no problem is credited as run, with or without findings. This is decided per repository: a tool that failed on one repository is listed as not run there only, and every repository where it ran keeps its rules credited as run. An eslint rule whose plugin could not be loaded is listed as not run ("its tool could not run"); the other eslint rules, which eslint still checked, are credited as run with their findings. A rule whose tool never ran and that has no finding reads "The Clippy check did not run: the code could not be built in the inspection." The client never reads the tool's own output, and nothing here says what the client's own build would do. |
| **All source rows** | The raw record, where a problem can be listed more than once. |
| **Reviewer decisions** | Every decision a reviewer recorded. |
| **How problems were grouped** | How problems were gathered into areas, rules, rule groups and fixes. **Places** counts each place that is still to do once, as the Fix plan and the tickets do; ruled-out rows are in **Ruled out** only. |

**Dependency advisories are grouped by upgrade.** Each fix for a dependency advisory is one upgrade
action in one repo, not one lockfile. A direct dependency gets
"Upgrade <package> from <version> to >= <version>": the lowest version you have installed and the highest fixed version among its
advisories. The fix lists every advisory that upgrade closes, across every lockfile of the repo, and
says how many are still to fix: "This upgrade closes 3 advisories.", counting an advisory in two
lockfiles once and leaving out one the baseline or a waiver carries. **Covers** on the Fix plan and
in the ticket states the same number. When the upgrade crosses a major version (or, for a 0.x package, a minor one) it adds "Major
version: check the release notes before upgrading.". When a version cannot be read, or the fix
upgrades a parent whose fixed release is not looked up, it adds "Version change unknown: check the
release notes before upgrading.". When an upgrade has neither, it stays within one major version.
With several versions installed, one that crosses a major version is enough for the major sentence.
You read the same words on the fix in Review, in the workbook's Fix plan and in the PDF's
Dependencies section under "Dependency fixes", and `json/inspection.json` has them as
`current_version`, `target_version`, `version_change` and `advisories_closed`. The inspection does
not check whether an upgrade breaks your code. An inspection saved by an earlier version shows the
versions in its fix names after `--recheck-saved`. Your decisions stay on the same advisories. A
summary you wrote yourself on such a fix is kept and shown as out of date beside the new text, so
save it again if you still want it. A package that comes in through another package is grouped
under the direct dependencies that bring it in, at any depth, and its fix never tells you to install
the package yourself, because the package manager picks the version inside the version ranges of
the parents' dependency trees. The inspection reads those ranges from your lockfile, with no network
call. When every range on the way already allows the fixed version (when qs comes in through
body-parser, which web depends on, the range that matters is body-parser's), the fix is a lockfile
refresh, for example: "Update the lockfile so it pulls in qs 6.2.0 or later. qs is not a direct
dependency. It comes in through web, and the version ranges on the way already allow qs 6.2.0 or
later, so web does not need an upgrade." Otherwise the fix names every parent whose ranges hold the
package back, its version in your lockfile, the package with the advisory and the lowest version
that fixes it, for example: "Upgrade web from version 1.0.0 to a version that pulls in qs 6.2.0 or
later. qs is not a direct dependency. It comes in through web, so web is the package to upgrade."
When two parents bring the package in, both are named: upgrading only one would leave the advisory
open through the other. The inspection does not look up which release of the parent pulls the fix
in: check the parent's releases for one that does, and if none does yet, add an override for the
package until one ships. When a range is one the inspection does not read (an `npm:` alias, a git
or file source, a tag such as `latest`), when your root `package.json` pins the package (npm
`overrides`, Yarn `resolutions` or `pnpm.overrides`, which keep the pinned version on a refresh),
when that file cannot be read or when the package is bundled inside its parent, the fix names every parent and says that updating the
lockfile is enough only if the ranges inside the parent's dependency tree already allow the fixed
version. An advisory a refresh fixes and one that needs the parent upgraded are two fixes. Each
advisory's own fix in the app and its What to do cell on the Dependencies sheet name that
advisory's lowest fixed version. The fix, its worked example and the PDF use the same wording but
name every package the parent brings in, each with the highest of its lowest fixed versions: two
advisories of qs fixed in 6.0.4 and 6.2.0 have rows that name 6.0.4 and 6.2.0, and a fix that names
qs 6.2.0. A package no direct dependency reaches gets an override fix, for example "Add an
override for orphan from 1.0.0 to >= 1.1.0", and each of its advisories names the override with its
own fixed version in the app and on the
Dependencies sheet (unless a workspace folder pattern could not be read, when the fix says to
upgrade the package and makes no claim about who brings it in), and an advisory with no fixed version yet gets its own fix. Direct and transitive
status is read from `package-lock.json` and `npm-shrinkwrap.json` (lockfile version 2 and 3,
workspace members included) and classic
`yarn.lock` (with the workspace members the root `package.json` lists as folders or `folder/*`),
each with the `package.json` beside it; other lockfiles group by package. The Fix plan counts a
dependency fix's places by package in a lockfile, not by advisory, and a fix whose advisories were
all carried by the baseline or waived is not a fix to do. A carried or waived advisory is shown in
its fix but does not set the fix's severity or order and is not counted in its places still to fix. The grouping is deterministic, uses
no model and `--recheck-saved` applies it to a saved inspection. It stores the result on each row,
so a saved report regroups without the folders again. The Fix ids of the
dependency advisories change when a saved inspection is regrouped, so regroup before reviewing.

**A dependency audit that did not run names its repo.** When the dependency audit could not run on a
repo, the report, the workbook and `json/inspection.json` say so for that repo by name, for example
"Dependency audit (osv-scanner) did not run on acme/api", in a one-repo package too. An inspection
saved before notes carried their repo says "this repo" when it has one repo, and "one of the repos in
this inspection" when it has several, because it cannot say which.

The other dependency audit notes name their repo too when the package has more than one repo: the
note about manifests with no lockfile, the note about dependency files osv-scanner could not read and
the note about files that could not be copied into the private copy each start with the repo, for
example "In acme/api: Dependency manifests not audited (no lockfile): web/package.json". A one-repo
package keeps the words without the repo, since there is only one repo the note can mean.

The note about files that could not be copied into the private copy the code tools run on works the
same way: in a package of several repos each repo gets its own note starting with the repo, for
example "In acme/api: 1 file(s) could not be copied into the private copy of the repository the
tools run on, so those tools did not check them: src/shared.js.", even when two repos skipped the
same file. A one-repo package keeps the words without the repo.

**Development-only advisories are lowered one level.** An advisory in a package that only builds,
tests or lints the product (a test runner, a linter, a file watcher) rarely reaches users, so the
inspection records each dependency's scope (production, development or unknown) and lowers a
development-only advisory by one level, never below low. A package is development-only only when
the lockfile and manifest prove it; anything else is unknown and keeps its full severity. The
severity it had is kept on the row and stated beside the new one ("Severity lowered from high to
medium: development-only package") in the report, the workbook and the JSON, so nothing is hidden.
The Dependencies sheet has a column for each: Dependency scope (Production, Development or Unknown)
right after Severity, and Why the severity changed beside it, blank when the severity did not change.
`json/dependencies.json` and `csv/dependencies.csv` carry the same facts as `scope` and
`severity_adjustments`.
A row is lowered only when the lockfile confirms the package runs no install script (install
scripts run in CI where secrets live). Only an npm lockfile of version 2 or 3 and a Bun lockfile of
version 2 record them (`hasInstallScript`); for an npm or Bun version 1 lockfile, Yarn, pnpm, Cargo
(a crate's `build.rs` is the equivalent), pub (a build hook), Poetry and Pipenv the development-only
row keeps its full severity and says "Not lowered: this repo's lockfile doesn't record install scripts." Never lowered: an advisory for a malicious package (an id
that starts with `MAL-`), a package that runs an install script, a known exploited advisory and an
advisory with no published rating. Scope is read from the inspected folder: `package-lock.json` and
`npm-shrinkwrap.json` (the `dev` flag; `devOptional` is production, since it still installs without
dev), classic `yarn.lock` (unknown when a workspace member could not be read), `Cargo.lock` with
the `Cargo.toml` of every local package (unknown for the whole lockfile when one was not read or a
dependency cannot be resolved), `pubspec.lock` (`direct dev` is unknown: the lockfile has no
tree), `pnpm-lock.yaml` (lockfile version 9.0), `bun.lock` (versions 1 and 2), `poetry.lock` (lock
version 2.1: the `main` and `dev` groups) and `Pipfile.lock` (`default` and `develop`). A Poetry
group or a Pipenv category you named yourself is unknown, because the lockfile does not say whether
it runs in production. Other lockfiles and other versions of these are unknown. `--recheck-saved`
applies it to a saved inspection with no model call; what the lockfile now reads wins over what an earlier read stored, and a clone with no
lockfile gives a transitive package unknown scope. The severity feeds the High and Critical triage
rules, the Task counts and the release gate's counts check, which all read the lowered severity.
If a reviewer sets a row's severity by hand, the "Severity lowered" sentence is dropped.

**Known exploited and exploit probability on dependency advisories.** Each vulnerable dependency is
checked against two public feeds: the CISA Known Exploited Vulnerabilities (KEV) catalog and the
FIRST.org EPSS exploit-probability scores. Matching is by CVE, including a CVE that a GitHub or
RustSec advisory lists as an alias. A dependency on the KEV catalog is labelled "Known exploited" and
raised to critical severity; a dependency with an EPSS score shows its probability of exploitation
in the next 30 days and its percentile. The export's `manifest.json` states how
current each source was ("Vulnerability data (CISA KEV) as of 2026-10-27", likewise for EPSS and
OSV). When a feed cannot be reached, the scan still completes, a cached copy up to 7 days old is
used and named as cached, and with no usable copy the line says plainly that the feed was not
checked, and no finding is labelled from it.

**Runtime and framework end of life, and runtime vulnerabilities.** The dependency audit looks at the
packages in the lockfiles. A second check looks at the runtime and the major frameworks they run on.
It reads the versions the operator's repository declares (a Docker base image, a version file such as `.nvmrc`,
a manifest field, a lockfile entry) and compares them with two public sources: endoflife.date for
end-of-life dates and the National Vulnerability Database for known vulnerabilities in the runtime
itself. A release line past its end of life is a high-severity problem, worded like "Node.js 16 has received
no security fixes since 2023-09-11". One that ends within 90 days is a low advisory. A runtime with a
known vulnerability is rated by its highest CVSS score, and raised to critical when CISA lists the
vulnerability as known exploited. A version that is a range or a moving tag (`>=18`, `node:latest`)
is never guessed: the Not checked sheet lists it, and a runtime declared without a
patch version is checked for end of life but not for vulnerabilities. In a Dockerfile only the image
the final stage is built on counts, because an earlier build stage never ships; a final image that is
itself a build argument (`FROM ${BASE}`) cannot be named, so it is listed as not checked. A framework counts
only when the project file beside the lockfile lists it as a direct, non-dev dependency (in a
workspace project, the `package.json` of a listed workspace package counts); one that
is only pulled in by something else, only used in development or only an optional or peer
dependency is listed as not checked. If either source cannot be
reached, the Not checked sheet says "Runtime end-of-life data unavailable in this inspection" or "Runtime vulnerability
data unavailable in this inspection", and the report makes no claim about what was not checked. What a
repository declares is not proof of what runs in production.

The Rules checked sheet's Result column reads "Clean" or "Found N places" rather than a bare integer. It reads
"Not fully checked, see the Not checked sheet" for a rule that did not run or ran on part of the code (on
a second line when the rule also found something, and still when its only finding was ruled out) and
"Nothing to check here" for a rule with no file to look at. Neither counts as checked or clean in the scorecard
or on Start here. Two coverage honesty
properties are worth knowing because they were both once wrong: a rule that found something and then
had its row merged into another rule's row **never** renders as clean, and a whole tool tier failing
is disclosed in the artifacts rather than only in Camerata's internal log.

### Check the scan before the operator pays to grade it

A scan costs real model tokens. `camerata inspect` writes a coverage ledger to the operator's state
folder and prints its path, and a second command turns that ledger into a verdict:

```
cargo run -p camerata -- integrity-gate --ledger <LEDGER PATH THE RUN PRINTED>
```

| Exit code | What it means | What to do |
|---|---|---|
| 0 | Every engine that had to run did run, every skip was justified and the row counts reconcile at every pipeline stage. | Proceed. |
| 1 | The scan is degraded. | Do not act on it or pay to grade it; read the gate's output, which names the engine or stage at fault. |
| 2 | The gate itself could not run (the ledger is missing or unreadable). | Fix that first. This is deliberately **not** a pass. |

`--profile graded` (the default) requires every engine that must run for any repo to have actually
run. `--profile smoke` checks structural integrity only and **cannot** catch a whole tier that
silently never ran, so it is the weaker question. An unrecognised `--profile` value is rejected
rather than defaulted, so a typo can never quietly relax the gate.

The gate deliberately does not complain that a Python rule did not run against a Rust repo: a rule
that does not run because it is irrelevant to the stack is correct behavior. What it will not
tolerate is a skip it cannot classify, which it treats as a defect rather than a pass.

### When a run does not finish: saved runs and resume

Every inspection is saved while it runs, part by part. If the AI service goes down, a part fails, or
the run is interrupted (a crash, a closed laptop), the operator does not start over. The operator runs only what remains.

`camerata inspect` prints a line such as `run: 20261029T101500Z-ab12cd (camerata inspect --resume
20261029T101500Z-ab12cd runs only what remains)`. To finish that run later:

```
camerata inspect --resume 20261029T101500Z-ab12cd
camerata inspect --resume latest          # the newest run that still has work left
```

`latest` passes over a run that can never be resumed: a held run (every part is done and only the
release gate refused the export; decide the held rows in the app, then export there) and a run a
client package was already released from. It takes the newest run below them. When every run with
work left is one of those, it says so and names each run and what to do instead.

A resume first prints what remains and what it should cost (only the remaining work, as an
estimate that the work can go over), then sends only the model calls that were not stored as good and builds the report and
the export from everything. The estimate comes from the run's own pre-flight figures, at API prices:
a run whose first attempt stored nothing is priced from its pre-flight estimate, never at $0.00. With
the agent finder a line of its own counts the finder's pieces: "finder: 3 piece(s) stored and not run
again; 2 to run". Only finished pieces count. A piece the model refused (or one that stopped in a
way that repeats) runs again as two halves. A finished half counts as half a piece ("1.5
piece(s) stored"). Work that nothing prices is named after "not priced:" and the figure then reads "at
least" (or "not known"); only a resume with no model work left reads "$0.00". An estimate that
is not known does not stop the resume. Under a spend limit the resume says so: "Estimate not known.
The run stops if it reaches your spend limit." The limit is checked before every model call of the
resume, so the run stops there. The operator may give `--export` and `--max-cost-usd` again. The spend limit counts the **whole run, stored
replies and calls that failed included**: the resume prints the stored spend beside the limit before any call ("$X is already
spent, so $Y remain for what is left to do", or, when the stored replies already reach the limit, "no
further call will be sent. Raise the limit by what you are willing to spend on what remains"). Set it
to the stored spend plus what the operator will allow for the rest. The stored spend includes the
agent finder's finished pieces. When a stored reply recorded no cost and its model has no list price,
the stored spend cannot be worked out, and a resume under a spend limit is refused before any call
("cannot be resumed under its spend limit ... Start the inspection again to run it under a limit").
In the app, **Run what remains** shows the plan with "Cannot resume now:" and that sentence, and
**Start: run only these parts** is switched off; nothing is sent.
Everything else is the saved run's.

A resume refuses, in plain words, when its stored answers would no longer fit: the repository is at
another commit; a file was edited or added (an untracked file, one not yet added to git, counts by
its content too, so editing it between attempts refuses the resume, though git itself shows no
change; a file inside a submodule counts by its content too, whatever the submodule's `ignore`
setting, and so does a link or a file put where a submodule was); the repository's folder leads to another folder than the one the run read (a link moved); the models or the rules differ; or this is another
build of Camerata (the build that starts an inspection must finish it: a different commit, a build
with uncommitted changes where the run began clean, or changed prompts or rule library all refuse). It also refuses while another process works on the same run. A run that is
already complete says so and does nothing.

A run saves each `--repo` folder as a full path when it starts, even when the operator typed it
relative to the current folder (`--repo acme-repo`). A resume, a rerun (`--rerun-deterministic`)
and a recheck (`--recheck-saved`) read that saved folder, so each can be run from any folder. Each
refuses, naming the folder, when the saved folder is not there now (put it back where it was or
start a new run) and when the run was saved by an older build that kept the path as typed (start a
new run). `--repo .` is named for the folder it names (it was named `repo`), in `camerata count`
and `--plan-only` too, so write an exclusion pattern for it as `<folder name>/...`; a run given an old `repo/...`
pattern is refused with the pattern and the name to write instead.
`--repo ..` is still named `repo`, because `..` names no folder of its own; give `--repo-name` to
name it.
The saved `--export` is kept as typed: a resume from another folder with no `--export` writes the
package relative to the folder it runs in, so give `--export` as a full path or again on the resume.

When `--repo` is, or goes through, a symbolic link, the run also records the folder the link led to
when it started. That folder stays one the client files may not name, whatever the link does later.
If the link is moved to another folder before a resume, a rerun or a recheck, it is refused, naming
the link and both folders: point the link back, or start a new run. A run saved by an older build
did not record that folder: it is accepted only while its saved `--repo` path has no link in it,
and refused, naming the path, when the path goes through a link today (start a new run).

**`--repo` must be the repository's own folder, never a folder inside it.** git reads a subfolder
(`src/api` inside a clone of `acme/widgets`, say) as the whole repository, so an inspection of it
would read files outside the folder you named. `camerata inspect --repo /work/acme-widgets/src/api`
therefore refuses before anything is sent to a model, exits nonzero and names the root: "--repo
/work/acme-widgets/src/api is inside the repository at /work/acme-widgets, not its root. Run again
with --repo /work/acme-widgets". It is checked before your API key is looked up, so the refusal
names the root even with no key saved. `--plan-only`, a resume, a rerun and a recheck refuse the
same way, and so do `camerata repeatability --repo` and `camerata count` ("Run again with camerata
count /work/acme-widgets").
The app agrees: a project whose saved folder is a subfolder is paused until it is linked to the
root (see the repository folder rules). Inspecting one package of a larger repository on its own is
not offered yet.

A client export is written only when every part is complete. While a part has failed or has not
run, the export is refused (nothing is written) and the run stays resumable. `--internal` still
writes an export, marked INTERNAL INCOMPLETE, unless the run stopped for an outage: then nothing
is exported at all.

In the app, the scan screen shows a failure panel when parts failed. **Run what remains** shows
the same plan and estimate first; **Start: run only these parts** resumes the run, and the
background animation runs until it ends.

**If the app closes in the middle of a scan.** A scan the operator starts in the app is saved as it runs, the
same way. If the app crashes, the operator closes it or the laptop dies before the scan finishes, nothing is
lost: the next time the operator opens the app (or opens the project) the scan screen says **This inspection
was interrupted** (or **This inspection did not finish**, when it ended with a part left) and offers
**Run what remains**. It shows the same plan and estimate first. Only the work that was not stored
is sent again, so the cost is minutes and the findings are the ones an uninterrupted scan gives.
When several saved inspections are unfinished, the newest is offered and the others are listed
below it. An inspection that is running right now is listed as running and is never offered.

**Opening an earlier inspection.** Under the saved inspections panel, the Inspection page lists every
inspection of the project, complete ones included, newest first, so any of them can be opened again
after the app was closed and opened. The list says how many inspections there are ("3 inspections",
or "1 of 3 inspections match" while a search or filter is on) and has a search box (it matches a
repository, a state word or a date), a state filter, a repository filter and **Previous** and
**Next** (20 to a page). Each row shows the date the inspection started, its state, its repositories
and its count of major problems (a problem rated critical or high; a dash when it saved no
findings). The states are **Complete**, **Stopped** (the spend limit or an outage ended it, or its
process went away), **Failed** (a part failed or a repository could not be inspected) and **Running
now**. An inspection that stopped before it saved any findings is listed too, with a line saying there
is nothing to open, and its **Open** button is off.

**Open** shows that inspection's findings in the one table. The newest one is the latest, the one
the review shows by default. An earlier one is read only: "This is an earlier inspection. It is read
only." No decision, edit or export setting changes on it, and **Open latest** goes to the newest.
The export panel under it builds the package of that inspection again: its own findings, the rules
it ran with (kept with it, never today's rules) and the decisions, edits and added findings it had
when the next inspection replaced it. A ruling made after that is not in it. If the project has
gained a repository since, the export of an earlier inspection says it covers fewer repositories
than the project holds and writes nothing. **Back to saved inspections** returns to the list.

Proposing rules again never removes an inspection from the list and never replaces the inspection
the review and the exports use.

A run is resumed in the place that started it. A run started from the app is resumed in the app;
`camerata inspect --resume` refuses it and says so, and `--resume latest` skips it. A run started
with `camerata inspect` is resumed with `camerata inspect --resume`; the app lists it with that
command and has no button for it.

| Exit code | What it means |
|---|---|
| 0 | The run is complete, or the operator resumed a run that was already complete. |
| 1 | The run could not start or a resume was refused; the message says why. |
| 3 | The release gate refused the export. Nothing was written. |
| 4 | The spend limit stopped the run. Raise the limit and resume. |
| 6 | The run is incomplete and `--resume` finishes it: a part failed after its retries, or the AI service could not be reached (a call waited about 15 minutes for the network with no answer, three failed calls in a row or a login or billing failure). Why it stopped is written in the run's `run.json` (`incomplete_reasons`). A client export was refused. Resume when the service is back. A finding whose tailored fix never passed the checks does not cause this: it ships a Standard fix and the run is complete. |
| 130 | The operator stopped the run with Ctrl+C, or pressed Ctrl+C a second time to exit sooner (the batches still running are canceled first). What finished is saved. Resume it to run what remains. |
| 143 | The operator stopped the run with SIGTERM. What finished is saved. Resume it to run what remains. |
| 129 | The run was stopped by SIGHUP: the terminal it ran in was closed. The same stop as SIGTERM. What finished is saved. Resume it to run what remains. |

**Stopping a run from the command line.** Press **Ctrl+C** (or send SIGTERM) to stop `camerata
inspect` cleanly, as the app's stop does: no further part is sent, every batch the AI service is
still working on is canceled there so it stops costing money and what finished is already saved.
Closing the terminal it runs in (SIGHUP) is the same stop as SIGTERM and exits with code 129; the
failure report lists every batch by id, canceled or not. The run's own messages after that go
nowhere because the terminal is gone; the stop still finishes. A run started with `nohup` keeps
SIGHUP ignored: closing the terminal does not stop it.
A stop also stops every program the run started and everything those programs started in turn: the
Claude Code command line and its tools, the delegate agents a lead agent hands work to, a check's
shell and what it runs, cargo and its compilers, npm, pip, git and the scan tools. The same holds
for every other `camerata` command: Ctrl+C, SIGTERM or closing the terminal stops the programs it
started before it exits (130, 143 or 129), and a program the app or a scan stops for any reason (a
timeout, a Stop, a quit) is stopped with everything it started. The same holds when you close
the terminal the app or its server runs in (a server started with `nohup` keeps SIGHUP ignored).
Each is first asked to stop, then
given up to 2 seconds before it is ended, so a stop or an exit can take that long. Nothing is left
running, or billing, after it, except a background service a build tool starts on purpose to
outlive it and share with other builds (the sccache server, the Gradle daemon): those keep
running, as they would after a build you ran yourself.
The programs Camerata starts cannot ask you anything in the terminal. git's prompt for a user name
or password and ssh's prompts for a password, a key passphrase or a new host key are turned off:
the command fails at once with git's or ssh's own message (`terminal prompts disabled`, `Host key
verification failed.`). Store the credential where git and ssh find it without asking (a credential
helper, the ssh agent, `known_hosts`).
The command prints the run id and exits within 10 seconds, with code 130 after Ctrl+C or 143 after
SIGTERM (the codes a shell gives a process those signals end); `camerata inspect --resume <ID>` runs
what remains and gives the same result as an uninterrupted inspection. A batch the service would not
cancel is printed with its id and listed in the failure report beside the ledger ("could NOT be
canceled"): cancel it by hand in the Anthropic console, since it may still run and be billed. If
the stop is slow (the service is slow to answer a cancel), press Ctrl+C again to exit sooner with
code 130. A cancel the service has not answered within 7 seconds is listed as not canceled, and the
command never waits past 10 seconds after the first Ctrl+C or SIGTERM. When it exits before the stop
finished (a second Ctrl+C, or the stop still at work 8 seconds after the first signal because the
run is stuck), it first asks the service to cancel every batch still running, in the time left of
those 10 seconds, and writes a stop note to the failure report: the signal, why it exited early and
each batch by id, canceled or "could NOT be canceled". So no batch is left running unrecorded, even
when the run itself is stuck. Pressing Ctrl+C once more while it cancels exits at once; the batches
whose cancel had not answered are still listed. A batch the exit had no time left to wait for is
listed as "no time was left before the exit to wait for the cancel". After a stop nothing is
exported, internal or for a client, even when the last stage finished during those seconds. A
stopped `--recheck-saved` names its run for `--resume` and writes its failure report like any run. The
app's Stop does the same for a scan the app started: nothing is sent after it and a call that is
waiting for the network sends nothing more.

Saved runs live in the Camerata state folder under `runs/`, one folder per run, readable only by
the operator: they hold model answers derived from the code. Camerata keeps the newest five runs of each
project. A run that is not complete is deleted only when a newer complete run exists for the same
commits.

---

### Finishing or rechecking a saved run on a newer build (`--recheck-saved`)

A whole rerun cannot finish a run when the newer build changes anything a model was asked (a stored reply is found by the digest of its exact request). `camerata inspect --recheck-saved <RUN-ID|latest>` does the smaller job: it reads the run's saved sealed report, ledger and stored replies, uses every saved result as saved, and runs only what the newer build changed.

- The final checks run again on the rows as saved: the convention accounting, the seal and the release gate. Only the convention accounting is run again, and the failure the first build stored for it is replaced by this build's result of the same check. The stored stage checks (the row accounting of each stage) are not run again: their stored result stands.
- The delta: each clone check part that failed because the judge's reply could not be read. Its request is rebuilt exactly as the inspection built it from the unchanged repository, its stored reply is read with the current reader, and no model is asked. A confirmed clone gets the rule's standard fix text at export.
- The secret search over build output, vendored code and lockfiles, when the saved run was made by a build without it. It opens the files of those three classes in the inspected clones, at the commits the run recorded, with no model call, and a new row joins the report through the same deterministic steps as the rows of a redone clone check. A row at the rule, path and line of a saved row is not added. "How this was done" names the classes of file that were searched on the newer build, the number of files opened and the rows added. `--dry-run` prints, before the real run, the new rows it would add for each class ("vendored code and installed dependencies: 2 file(s) met, 2 opened, would add 4 new row(s)"); it counts them after the same merge steps the real run applies (a collapse or a stack exception can join or set aside a row found), so it says what the real run then adds, and the real run reports the rows it added. A run whose security floor did not run, or a clone that is no longer at the recorded commit, is not searched, and the command says so; the report then claims nothing about those files.
- Rule fit (below): the engine's own match and the decisions the run already holds are applied with no model call. With `--judge-rule-fits` the rule fit judge is asked about the finder-named ids that have no decision yet, ten ids a call.
- Nothing else runs: no tool preview, dependency audit, finder, fix stage or group review.

**The rules it uses.** A recheck checks and exports with the rules the run ran with, as saved with the
run (its rule snapshot), never the rule library installed now. A later change to the library (a rule added, dropped
or moved to another domain) does not stop a recheck, does not change which rules it checks and does not
reach its package. The installed library must still load in full, or the
recheck is refused as any run is. A run saved before runs kept their rules is checked against the
installed library, which must then be the run's own (the same digest); otherwise the recheck is refused
and names the cause. If the run's saved rules are there but do not read back as the rules it ran with,
the recheck is refused, nothing is changed and the installed library is never used in their place: run
a new inspection.

**A complete run.** A run that finished and wrote its package can be rechecked too, so it picks up
what a newer build's checks add (for example the secret search above, or a change to dependency
scope or upgrade grouping). It runs the deterministic checks only and asks no model:

- It is refused before anything runs if a step would need a model call: finder-named ids that have no
  rule fit decision, or a clone check part its stored reply does not settle. With `--judge-rule-fits`
  the judge is asked about those ids; the command prints how many ids and calls first, and the run
  record notes that the recheck made model calls.
- The package you already released stays exactly as released. `--export` must name a new file; the
  command refuses the saved package path or any file that exists, before it reads anything. This holds
  on every later recheck of the run too, including after one that ended held.
- If the report changes, it is sealed as a new report version. The earlier report is kept in the run's
  folder under its seal (`report-<seal>.json`), and the run records both builds and the seal of the
  version it replaces. If nothing changed, nothing is written and the command says so.
- Every package's cover states its report version and the date it was sealed ("Report version 2,
  sealed <date>") and, on its own line, "Inspection started <date>" (when the inspection started,
  which never changes). Version 1 is sealed when the inspection finishes, so an inspection that
  started before midnight UTC and finished after it shows the next day on the version line and the
  start day on the inspection line. The README and the manifest call the same version date
  "dated". A new version adds "Replaces the report
  dated <date>." with the date the replaced version was sealed. The manifest carries the same version
  and dates, and an internal package also states the replaced version's seal in its README and
  manifest.
- If the new rows need reviewer decisions, the new version is saved and the run is held for them, as
  for any held run; only the new rows are counted. A later recheck of the held run keeps the same
  version number and the report it replaces, since your client still holds the released one. Any
  other release gate refusal changes nothing, and the run stays complete.
- If the command is killed after it wrote the new package and before it saved the run, the package
  is on disk but the run does not record it, and the run still reads complete. The next recheck
  refuses that file name because it exists: give a new one. Do not send the orphaned file; the run's
  notes name every package it released.
- If `--judge-rule-fits` made model calls and the command then refuses, the run's notes still say
  that the calls were made.

A held run (every part done, and only the client release gate refused for reviewer decisions not made yet) is accepted too: with no failed clone check part left, only the final checks and the export run again, with no model call, and the run is saved held again if the gate still refuses for decisions. A run whose gate refused for any other reason (for example a key in a file name) is incomplete with the refusing checks named, and is accepted the same way.

If a stored reply still cannot be read, the command refuses and names the part. With `--reask-failed-judge` (or `--reask-failed-judge=<COUNT>`, default 5) it lists each such part, then asks it once on the clone check model the run recorded, within `--max-cost-usd`. It refuses if the saved report or ledger is missing or unreadable, the repository is not the tree the run read, the prompts differ, or, for a run saved before runs kept their rules, the rule library differs, a part was judged in part, or (client run) the build has uncommitted changes. It also refuses when a clone check part failed and the saved report does not record when it was sealed: the time tells the first build's answers from a later recheck's own re-ask, and without it the recheck cannot tell them apart, so it asks nothing and writes nothing (run a new inspection). If the release gate refuses, no export is written (the rechecked report is saved on the run). No API key is read unless a part is asked again or the rule fit judge is asked (`--judge-rule-fits`). The line printed when the key is read names what it is read for: a clone check re-ask (with the number of parts asked again; a part may take more than one call), the rule fit calls or both. `--dry-run` prints what the recheck would do (per failed clone check part: its rows, candidates, batches rebuilt and whether it would read again, ask again or refuse) and the refusal a real recheck would make, then stops: no call, no credential, nothing written. The run, the ledger and "How this was done" name both builds and what ran again.

```
camerata inspect --recheck-saved <RUN-ID> --repo <PATH> --export <ZIP>
camerata inspect --recheck-saved <RUN-ID> --repo <PATH> --export <ZIP> --reask-failed-judge
camerata inspect --recheck-saved <RUN-ID> --repo <PATH> --dry-run
camerata inspect --recheck-saved <RUN-ID> --repo <PATH> --export <NEW-ZIP>    # a complete run
```

### Findings the finder named itself: rule fit and rule candidates

The finder files a problem it cannot tie to a rule on the checklist under a name it makes up (an id
that starts with `AI-`). Two of those names can be the same kind of problem, and each used to stand as
its own rule, so one problem could show as many Fixes. Rule fit puts such a finding under a rule from
the library, but only on a **genuine fit**: the finding is what that rule describes.

- **A fit.** The findings under that name move under the library rule and group with its Fixes. The
  workbook and the tickets name and count them under that rule too: the Rule and Rules columns show
  the library rule, a Fix lists it once and "N of M rules" counts it once. Each finding keeps its own
  name (shown as detail in its Rule ids cell, "filed by the finder as" that name, also on All source
  rows and Ruled out), wording and decisions; the reason for the fit is recorded on it. It sits in
  the library rule's area and cites the rule's standard, unless a reviewer changed its area.
- **No fit.** The findings stay exactly as found. Camerata never merges two made-up names because
  they look alike and never sweeps them into a catch-all group.
- **Rule candidates.** Every name with no fit is a rule candidate: a possible new rule for the
  library, for the owner to decide on later. (This is not the same as the *proposed rules*, which are
  the rules picked for a repository at onboarding.) The list is the operator's and is never in a
  client package.

It runs in two steps. First the engine's own match, with no model call: a made-up name fits when its
words are the words of exactly one library rule's id (for example `AI-RAW-SQL-CONCAT` and
`SEC-NO-RAW-SQL-CONCAT-1`), and words like `NO` and `MISSING` cannot turn the meaning round. A made-up name that carries a
word like `NO`, `NOT`, `NEVER`, `AVOID`, `DONT`, `REQUIRE`, `MUST`, `ALWAYS` or `USE` is never matched by
name, even to an id with the same words (`AI-NO-RETRY-LOOP` and `AI-MISSING-RETRY-LOOP` are never matched
to `ARCH-NO-RETRY-LOOP-1`; the judge decides them). `MISSING` alone fits a rule that requires the thing
(`AI-MISSING-REQUEST-TIMEOUT` fits `ARCH-REQUIRE-REQUEST-TIMEOUT-1`), and a name with no such word fits a rule that forbids it. A rule
the inspection checked the repository for is never matched by name alone. Then the **rule fit judge**, a model (the **Rule fit model** row of the
Inspection settings, Claude Sonnet 5.5 unless set, or `--rule-fit-model`): it is shown the name, a few
of its findings and a short list of library rules, ten names a call, and answers with one of those
rules or none. That answer is only a proposal, because it was made from the rule's title. A second
call shows the judge the rule's **full text** beside every finding of the name and their code, and the
findings are filed under the rule only when the text covers all of them. When the text names such a
case as correct, does not cover it, or the judge is not certain, the findings stay under their own
name, with the reason on the run. No finding is dropped or lowered by this. When the finder had
reviewed the same place with that rule and found nothing wrong, the judge is told so, and must then
point to the words of the rule that say otherwise. Once a finding is filed under a library rule, that
rule's severity limits hold for it, and a severity that changed says why. Rules on the repository's own checklist are on that list too. When the judge fits a
finding to one of them, the Rules checked sheet shows that rule with what it found ("Found 1 place"),
never "Clean". Every answer is saved on the run, so a name is asked about once. The judge's model is
fixed when the run starts: a resume or a recheck uses the same model, whatever the project names now.
A run started before rule fit existed has no model fixed; the first recheck that asks the judge fixes
the model it asks on, and every later recheck uses it.

In a new inspection both steps run on their own, before the group reviewer. The judge's answer is
read name by name. When part of it is damaged, cut off or missing, the good answers are kept and the
judge is asked once more about the other names only; every call counts toward the cost and the spend
limit. The same answer given twice counts as one, and two different ones are asked again. A judge that
twice names a rule that was not on its list has said that no listed rule fits, and the run notes the
name and the rule. A name that still has no answer, whose rule was not checked before the run
stopped, or whose call failed is marked **not judged**: nothing is guessed, the findings stay as found, and the run lists the name. A name not judged holds the run, however it came about (a failed call, a recheck
without the flag, a run saved before rule fit existed, an inspection stored in the app before rule
fit, a run with no rule library): a name with no decision at all counts as not judged. A name that
is left only as a place merged into another finding is compared too, and once it fits, that place
counts under the library rule. When the name holds the run, the run is incomplete, its status and the
report say "N problem name(s) the finder made up were not compared with the rule library" and name
the way on, an internal export is marked incomplete, and a client export is refused. A failed
call is also a failed part, so the failure report names it ("rule fit"). The way on depends on where
the inspection ran. An inspection run from the app is resumed from the app: choose "Run what
remains", which shows its estimate before anything runs and asks the judge again for the names left
not judged, and only those. The recheck below refuses an inspection run from the app. For an
inspection run from the command line, run the recheck below with `--judge-rule-fits`: it asks about
the names left not judged, and only those. `camerata run import`
of a run saved before rule fit existed records its names not judged, so the app reads the inspection
as held until such a recheck. An inspection stored before rule fit existed does not say where it ran,
so its reason names both ways, each for its kind of inspection.

Three cases never hold the run for a name with no decision. A library rule whose id starts with
`AI-` (such as `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`) is a rule of the library, not a made-up name,
so an inspection with no AI review is never held for it. An inspection stopped before rule fit (by
the spend limit, an outage or a repository it could not inspect) is already held by what stopped
it; the resume compares the names when it finishes, so no recheck is named for it. A finding you
added with a name of your own is shown under that name and does not hold the run: a recheck reads
the stored run and would never see it. A rule id you edited does not hold the run for that row's own
name either, but the places merged into the row keep the names the finder gave them, so a made-up
name among them still holds the run until a recheck compares it, even when you gave the row that
same name.

On a saved run, use the recheck:

```
camerata inspect --recheck-saved <RUN-ID> --repo <PATH> --judge-rule-fits --dry-run
camerata inspect --recheck-saved <RUN-ID> --repo <PATH> --export <ZIP> --judge-rule-fits
camerata run rule-candidates --run <RUN-ID>
```

The first line prints how many names the judge would be asked about and how many calls that is, and
sends nothing. The second asks, and prints the calls it made. Without `--judge-rule-fits` a recheck
applies the engine's match and the saved answers only and makes no call; a later recheck with the
flag asks about what is left, and until then the run is held. A client recheck without the flag is
refused before anything runs while any name is not judged, and the refusal names the flag. A name with a saved fit or no fit is never asked about again.

`camerata run rule-candidates` prints each candidate (the name, how many findings carry it, their
repositories, one line from the findings, **no fit** or **not judged** and why) and, below, each
fitted name with its library rule and the reason. `--json` prints the same list as JSON. The same
list is saved as `rule-candidates.json` in the run's folder, beside `report.json`, every time the
report is saved.

### Seeing what a run would take on (`--plan-only`)

`camerata inspect --plan-only` takes the flags of a real run and prints what it would take on, then stops: per repo the files, lines and bytes admitted and the files left out by reason (the same reasons, in the same order, as the report's Coverage); per piece its files, bytes, context and checklist bytes, first request size and turn limit; the pre-flight cost projection (projected, API prices) and the spend limit it would run under; the full-scan estimate and suggested spend limit `camerata count --estimate` prints for the same repos; every warning. The app's **Pre-flight** panel (§3c step 3a) shows the same plan. It makes no model call and no network call, reads no credential and saves nothing. It exits 0 when a real run would start and non-zero, with the reason, when it would refuse (a spend limit under the projection, a build with uncommitted changes on a client run, an Agent finder run with a current baseline and no `--full`).

### Rerunning a saved run's deterministic checks (`--rerun-deterministic`)

A resume refuses a different build of Camerata, which is right for model work but means a bug in a deterministic stage (the tool previews and their merges, the convention accounting, the ledger and integrity checks, the collapse, the export) cannot be fixed on a saved run without paying for a whole new inspection. `camerata inspect --rerun-deterministic <RUN-ID|latest>` runs those stages again on the build you are running, from the run's saved inputs, and asks no model.

- Every model reply comes from the run's store. The finder, the group review, the fix text and the clone and duplicate checks keep the results and models of the build that made the run. The rule fit judge is the one exception: a rerun reads its stored replies, and a name with no stored reply is left not judged (a run saved before rule fit existed has none), never a refusal. Any other reply the run does not hold refuses the whole rerun: the refusal lists every missing reply, nothing is sent and no export is written. A run with a failed or never-answered model part needs a normal `--resume` on its own build first.
- It refuses, naming the cause, when the models, the rules the scan asks about, the questions Camerata asks the model (the prompt schema numbers) or the rule library differ from the saved run. Until runs carry their own rule snapshot (#560) the live rule library digest must equal the one the run recorded.
- A normal `--resume` on another build is still refused. A client inspection needs a build with a commit and no uncommitted changes, because the report names it.
- Both builds are recorded in the run (`reruns` in `run.json`), in the ledger, and in the report's "How this was done". No API key is needed. `--export` may be given again; everything else is the saved run's. A run that is already complete is not rerun.

## 12. Feature flags (opt-out)

Camerata uses **feature flags** to gate features that are optional or under evaluation without code
branching. Every flag defaults **ON** (opt-out model): a flag absent from all sources is enabled. A
flag is turned off only by setting it to `false` explicitly.

### Setting flags

Flags are read from a **`.camerata/features.toml`** file at startup, and can be overridden per-flag by
an environment variable. Only an explicit `false` disables a flag; an absent or any other value leaves
it at its configured default.

```toml
# .camerata/features.toml
soc2 = false
```

```bash
export CAMERATA_FEATURE_SOC2=false   # env override; disables the flag
cargo run -p camerata-ui
```

### Current flags

There are currently **two** runtime flags:

| Flag | Env override | Default | Shipped value | What it controls |
|---|---|---|---|---|
| `soc2` | `CAMERATA_FEATURE_SOC2` | ON (opt-out) | **OFF** (the repo's `.camerata/features.toml` sets `soc2 = false`) | The SOC-2 gap-analysis lens in the deep audit tier (§11). |
| `model_prompt_redaction` | `CAMERATA_FEATURE_MODEL_PROMPT_REDACTION` | ON | ON | Removes secret values from everything sent to a model. Operator only, no screen for it. **Environment variable only**: the file cannot switch it, so a client repository can never decide that its own code reaches a model unredacted. Turning it off prints a warning at startup and on every call. |

So although the flag *defaults* on under the opt-out model, **SOC-2 is shipped OFF**: the checked-in
`.camerata/features.toml` sets `soc2 = false`, so the SOC-2 lens does not run unless the operator re-enables it.
When `soc2` is false, only the SOC-2 lens is skipped; the deep-security and threat-model lenses of the
deep tier still run, and the deep report is valid with an empty SOC-2 section. (Deep-security and
threat-model are part of the deep tier and are not separately flag-gated today.)

### Why flags?

Flags let us:
- **Ship features on day one** without inflating defaults (e.g., SOC-2 analysis is optional until validated).
- **A/B test** features with real users before committing to permanent defaults.
- **Kill or pivot** features fast if they don't land (no messy deprecation dance).
- **Support air-gapped or offline deployments** that opt out of certain AI passes.

---

## 13. Understanding rule types

Every rule in Camerata's corpus carries an `enforcement` field that answers one question: **how objectively can conformance be checked?** That single property decides where the rule is written and how it's enforced.

![Camerata enforcement model: rule sources feeding the check layers](enforcement-model.svg)

The diagram above is the canonical **stage** model, L1 Security · L2 Mechanical · L3 AI code review · L4 Origin/CI and how rules feed each layer (full write-up: [`ENFORCEMENT_MODEL.md`](ENFORCEMENT_MODEL.md)). The table just below is a **different, related axis**: the rule *enforcement modalities* (how objectively a rule can be checked), which determine *what kind of wiring* a rule needs.

> **Numbering note (reconciled).** This section and §14 now follow the canonical stage model above:
> any reference that means **CI** reads **L4**, and the AI code reviewer (§6a) is the actual **L3**.
> The one remaining legacy is the `layer3_only` rule flag in **code**, which means "CI-only (L4)"
> despite its name; it is intentionally not renamed to avoid a code migration, so grepping the source
> for "layer3" finds the CI tier. See §7 for the canonical enforcement table.

### The four-layer model

| Rule tier | Blocks the agent's write (gate) | In-loop dev checks | The repo's CI | Scan report |
|---|---|---|---|---|
| **Deterministic floor** (built-in secret/key/SQL/TLS checks) | Yes | No | No dedicated job | Yes |
| **Mechanical** (off-the-shelf linter, e.g. ESLint rule, Clippy lint) | Some | Yes (built-ins + the manifest checks) | Yes (generated) | Yes |
| **Architectural** (the operator builds a custom checker, e.g. API layering via dependency-cruiser) | No | Once the operator registers the checker in `.camerata/checks.toml` | Yes, once the operator builds it | AI review only |
| **Prose / Structured** (advisory) | No | No | No | AI review |

**Security gate rules** are not a corpus category the operator authors into. They are a small, hardwired set of rule-ids built directly into the MCP gate (see §7). They run before any write touches disk, require no build and are always on. The operator does not select them; they cannot be turned off per-repo. The audit surfaces them as "deterministic floor" findings because they are the exact same checks the gate enforces on new writes. The gate rules are `SEC-NO-HARDCODED-SECRETS-1`, `SEC-NO-RAW-SQL-CONCAT-1`, `ARCH-NO-SECRETS-IN-URL-1`, `SEC-NO-PATH-ESCAPE-1`, `SEC-NO-SECRET-FILES-1`, `SEC-NO-PRIVATE-KEY-1`, `SEC-NO-VENDOR-TOKEN-1`, `SEC-NO-SECRET-FILE-1`, `SEC-NO-DISABLED-TLS-1`, `SEC-NO-UNSAFE-DESERIALIZATION-1`, `SEC-NO-CAMERATA-CONFIG-1` and `SEC-NO-GIT-STATE-MUTATION-1`. (The registry also holds `GOV-1`, a test rule that denies paths containing the word "forbidden"; it is not a security rule.)

The remaining four are the corpus enforcement modalities, from most human-judgment to most automated:

| Bucket | What it means for the operator | Where it's enforced |
|---|---|---|
| **Mechanical** | An existing linter catches it. Every mechanical rule maps to a real, named linter rule in a per-language tool (clippy, ruff, eslint, golangci-lint, etc.). | Local layer-2 check runner (fast, in the dev loop, across all detected languages) **and** CI (authoritative backstop). |
| **Architectural** | Machine-decidable but needs a custom AST check; no off-the-shelf linter expresses it (e.g. "handlers never touch the DB directly"). | Custom CI check (or agent directive as a fallback while the checker is being built). |
| **Structured** | A concrete design contract with a clear conform/violate answer, but not lint-able. Examples: "repositories return domain types," "API version lives in the URL prefix," "cursor not offset pagination." A human can verify it objectively; a linter cannot. | PR review (human, binary yes/no). |
| **Prose** | A principle or idiom where a human must judge conformance: "interfaces are small and cohesive," "optimization by default," "errors are wrapped with context." Reasonable engineers may weigh these differently on the margin. | PR review (human judgment). |

### Opt-in CI security rules (never auto-recommended)

A few `mechanical` rules carry an **`opt_in_only`** flag: they are grounded against a real tool but are
**never pre-checked** during onboarding; the operator opts in deliberately. The two security-scan rules
(`CICD-SEMGREP-SECURITY-SCAN-1`, `CICD-CODEQL-SECURITY-SCAN-1`, §3 step 6) are the current examples;
they exist to generate a security-scan **CI story** for a DevOps engineer, not to constrain the agent's
code, and they have **no default option** so selecting one forces a conscious tier choice. CodeQL also
carries **`layer3_only`**; its whole-program database build is too heavy to run at the scan preview or
in the dev loop, so it is CI-only (L4 in the canonical model) and never appears in the scan-time
preview. Note: the `layer3_only` flag name is a legacy artefact that predates the L3 AI reviewer;
it means "CI / L4 only", not "only at L3". See §7 for the canonical stage numbering.

### The objectivity spectrum

One way to read the four modalities is as a single spectrum: how far can the conformance check shift from human to machine?

| Modality | Conformance test | Written to | Enforced by |
|---|---|---|---|
| prose | human judgment / matter of degree | `AGENTS.md` | PR review |
| structured | human, binary contract | `CONVENTIONS.md` | PR review |
| mechanical | existing linter | `CONVENTIONS.md` + CI | local check runner + CI |
| architectural | bespoke AST check | `CONVENTIONS.md` + CI | custom check |

### Prose vs. structured: the line that matters most

Both prose and structured rules carry the same TOML shape and both live outside CI; they are directives the agent follows and that engineers review. The difference is one of judgment:

- **Prose** rules require a human to *judge* conformance. They live in `AGENTS.md` because they are principles the agent reads and applies by spirit.
- **Structured** rules require a human to *verify* conformance against a clear binary contract. They live in `CONVENTIONS.md` because they are concrete, citable conventions.

"The API version lives in the URL prefix" is structured: the operator can check any endpoint and give a definite yes/no. "Interfaces are small and cohesive" is prose: engineers weigh it and the answer is a matter of degree.

### Where rules are written

`arm.rs` routes rules to files at emit time: `prose` → `AGENTS.md`, everything else (`structured`, `mechanical`, `architectural`) → `CONVENTIONS.md`. That routing is the live source of truth (see `crates/server/src/arm.rs`). The format string at the top of each generated file explains this for anyone reading the repo without Camerata open.

### Custom rules are always prose or structured

The four modalities above describe **corpus** rules. A rule the operator authors (a custom rule, §10) is a
free-text directive with no `enforcement` field, so in practice it is only ever **prose** or
**structured**: an advisory directive the agent follows and a human reviews. A custom rule cannot be
`mechanical` or `architectural` on its own: those require an existing linter mapping or a bespoke
checker, which Camerata can't conjure for a rule it has never seen. To enforce a custom rule
deterministically, open a development task to build that linter mapping or custom check, then it
graduates out of the advisory tier.

### Rule provenance badges

Every rule also carries a `verification` badge (shown in the Rules view):

| Badge | Meaning | Pre-checked at onboarding? |
|---|---|---|
| **Verified** | A human explicitly checked the rule and its cited sources. No agent may set this. | Yes |
| **Grounded** | The onboarding agents found and cited at least one real source (linter rule id, language spec, framework best practice). | Yes |
| **Policy** | A deliberate project or team decision with no external authority to cite. | Yes |
| **Needs recheck** | Was verified; the cited source has since drifted. Still backed by a citation. | No |
| **Draft** | AI-generated, nobody reviewed it, no citation found. Advisory only. | No |

The full five-tier table, and why `policy` is armed while `needs_recheck` is not, is in §9
"Verification badges". The mechanical rules in the current corpus are grounded (each maps to a real,
named linter rule that was validated to exist). None are verified yet; that is a deliberate
human-only step the maintainer keeps. Grounded is the baseline for a shippable rule; verified is the
gold standard the operator can cite to an auditor.

---

## 14. Wiring CI gates: the check manifest (SSOT)

When the operator clicks the onboarding buttons to create CI stories (§3 step 6), the stories teach a single
wiring model: **one entry in `.camerata/checks.toml` enforces a check at BOTH the in-loop dev gate
(Layer 2) and the generated CI workflow (Layer 4).** There is no "wire it twice" step.

### Why a single source of truth matters

Without a shared definition, Layer 2 and Layer 4 can drift: a custom linter the operator adds to CI never
reaches the dev loop, so the agent gets no early feedback and can produce code that passes locally
but fails in CI. The manifest eliminates this structurally; both consumers read the same file.

### The manifest schema

```toml
# .camerata/checks.toml
[[check]]
id       = "ARCH-API-LAYERING-1"         # stable rule id; used as the violation id on nonzero exit
name     = "API layering"                 # short human label shown in bounce-back messages
command  = "scripts/check_layering.sh"   # shell command, runs from the repo root (sh -c)
severity = "high"                         # "high" | "medium" | "low", informational; all severities block
in_loop  = true                           # true = run at Layer 2 AND Layer 4; false = CI-only
```

All five fields are required. A missing field is a parse error, not a silent misconfiguration. A
missing manifest is never fatal; the built-in language runners (cargo/clippy/eslint/ruff/etc.)
are always unaffected.

**`in_loop` decides when the check runs:**

| `in_loop` | Runs at | Use when |
|---|---|---|
| `true` | Layer 2 (dev loop) AND Layer 4 (CI) | Check is fast (under 30s), needs no external secrets or services. The agent gets early feedback. |
| `false` | Layer 4 (CI) only | Check needs secrets, an external service or takes too long to run mid-loop. CI is always the authoritative backstop. |

**The manifest is agent-protected.** The gate rule `SEC-NO-CAMERATA-CONFIG-1` blocks any agent write
to the `.camerata/` directory. Editing the manifest is always a human/operator commit. This prevents
the canonical gate-weakening attack: an agent cannot disable the rules that govern it.

### Mechanical vs. architectural: two different paths

The onboarding flow files **two separate CI stories** (one per enforcement tier) because the
implementation work is fundamentally different:

**Mechanical CI story** ("Wire mechanical (off-the-shelf linter) rules into CI", with the repo name): each selected mechanical rule maps to an
off-the-shelf linter. The story shows a per-rule manifest entry template. The implementation is:
fill in the correct command + pinned version, commit the manifest, done. No custom checker design
needed.

**Architectural CI story** ("Wire architectural (custom-checker) rules into CI", with the repo name): there is NO off-the-shelf linter for
architectural rules (e.g. "service layer never touches the DB directly"). The story walks through
a four-step process:
1. Design a deterministic checker (options: a shell script, a custom Semgrep rule, an AST pass,
   a dependency-cruiser config: anything that exits 0 for clean and nonzero for a violation).
2. Add the manifest entry with pinned tool + version + install command.
3. Regenerate the CI workflow.
4. Verify the check at both Layer 2 and Layer 4.

The story includes a worked example for API-layering enforcement via `dependency-cruiser`, as this
is the most common architectural check pattern.

Scope each architectural rule as its own sub-task; do not block the mechanical story on this design
phase.

### What apply writes: the closed loop

When the operator clicks **Add rules to repo(s)** (§3 step 5), the apply step is now the upstream source for
everything Layer 2 and Layer 4 consume. The loop that was previously open is now closed:

```
Apply (Camerata UI)
  └─ writes  .camerata/checks.toml   (the SSOT manifest)
                 |
       +---------+---------+
       |                   |
  Layer 2               Layer 4
  (dev loop)             (CI)
  ManifestCheckRunner    camerata-gates.yml
  reads checks.toml      generated from checks.toml
```

Before this was wired, the apply step wrote a `.camerata/ci-checks.json` file and a placeholder
`camerata-governance.yml` that nothing in the runtime consumed. Those are gone. Now apply emits the
real `.camerata/checks.toml` (the exact format `load_manifest` parses) and the real
`.github/workflows/camerata-gates.yml` (the same file the workflow endpoint below produces). There is no "wire it twice" step and no divergence between what the apply step wrote and
what the runtime executes.

**`.camerata/checks.toml` is the single file the operator edits to manage custom gate checks.** One change
there is automatically reflected in both Layer 2 (next dev run) and Layer 4 (next CI run after
commit). The `camerata-gates.yml` workflow is regenerated from it on demand; it is never the
authoritative source, only the derived output.

### Regenerating the CI workflow

After editing `.camerata/checks.toml`, regenerate the CI workflow by running **Emit rules locally**
in the Rules view (§4) or **Add rules to repo(s)** again, both of which rewrite it, or by calling
`POST /api/projects/active/generate-ci-workflow` from a script. There is no separate button for it. The
workflow is derived entirely from the manifest, so regenerating it is always safe to repeat.

### `camerata-check` severities and which findings fail the build

`camerata-check` reports each finding at the same severity the operator's Camerata report shows. It runs
the checker's severity through the rule corpus's severity bounds (a rule's minimum severity, its
maximum severity, the deviation ceiling and the rule that a finding with no location is
informational), using the same implementation the inspection and its exports use. For example,
ARCH-DEAD-CODE-1 is capped at `low` by the corpus, so the CI gate reports it at `low`.

Which deterministic findings fail the build:

| Severity after the bounds | Default run | `--strict` |
|---|---|---|
| `critical`, `high`, `medium` | fails the build (exit 1) | fails the build |
| `low`, `info` | advisory: reported, exit 0 | fails the build |

The bar is one constant (`FAIL_AT_SEVERITY = "medium"` in `crates/camerata-check/src/lib.rs`).
The reasoning: a low-severity consistency finding is worth seeing on every pull request, but it
should not block a merge. Needs-review findings never fail a default run, whatever their
severity. The human output tags an advisory finding `deterministic, advisory`; the JSON output
carries `blocking_count`, the number of findings that failed the build.

The corpus is read from the bundled rules, or from the directory in `CAMERATA_CORPUS_PATH`. If
it cannot be loaded, the gate still runs and still applies the bounds that need no rule, but a
finding keeps the checker's own severity, the JSON says `"corpus_bounds_applied": false`, and the
human output says so. When the operator vendors a built binary into a CI image, also copy the corpus
(`crates/rules/principles`) and set `CAMERATA_CORPUS_PATH`.

### `camerata-check --strict` and Firebase rules kept in the console

`camerata-check --strict` fails when a Firebase project's security rules live only in the
Firebase console (the repository holds no rules file the project deploys), because those rules
are reported as not assessed and a strict gate must not pass on something it never checked. That
is intended; commit the deployed rules file, or run without `--strict`.

---

## 15. Tool-version pinning and the drift error

Even with a single manifest definition, a check can still disagree between Layer 2 and Layer 4 if
the two environments run **different versions of the same tool**. For example, a `dependency-cruiser`
rule that was valid under version 5.x may emit different findings under 6.x. The manifest solves
this with three optional pinning fields:

```toml
[[check]]
id       = "DEP-CRUISER-LAYERING-1"
name     = "dependency-cruiser layering"
tool     = "dependency-cruiser"                        # the binary name
version  = "6.3.0"                                     # EXACT version, no ranges or carets
install  = "npm install -g dependency-cruiser@6.3.0"   # the exact install command
command  = "depcruise --config .dependency-cruiser.cjs src"
severity = "high"
in_loop  = true
```

**`version` must be an exact version string, not a range (`^6.3.0` or `>=6`) .** Ranges allow the
two environments to land on different patch releases and disagree. Pinning an exact version is what
makes the SSOT property hold end-to-end.

### What happens at Layer 4 (CI)

The generated CI workflow emits a **dedicated install step immediately before the check step**:

```yaml
- name: "install dependency-cruiser (6.3.0)"
  run: npm install -g dependency-cruiser@6.3.0

- name: "dependency-cruiser layering (DEP-CRUISER-LAYERING-1)"
  run: depcruise --config .dependency-cruiser.cjs src
```

CI always installs the pinned version, so the check runs against the exact tool version the operator declared.

### What happens at Layer 2 (the operator's machine)

Layer 2 does NOT install tools: installing in the dev loop is too heavy. Instead, before running a
pinned check, Camerata verifies that the operator's local tool version matches the pinned version. If it does,
the check runs. If it doesn't, the operator gets a clear error like:

```
local dependency-cruiser is 5.1.0 but manifest pins 6.3.0
install the pinned version: npm install -g dependency-cruiser@6.3.0
```

The check is **skipped** (not silently run on the wrong version) until the operator reconciles. This is a
violation, not a warning: a warning would still let the loop complete "green" on the wrong tool,
which defeats the whole point.

**To fix a drift error:** run the `install` command shown in the error message (it's always the exact
command from the manifest's `install` field), then re-run the operator's dev loop. This protects the operator from the
"passes locally, fails in CI" class of surprises.

**Checks without pinning fields** run normally at both layers with no version check; the operator gets the
system-installed version at each environment. Add pinning when a check's output is sensitive to
the exact tool version.

---

## 16. Token usage meter

A compact, persistent **usage meter** is pinned to the right of the cockpit nav row. It shows the operator's
cumulative token and dollar spend for the current session: `<tokens> tok · $<cost> · <calls> calls`.
Click it to expand a by-model breakdown table.

When the provider is rate-limiting requests, the meter swaps to an amber pulsing badge that says the provider is rate-limiting and the request is retrying instead of the normal readout. This clears automatically when the next request
succeeds.

The meter accumulates spend across ALL model calls: the audit, calibration, research chat, story
authoring, decomposition, clarification and fleet runs, not just the last audit. That includes the
agent finder's own calls and the rows of a Message Batch, so for an inspection that is the only
spend of the session the meter shows the same dollar figure and calls as the run's actual cost. A
resumed run does not add again the replies an earlier attempt paid for and the resume reused. It is
purely observational: it does not change model selection, retry behavior or the gate.

---

## 17. Settings

Settings is a **single consolidated nav item** inside a project. It is split into two clearly-labeled
scopes.

### Cross-project settings (apply to all projects)

- **OpenRouter API key**: for API-path model access. Stored in the system keychain; shown masked.
- **Anthropic API key**: needed by any project whose own Backend is set to **API** (see below), and
  by the chat assistant when the **Chat backend** is set to API. Its row, **Anthropic API Key**, is
  always in Settings, in the cross-project section, whatever the Chat backend is: a new project
  runs inspections on the API, so the key is not hidden until the backend is switched. Stored in
  the system keychain; shown masked. When an inspection needs the key and none is saved, the
  pre-flight names it and its **Go to the Anthropic API key** button opens Settings with the row in
  view and the cursor in its field; Start stays off until the key is saved. A key saved or replaced here is used by the very next call, in the app and in the
  `camerata` command line, with no restart. The `ANTHROPIC_API_KEY` environment variable is only a
  fallback when no key is saved here.
- **GitHub token**: for push, PR and Issues operations. Stored in the system keychain; shown masked.
- **Chat backend**: a CLI/API toggle for the project-less **chat assistant only**. API makes the
  chat call the Anthropic API with the operator's saved key (with no key it refuses rather than falling back
  to the CLI). It has no effect
  on any project's scan, alternative recommendations, rescans or governed dev loop: those always
  read that project's own Backend setting, described next. While a project is open the chat reads
  that project's Backend as well.
- **Chat context budget**: the most tokens the app adds to one chat question (§8). Type a whole
  number from 16,000 to 400,000 and **Save**, or leave it blank and **Save** to go back to the
  built-in default (60,000). Any other number shows an error toast naming the range and saves
  nothing. The line under the field reads "Now: N tokens. Built-in default: N." Messages: "Chat
  context budget saved.", "Could not save the chat context budget."
- **Chat router model**: the model that picks what to fetch for each chat question (§8). Type a
  model id and **Save**, or leave it blank and **Save** to go back to the built-in default. The
  line under the field reads "Now: MODEL. Built-in default: MODEL." Messages: "Chat router model
  saved.", "Could not save the chat router model."
- **Chat input limit**: the most tokens one chat question may send to the model (§8). Type a whole
  number and **Save**, or leave it blank and **Save** to go back to the built-in default (500,000).
  The line under the field reads "Now: N tokens per question. Built-in default: 500000." Messages:
  "Chat input limit set to N tokens per question.", "Could not update the chat input limit.", and for
  anything but a whole number above 0, "Type a whole number of tokens above 0, or leave it blank for
  the default."
- **Bombe animation**: a global ON/OFF toggle and a Play/Pause preview control. ON by default;
  turning it off stops the background animation entirely. The preview lets the operator watch the Bombe in motion
  (and pause it) without waiting for a real run to start.

#### The credential rows and the other cross-project controls (in screen order)

- **Credential rows** (Anthropic API Key, OpenRouter API Key, GitHub Token), all always shown. Each shows **Saved:
  <first four characters>...** or **Not set**, a password field ("Paste value here..." or "Enter new
  value to update"), **Save** and, when saved, **Remove** (hover: "Remove the saved value. A value
  saved here takes precedence over the environment variable."). The full value is write-only: only
  the first four characters show after saving. Messages: "Saved: <masked>", "Failed to save: <why>",
  "Removed", "Failed to remove: <why>".
- **OpenRouter Models** and **Anthropic Models**, each with a **Refresh models** button. The lists
  refresh on startup and right after a key is saved; the button pulls the latest on demand. Messages:
  "Add an OpenRouter API key to load its models.", "N OpenRouter models loaded.", "OpenRouter
  returned 0 models.", "Add an Anthropic API key above to load the live model list.", "N live
  Anthropic models loaded.", "Anthropic returned 0 models: double-check the key.", "Refresh failed:
  check the server connection." On any error the Anthropic picker falls back to the built-in Claude
  list, so it is never empty.
- **Chat backend** (CLI or API): §0. With API and no key: "The chat needs an Anthropic API key to run
  on the API backend. Until one is saved above, the chat will not run, it does not fall back to CLI."
- **Data safety** (OpenRouter only): two buttons, **SAFE MODE** and **TESTING MODE**. "Safe mode
  restricts every OpenRouter request to providers that neither train on nor retain your prompts. This
  is the only mode safe for client repositories." Turning safe mode off asks first ("This sends
  prompts to providers that may retain or train on them. Never use with client code.") with **Cancel**
  and **Turn off (testing mode)**. Testing mode resets to safe mode the next time the app starts, and
  while it is on a red banner reads "TESTING MODE", a dash on screen, then "data safety OFF. Prompts may be retained or trained
  on. Do not use with client repositories." A **Provider** picker appears under the chat's model select
  for an OpenRouter model and lists that model's providers with their data policy; unsafe ones are
  disabled in safe mode; "Provider data unavailable: using Auto." when the list cannot be read.
- **Chat assistant model**: the app-level model of the in-app assistant (a select; "Chat assistant
  model saved." / "Could not save the chat assistant model.").
- **Background Animation**: **Animate** ON or OFF and a **Preview** button (**Play Preview** / **Pause
  Preview**, disabled with "Enable animation first" while the animation is off). §16 and §17 above.

### Per-project model configuration

Model configuration is the other half of the Settings page, scoped to the open project.

#### Backend

The first control in this section is **Backend**, the per-project CLI/API choice described in
[§0](#0-credentials-the-only-setup). It governs every AI call this project makes: the scan, the
alternative recommendations, rescans and the governed dev loop. Switching it here takes effect
immediately for this project only; other projects, and the chat assistant, are unaffected.

#### Suggested profiles

A **suggested model level** (a profile) cascades an opinionated set of model choices across every
fleet band and helper step in one click. Four profiles are available:

| Profile | Intent |
|---|---|
| **Balanced** | The default: Opus, Sonnet and Haiku across the bands. Reliable and cache friendly. |
| **Max Efficiency** | Opus orchestrates, and free OpenRouter models fill the balanced and fast bands and the helper steps, with a paid fallback. It uses OpenRouter, so a client engagement refuses it (§0). |
| **Max Quality** | Opus and Sonnet throughout, with L3 AI code review on. Best for complex or high-stakes stories. |
| **Custom** | The operator has manually overridden one or more entries; the profile stays at Custom until the operator re-applies a preset. |

Applying a profile sets all entries at once. Any single entry remains overridable afterward.

#### Fleet model bands

The governed development fleet uses a three-band logic ladder:

| Band | Role | Who runs here |
|---|---|---|
| **Strongest** | Lead / orchestrator | Drives the whole run; handles complex, one-way-door decisions; re-handles escalations. |
| **Balanced** | Mid engineer | Subtasks delegated by the orchestrator (`delegate` tool). |
| **Fast** | Quick engineer | Well-scoped, low-risk subtasks. |

Each band has a **primary** model and an optional **fallback chain** (tried in order when the primary
is unavailable or rate-limited).

**Escalation routing:** when a child returns `INCOMPLETE:`, the orchestrator re-handles the work
itself (Strongest tier). There is no separate escalation tier.

#### Designer (vision) band

An optional, project-wide **Designer** band sits orthogonal to the logic ladder. It is a real fleet
agent the lead/orchestrator can hand visual / UI work to (reachable internally as a gated `"vision"`
delegate tier), and it intercepts visual work before the ladder applies:

- Only **vision-capable (multimodal)** models are listed in the Designer selector.
- The designer agent receives the existing in-code layout and styling as context, then produces an
  **HTML/Tailwind mockup** as an intermediate representation (IR).
- A logic-tier agent then translates that IR into Dioxus `rsx!` markup. The vision model never
  writes Rust directly.
- Routing is domain-first: any task classified as visual work goes to the Designer; the Strongest /
  Balanced / Fast ladder handles everything else.

**When the Designer is reachable (the gate).** The band is available to a run ONLY when both hold:
the project's **Designer toggle is ON** in Settings **and** a **vision-capable model is configured**
for it. The toggle controls availability, not just configuration: with the toggle off (or no vision
model set), the orchestrator simply cannot route to the Designer, and any attempt to hand off visual
work is declined the same way an unknown tier would be (no error, no half-configured run). When the
band does run, the Designer agent is governed exactly like every other agent in the fleet: its only
write path is the gate, it is jailed to the single shared worktree and it cannot delegate further.

> The **in-hierarchy designer agent** (above) is distinct from a planned, separate **designer
> module** (an interactive mockup tool for end users). They do not overlap.

#### Helper-agent models

Each one-shot helper step has its own model selector with an info icon explaining what the step
does and where it runs:

| Step | When it runs |
|---|---|
| Audit | The onboarding code audit scan |
| Calibration | The severity-calibration pass during the audit (stage 1 of the review) |
| Fix | Writes one concrete fix for each finding after calibration. Its first option is **Default**: Claude Haiku 5.5, or the calibration model when the `fix_on_haiku` efficiency measure is off |
| Story authoring | Drafting an issue from a blank UoW |
| Decomposition | Breaking a story into sub-tasks |
| Escalation | Translating escalation decisions into prose |
| Clarification | Generating structured clarification questions |

This list has no **Research chat** row: the in-app assistant's model is the project's **Chat model**
row on the settings of the review while the project is open, and the app-level **Chat
assistant model** in the cross-project section (above) otherwise. The group review, finder, rule
fit, duplicate check, clone judge and chat models are on the settings of the review (below).

Every step defaults to Sonnet 5.5 when a project is created, except calibration (Opus 5.5) and the fix
step (not set: Haiku 5.5 by default). A change to one project never touches another project's step models.
Each change saves the moment the operator picks it, and a toast says "<step> model saved." (or "Could
not save <step> model." when the save failed).

For steps where the operator also picks a model per run (the **Audit model** and **Calibration model**
selects on the scan screen), the operator's per-run choice wins over the project default for that run only.

**Where a model comes from.** A model comes from a command line flag (`--model`,
`--calibration-model`, `--group-review-model`, `--dup-check-model`, `--rule-fit-model`, `--fix-model`,
`--clone-judge-model` or `--finder-model`), else the project's settings in the app, else the built-in default, and from
nowhere else: no environment variable and no `.env` file picks a model, so a stray line in a local
file cannot change which model a run uses or what it costs. In the app there are no flags, so the
project's setting, else the built-in default, applies. The built-in defaults are Claude Sonnet 5.5 for the
scan, Claude Opus 5.5 for calibration (stage 1), Claude Opus 5.5 for the group reviewer (stage 2) and
for the agent finder, Claude Sonnet 5.5 for the possible-duplicate check and for the rule fit judge, Claude Haiku 5.5 for the fix
wording (unless the `fix_on_haiku` measure is off) and, for the duplicate-code judge (the clone judge),
the project's fast model band (Claude Haiku 5.5 unless the project's fast band says otherwise). A project saved before a model setting existed opens with these built-in defaults. A new project starts on Agent, and so does a project saved before the finder setting existed, which shows the note "This project was saved before the finder setting existed, so it now opens on the Agent finder." under the Finder row until a finder is picked. A client engagement saved before the backend setting existed opens on the API backend, the only backend a client engagement runs on; a backend the project saved is kept, so a client engagement saved on CLI is still refused before any file is read.
The settings of the review show every one of these rows (§3a, "The settings").

#### L3 AI code review

An opt-in, per-project agentic reviewer that runs in parallel with Layer-2 after each dev-run
iteration. Toggle it on here; select the model (defaults to the Balanced tier when left blank).
See §6a for the full description of what it does and when to use it.

#### Project controls in screen order

Under **This project**, in this order: **Backend** (CLI or API; "Backend set to X for this project."),
**Client engagement** (a checkbox; on means the Anthropic API and Claude models only, the hint reads
"On. Client work runs only on the Anthropic API with Claude models; the CLI backend and OpenRouter
models are refused before anything is read."; off reads "Not a client engagement: your own
development. Any backend and model may run, and so may the repository's own tooling."; with it on, a
second checkbox **Run client tooling** opts in to steps that build or run the repository's own code),
**Suggested model levels**, **Fleet model bands**, **Helper-agent models**,
**L3 AI code review**, **Stall thresholds**, **Limits** (next), **Commit / PR gate**, **Soft context**
(product brief, operating principles, work hierarchy, project memory).

#### Limits

Every number the console uses as a limit has a default and is set here, per project. Four buttons
sit under the **Limits** heading: **Run limits** (selected first), **Effort**, **Context per role**
and **Review table**. One panel shows at a time; the selected button has the accent underline.

**Run limits** lists one row per limit: its name, a number field, what the number counts, "Default:
N" and one sentence of help. A zero or anything that is not a whole number shows "Type a whole
number above 0." under the row and **Save limits** stays off until it is fixed; a number past the
limit's bounds shows "Type a whole number from 1 to N." The two budgets may be left blank, which
means no budget. The scheduled inspection spend limit may be left blank too, which means not set:
no schedule is saved and no scheduled inspection runs until it is.

| Limit | Default | In an export | What it bounds |
|---|---|---|---|
| Agents at once | 3 | Travels | The most governed runs that hold an agent at the same time. Counts runs. A run that starts helper agents counts once. #664 will count every agent. A start past it is refused with the reason ("Not started: 3 of 3 agents are already running..."), whether it comes from the Run button, the orchestrator chat, a routine or a resume. A run waiting on you does not count. |
| Compiling agents | 3 | Travels | The most agents that build or run tests at the same time. |
| Review rounds | 3 | Travels | The review rounds a piece of work gets before it comes to you. Not the **Loop guard**, the next row. |
| Loop guard | 1 | Travels | How often one run's automatic checks send its work back before it stops. Not Review rounds, which counts reviews. It is stored with the project, and this row is the one place to set it. |
| Messages per agent | 10 | Travels | The most messages one agent may send to other agents in a run. |
| Open questions | 1 | Travels | The most questions one agent may have waiting on you at once. |
| Agent turns | 40 | Travels | The most model turns one agent on the API takes before it stops and reports what it has. |
| CLI turns | 40 | Travels | The most turns one agent on the Claude CLI takes before the CLI stops it. |
| CLI time | 60 minutes | Travels | The longest one agent on the Claude CLI may run before it is stopped. |
| CLI daily tokens | 5,000,000 | Travels | The most tokens the Claude CLI may use on this project in one day. |
| Escalation steps | 2 | Travels | How many times work may move to a stronger model before it comes to you. |
| Engagement budget | not set | Stays | The most the whole engagement may spend on model calls. |
| Per-unit budget | not set | Stays | The most one development run may spend on model calls, in whole US dollars. A client engagement needs it set. It is the same setting as the development run spend limit. |
| Scheduled inspection spend limit | not set | Stays | The most one scheduled inspection may spend on model calls, in whole US dollars. It has no default on purpose: `camerata schedule set` refuses until it is set, and so will a scheduled run. |
| Container timeout | 120 minutes | Travels | The longest a cloud container may run one piece of work. |
| Work in progress | 5 | Travels | The most pieces of work started and not yet finished at once. |
| Usage line | 90 percent | Travels | The share of the week's usage after which no new piece starts. |
| Rename limit | 1000 files | Travels | The most removed and added files paired up to find renamed files when a re-inspection compares two commits. Past it the re-inspection refuses rather than read a moved file as removed: compare closer commits, or raise the limit. A high value can make a comparison take long: the search grows with the square of the files. |
| Importer files | 50 files | Travels | The most files that did not change a re-inspection also reads because they import a changed file, when **Also read files that import a changed file** is ticked. Past it the re-inspection refuses: raise the limit or untick the box. |
| Batch highlight budget per file | 5 seconds | Travels | How long a batch inspection may spend reading one file's code. A file that takes longer is listed as Not assessed in Coverage with this budget named, never skipped silently. The code viewer keeps its own quarter second. |

Agents at once, Loop guard, Agent turns, CLI turns, CLI time and Per-unit budget are read by the runs
Camerata starts today. **Batch highlight budget per file** is read when an inspection starts. The scheduled inspection spend limit is read when a schedule is saved
(`camerata schedule set`). The others are saved now and say "Takes effect when #N lands." under the
row: the console story that uses each one reads it when it lands.

**Save limits** saves the whole set and shows "Limits saved. They apply from the next run start." A
run that is going keeps the limits it started with; the next run start reads the change. If the
save fails the toast reads "Could not save limits." and what you typed stays. **Reset to defaults**
asks "Reset all limits on this project to their defaults?" with **Cancel** and **Reset**, and
says "The engagement and per-unit budgets are cleared. A client engagement starts no development
run until a per-unit budget is set again." A value the server refuses shows its sentence just
above **Save limits**, and what you typed stays. **Save limits** and **Reset to defaults** are off
while a save is going.

**Effort** holds the check box **Automatic effort** (on by default). Turn it off and one select
per model tier appears (Haiku, Sonnet, Opus, Fable; each defaults to high), offering the effort
levels that tier's model accepts; a tier whose model takes no effort setting says so instead.
Automatic effort and the per-tier efforts are saved now and say "Takes effect when #661 lands."
Below, **Inspection stage effort** lists each inspection stage with the effort it asks for: scan
passes high, fix writing low; alternatives, detail writing, calibration, group review and rule fit
medium. An inspection reads them when it starts: each stage's requests ask for its effort, and the
most a reply may write is sized from it. They never change on their own. The pre-flight estimate
prices each stage at its effort: a stage set above its default may think more on every call, so its
share of the estimate rises, and the **Pre-flight** panel names it ("stage efforts above their
default, priced: Calibration at high"). A stage set below its default keeps its default share. The
command line's `camerata inspect` has no project, so it prices every stage at its default.

**Context per role** and **Review table** are filled by their own stories; for now each says it is
not set here yet.

If the limits cannot be loaded the section reads "Could not load limits." with **Try again**. With
no project open it reads "Create or select a project to set limits." If a saved limit cannot be
read (edited by hand, or out of its bounds), the section shows the sentence naming it, for example
"The saved Agents at once setting is 0, which is outside 1 to 32. Nothing was started. Set it again
in Settings, This project, Limits.", and no run or inspection starts until the limits are saved
again. Camerata never falls back to a default on its own.

**Run limits in a project export** follow one rule for every row (the **In an export** column
above). The money rows stay on each machine: **Engagement budget**, **Per-unit budget** and
**Scheduled inspection spend limit** are never written into an export and never read from one. A
project an import creates starts with them not set; an import that overwrites a project keeps the
values that project already had. Every other row is project policy and travels with the export, as
the Loop guard always has. A travelling row the file does not carry starts at its default.

An import checks every travelling row against its bounds, like a save. A value outside them, or
one that is not a whole number, refuses the whole import with the field, the value and the range,
for example "The Agents at once in this import is 40, which is outside 1 to 32. Nothing was
imported. Fix the value in the file and import again." Nothing is created or overwritten, and the
value is never clamped. A file that names a limit this version of Camerata does not know is
refused the same way. The effort settings do not travel: an export does not write them, and an
older export that still carries them imports normally with them ignored. A project an import
creates starts with them at their defaults, and an overwrite keeps its own. When the file carried
effort settings the toast after the import says so in one line: "Effort settings were not brought
in: this machine's effort settings apply."

The toast after an import that creates a project lists the limits it brought in, each with its
value, for example "Imported. Limits brought in: Agents at once 2 runs, Loop guard 4 passes.
Resolve the repo paths in the Rules view." A row at its default is not listed; with none away from
its default the toast says "No limits brought in: every limit is at its default."

An import that overwrites a project replaces every travelling row, so a row the file does not
carry goes back to its default, even a cap you had tightened on this machine. The toast then names
every limit whose value changed, with the value it had before, after the number of rows changed,
for example "Imported. Limits changed (2): Agents at once 3 runs (was 1), Usage line 90 percent
(was 50). Resolve the repo paths in the Rules view." This toast stays on screen until you close it
with its **Dismiss** button (the **×** at its right; Tab to it and press Enter or Space from the
keyboard), so a long list does not close before you have read it. A screen reader announces each
new toast, this one included, once it has finished what it is saying. Every other toast still
closes on its own after ten seconds. With nothing changed it says "No limits changed." and closes on its own
like any other toast. Check the list before you start a run: a limit you tightened on purpose and
that now shows its default is one to set again in Settings.

An export made before this rule may still carry a budget; the toast then adds "Not imported, each
machine sets its own: Per-unit budget." (naming each one).

#### Commit / PR gate (the VCS gate)

The **Commit / PR gate** block ("VCS Gate, Process Rule Configuration") tunes four opt-in process
rules that gate commits, pull requests and branch names. Each rule's block appears **only when that
rule is selected on the Rules page** (otherwise: "No VCS-gate process rules are selected for this
project. Select any of PROCESS-COMMIT-DOC-1, PROCESS-CONVENTIONAL-COMMIT-1, PROCESS-BRANCH-NAMING-1,
PROCESS-ADO-LINK-1 on the Rules page to configure their parameters here.").

| Rule | Controls (defaults) |
|---|---|
| `PROCESS-COMMIT-DOC-1`, Substantive commit body | **Enabled** (on); **Minimum body characters** (20); **Require story-id reference** (on) with a **Prefix** (empty is a bare reference such as `#42`; "PROJ" with `-` gives `PROJ-42`) and a **Separator character** (`#`, e.g. AB#123, or `-`, e.g. PROJ-42). |
| `PROCESS-CONVENTIONAL-COMMIT-1`, Conventional commit shape | **Enabled** (on); **Allowed types** (comma-separated: feat, fix, chore, docs, refactor, test, perf, build, ci, style, revert). |
| `PROCESS-BRANCH-NAMING-1`, Branch naming (opt-in) | **Enabled** (off); **Allowed prefixes** (feature/, release/, hotfix/). |
| `PROCESS-ADO-LINK-1`, ADO ticket link (opt-in) | **Enabled** (off); **Ticket prefix** (AB). |

**PR coverage** has two checkboxes: **Apply body rule to PR description (PROCESS-COMMIT-DOC-1)** and
**Apply id rule to PR title (PROCESS-ADO-LINK-1 / story-id)**, both on by default. **Save settings**
saves ("VCS gate settings saved." or "Failed to save VCS gate settings."). **Auditable bypass**: type
a **Test commit subject (to see which rules would fire)** and a **Bypass reason (required and must be
non-empty)**, then **Test bypass**. The answer is "Action already passes the gate: no bypass needed.",
or "Bypass accepted. Record (for evidence trail):" with the record, or the reason it was refused.

### Soft context: product brief, operating principles, project memory

Below model configuration, the **Soft context** group holds the per-project context that helps the
agents exercise good judgment *inside* the rules. The rules are the hard constraints; this is the
softer "why / how / what we have learned" a well-briefed engineer carries. All three are woven into
every agent's grounding and **travel with the project export**, so they transfer to another user on
import.

- **Product brief**: free text describing what the product is, who it is for, the quality bar and
  the non-negotiables. The agents read it *above* the rules, so they grasp the why before the what. A
  scaffold prompts the sections to fill in.
- **Operating principles**: how a good engineer works on this project (conduct, not the code): prefer
  explicit over clever, confirm irreversible changes, report honestly, escalate when blocked and so
  on. New projects are seeded with a default set the operator can toggle off or extend with the operator's own; only the
  *enabled* ones reach the agents.
- **Project memory**: the accumulating, **human-curated** learnings (decisions, patterns, gotchas,
  constraints) that carry across runs, so the next agent does not rediscover what the last one learned.
  **Agents propose, the operator curates:** after a run, the agent's proposed learnings appear here as
  **Proposed** (with a "N to review" badge); the operator uses **Approve**, **Archive** or **Delete** on them, or adds entries of the operator's own.
  Only **Approved** entries (the most recent, capped) feed the agents' grounding.

See `docs/PROJECT_CONTEXT_LAYERS.md` for the design.

### Work hierarchy (define the operator's work-item types)

Also in the Soft-context group is the **Work hierarchy** builder: define, per project, the work-item
types the team uses and which types may nest under which. It is Camerata's own, portable, per-project
answer to a fixed type system: freetext types (so custom ones slot in), and it encodes the parent-child
RELATIONSHIP rules that a flat label cannot.

- A **palette** of built-in types (Initiative, Epic, Feature, Story, Defect, Task, Bug), each with a
  hover explaining the term, plus an input to add **custom** types of the operator's own.
- **Drag a type onto another type's "children" zone** to allow that nesting. A parent may allow several
  child types (a Feature can parent a Story and a Defect), and a child type may sit under several
  parents. Cycles are prevented, so the graph stays a sane tree.
- Mark which types may be a **design root** (the top of a work tree), then **Save** to persist the whole
  graph. It travels with the project export.

New projects start seeded with the common ladder (Initiative, then Epic, then Feature, then Story or
Defect; Story then Task or Bug); edit it freely. This is the schema the Design Canvas draws on: the AI proposes child nodes only at the types the
hierarchy allows, and the tree publishes to GitHub as linked issues (§6b).

---

## 18. Routines (scheduled governed runs)

A **routine** is a governed run on a schedule: give it a name, a schedule, an operational prompt and a
permission scope, and Camerata fires it for the operator. Routines live under the **Routines** nav item. The
scheduler runs *inside the app*, so routines fire while Camerata is open (not as a background OS
service).

### Creating a routine

Open **Routines** and either start from a **template** or fill the form fresh.

- **Templates**: two presets to start from: **Bug Triage Dashboard** (daily 09:00, read-only) and
  **Security Scan & Patch** (daily 04:00, write-gated). "Use this template" prefills the form; the operator
  still write the intent and press Save.
- **Name**: what the operator will recognize it by.
- **Permissions (scope)**: the cap on what an unattended run may do:
  - **Read-only**: analyze and report; write nothing.
  - **Write (gated)**: edit on a working branch, every write through the governance gate, no push.
  - **Write and open PR**: the above, plus push and open a PR. Nothing auto-merges.
- **Project**: assign it to a project (for grouping, and so it travels with that project's export) or
  leave it **Global**. Either way the scheduler fires it; the assignment is about organization, not
  execution.
- **Model**: the model the routine uses, from the model catalog.
- **Schedule**: a structured picker: **One-off** (a single date and time), **Daily**, **Weekly** (pick
  the weekdays), or **Monthly** (pick the day of month), each with a time. A live preview shows the
  resulting schedule. Anything left unscheduled is **manual**: it never auto-fires, and the operator runs it by
  hand.
- **Intent**: describe, in plain words, WHAT the operator wants the routine to do. This is never run verbatim.
- **Draft operational prompt**: press it and the lead-engineer AI authors a concrete **operational
  prompt** from the operator's intent plus scope (falling back to a deterministic scaffold if the model is
  unavailable). The prompt is editable; it is what a run would actually execute.

Press **Add routine** to save. A locally-created routine is **provisioned** and ready.

### The dashboard

The Routines view shows a status strip the operator can click to filter: **total, enabled, running, blocked,
due <24h**. Rows are grouped by project (Global last), each showing its schedule, next fire, and
last run. Per routine:

- **Start / Stop**: arm or disarm auto-firing (the `enabled` state). Provisioning never auto-starts a
  routine; the operator presses Start.
- **Run now**: fire it immediately (a manual run).
- **Set up**: appears on an **imported** routine, which arrives un-provisioned (so a Start cannot
  silently do nothing on a machine where the routine does not really exist). Press it to provision,
  then Start.
- **Run history**: the recent runs (capped at 20), each with its gate summary.

### Blocked runs and review

When a run's governance gate denies something, the routine lands in **Blocked (needs review)** and
raises a human-review escalation (at most one open per routine). Its row expands into a review panel
where the operator can **chat with the lead engineer** about what was denied (chatting never unblocks) and then
**Authorize & unblock**. This is the same review flow as the interactive escalations in section 6.

### What a fire does today (current behavior)

Be aware of the current execution model so nothing surprises the operator: a scheduled or manual fire exercises
the **governance gate against a fixed set of representative calls** to demonstrate deny and allow
enforcement, rather than running the operator's operational prompt as a live multi-agent build. The gate verdicts
are real and the blocked-run review flow is real, but the routine's authored prompt, scope and model
are not yet driving a live build at fire time (so a fire currently returns the same representative
summary). Live prompt execution is planned; the scheduling, prompt authoring, dashboard, run history
and review surfaces are what is shipped today.

### Portability

Routines assigned to a project travel with that project's **export**. On import they arrive
**un-provisioned and stopped**, so nothing fires on the new machine until the operator presses **Set up** and then
**Start**.

---

## 19. Keyboard shortcut reference

Rules that hold everywhere:

- **Keys fire only while the region they belong to has the keyboard** (the tree, the queue, the detail
  pane, a card). Each region shows an indicator: "Keys: ..." when armed, "Keys are off. Click the tree
  (or Tab into it) to arm them." when not, and "Keys are off while you type. Enter commits, Esc
  cancels." while a reason field is open. The indicator keeps one height whatever it says, so nothing
  below it or beside it moves when you press a button and the region loses the keyboard.
- **While any text field has the keyboard, every key is text.** A letter typed in a reason box is
  never read as a decision.
- **Keys that hold Ctrl, Alt or Cmd are left alone** (so Cmd-C copies), except the ones listed with
  those modifiers below.
- Decisions made with a key apply at once with a **five-second Undo** (Confirm and Tech debt), or ask
  for a reason first (Ignore and False positive).

| Where | Key | What it does |
|---|---|---|
| Results screen | `1` to `6` | Press a button over the table: Queue, Conventions, No convention, Not assessed, Rule options, Patterns across services (not while typing) |
| Results screen | `1` | Also puts the keyboard in the table, so the arrow keys work at once |
| Results screen | `S` | Open the settings from the table |
| Results screen | `Ctrl+K` / `Cmd+K` | Open (or close) the command palette: decide the row in hand, Undo, next and previous, code viewer, stacked view, Rule Hub, timer, walkthrough and the page's buttons |
| Command palette | `Up` `Down`, `Enter`, `Esc` | Move, run the highlighted line, close and give the keyboard back |
| Command palette | `Tab` `Shift+Tab` | Stay inside the palette |
| Code viewer | see the table in §3 | `C T I F`, `]` `[`, `}` `{`, `.`, `G`, `/`, `S`, `Y`, `Space`, `H`, `Backspace` / `Alt+Left`, `PgUp` `PgDn` `Home` `End`, `?`, `Esc` |
| Stacked view | see the table in §3 | `J` `K`, `Space`, `C` `T` `F` `I`, `Enter`, `>` `<`, `Esc` |
| Table | `Down` `Up` | Move the cursor |
| Table | `Right` / `Left` | Open or step into a node / close or go up one level |
| Table | `Shift+Left` | Close everything |
| Table | `Enter` | On a node: open it and step into its sites |
| Table, node | `C` `I` `F` `T` | Batch decision: shows the plan first. `C` offers a note, the others need a reason. Rows you already decided yourself keep their own decision ("N rows kept their own decision") |
| Table, node | `E` then a letter | `S` one severity for its rows, `E` its summary (both need a reason). `Esc` or any other letter does nothing |
| Table, outlier row | `Space` | Tick or untick the outlier for the next batch. A major or unsure outlier is always left out, and a ticked one stays out |
| Table, after a group decision | (button) | **Apply to them too** applies the decision to the rows that kept their own decision, after a list that names the critical, high and unsure ones; **Keep their own** dismisses the offer |
| Table, place | `C` `T` / `I` `F` | Apply at once with Undo / ask for a reason |
| Table, place | `O` / `B` | Code viewer / stacked view (`B` also opens the stack on a node) |
| Table, place | `E` then a letter | Edit a field: `H` headline, `D` detail, `X` fix, `T` fix type, `S` severity, `R` rule, `K` kind, `G` category, `U` rule group, `B` why it matters to the business (this place). `Esc` cancels ("Edit which field? ... Esc cancels") |
| Table, place | `D` | Depends on a check: open the form, filled in (after `E` the letter is the Detail's) |
| Table, place | `M` | Merge into another site |
| Table, place | `A` | Add a finding the engine missed |
| Table, place | `U` | Move to a rule group |
| Engine Check card | `Y` / `N` | Yes (the engine got it right) / No |
| Engine Check card | `Up` `Down` | Previous or next card |
| Engine Check card | `M` | Merge |
| Engine Check card | `G` | Go to the row's node |
| Engine Check, "What was wrong?" | `1` to `8` | Pick what was wrong |
| Engine Check, "What was wrong?" | `Up` `Down` then `Enter` | Pick by cursor |
| Engine Check, correction form | `Enter` / `Esc` | Commit the correction / leave it uncorrected |
| Settings, a number field | `Enter` / `Esc` | Apply or save / put the field back to what is saved |
| Any reason prompt | `Enter` / `Esc` | Commit / cancel (a blank reason is refused) |
| In-app assistant | `Enter` / `Shift+Enter` | Send / new line |
| Guided inspection | `Esc` | Exit the walkthrough (not while typing or while a dialog is open) |
| Any text field (macOS) | `Cmd+C` `Cmd+X` `Cmd+V` `Cmd+A` `Cmd+Z` | Copy, cut, paste, select all, undo (the Edit menu; paste goes through a clipboard bridge) |

The **Help** menu has one item, **Start walkthrough** (also in the command palette). The app menu
has the standard About, Hide, Quit, Window and Edit entries.

---

## 20. Glossary of on-screen terms

The words below are the ones the screens use. The client package uses the same words; its own
glossary (`docs/CLIENT_PACKAGE.md`) defines the package columns. How the grouping words fit together
(row, place, problem, rule group, Fix, Task, rule and area), with the code word behind each, a worked
example and a diagram, is in the [key to the grouping words](GROUPING_KEY.md).

**The things the inspection finds**

- **Problem**: what was found at a place. A problem lists every rule it breaks. The finder's own unit is
  a **finder problem**: one thing wrong, with every place it was seen. Each of those places becomes a
  row, so one finder problem can become several problems that share one rule group.
- **Row** (the review screens say **site**, and in some messages **place**; the workbook calls it a source
  row): one rule broken at one place in one file. It is the smallest thing the inspection tracks, and
  nothing deletes one. Every decision is stored on a row. Its id is the site key, which the workbook
  prints as **Row id**. On All source rows the **Row role** says whether a line is a row of its own
  (**Primary**) or a line behind one, such as a collapsed source, which carries that row's Row id.
- **Place**: one file and line, or one whole file. Every row at that exact spot belongs to the place, so a
  place holds one or more rows, from different rules. One row heads the place and is the **Problem**;
  the others show on it as **Also matches**.
- **Collapsed source**: a row folded into another because the two were the same finding from two
  sources, for example a tool and the model at the same spot. The surviving row keeps a note of each.
- **Rule**: one thing the inspection looks for, with an id such as `SEC-NO-RAW-SQL-CONCAT-1`.
- **Proposed rules**: the rules picked for a repository at onboarding, from the library.
- **Rule candidate**: a name the finder made up for a problem (an `AI-` id) that no library rule fits.
  It may become a library rule later; that is the owner's decision. Listed for the operator by
  `camerata run rule-candidates`, never in a client package. Not the same as a proposed rule.
- **Rule fit**: the step that moves a finding the finder named itself under a library rule when that
  rule's full text covers it, and leaves it as found when none does.
- **Area**: the part of the system a rule belongs to, one of nine: Security, Sign-in and permissions,
  Database, API and server, Architecture, AI, Interface, Tests, Build and delivery. **Other** holds what
  none of them fits.
  The top level of the tree.
- **Cause**: why the places of one group belong together.
- **Fix**: one cause and one change that clears a whole set of problems in one repository. A Fix is
  made of one or more rule groups; a cause found in several repositories is one Fix for each.
- **Rule group** (also **group**; the code says `Subgroup` and `sub:` ids): the rows of one rule
  that share one cause. It sits under exactly one rule, and every row is in exactly one rule group.
  The group reviewer creates them; the operator can move a place to another rule group (key `U`). A
  rule and its rows together are a **rule** (the code says rule node), never a rule group.
- **Patterns across services**: a table with one line for each rule and one column for each repo, for a
  project of several repos. Each cell, a **Pattern**, says how that repo follows that rule: violated in
  some places, clean, no single way, not applicable, not fully checked or not reviewed. It groups nothing, has no severity and is in no
  count. It is not the group reviewer, which is the model step that makes rule groups.
- **Kind**: what a row says. **Defect** (an objective fault), **Deviation** (a place that departs from
  the standard used for its rule: what the codebase mostly does, your own ruling, the rule's default or
  an earlier choice of the project; it caps at medium by default), **Convention observed** (what the
  codebase does; the row says when some places do it another way), **No convention** (no single
  standard is set: the codebase is split or you left the rule to the client; one row per rule), **Not assessed** (the rule was armed but could not be evaluated;
  an honesty row), and **Unspecified** (a row that reached the screen with no kind: a gap in Camerata,
  shown in the Queue with an alarm chip). What to do about each: [Every word of the table](#every-word-of-the-table).
- **Severity**: Critical, High, Medium or Low (Info for an observation that is not a defect).
- **Severity bounds**: the floor and ceiling a rule declares. The severity line says which one moved a
  row (§3a).
- **Confidence**: how sure the review is that the problem is real. The table has no column for it: you
  see it when you point at **Stage 1**. The values are in [Every word of the table](#every-word-of-the-table).
- **Authority**: who produced a row and how much it counts. **Rule · enforced** (deterministic floor),
  **Preview · not enforced until wired** (a linter run at scan time), **AI · advisory** (model-found).
- **Enforcement**: **Enforced**, **Preview**, **Baseline debt**, **Waived**, **Self-referential**.
  The line above the results counts them: **enforced (new)**, **preview (not enforced yet)** when there
  is any and **suppressed (debt/waived)**, which counts only baseline debt, waivers and self-references.
  **Findings** is the number of rows in the table. The rows the review has that the inspection did not
  report (your own findings, rows a ruling set apart) are named as **added in the review**.
- **Self-referential**: a row on Camerata's own rule text in a governance file; suppressed and not
  counted.

**Review and decisions**

- **Unresolved**, **Confirmed**, **Ignored**, **Tech debt** and **False positive**: the five triage
  tables. **Confirmed**: it is real and it ships in the report. **Ignored**: accepted, with a reason
  (an Ignored row shows "Needs client confirmation" until the client acknowledges it, then "Accepted
  risk"). **Tech debt**: filed as a GitHub issue, resolve later or resolve now. **False positive**: the
  tool was wrong; left out of the problem lists, kept with the reason on the Ruled out sheet, never baselined, reason required. **Merged**: folded into
  another row (it stays in the tree). **Put back**: a row the engine threw out that the operator put
  back into review.
- **Ruled out** (the workbook's word): looked at and not a problem. The Ruled out sheet holds what a
  reviewer marked False positive and what the engine threw out, each with its reason.
- **Needs a decision** (also **Needs review**): a reviewer must rule on the row before the client acts.
- **Held**: the release gate refuses the row until it is decided (§3a lists the reasons). A decision on a Fix or a rule group covers the rows held only for being major (critical or high) or unsure; every other hold needs its own decision. The export panel lists held rows under **Held work by Fix**, one tree by Area, Fix, Rule group and place.
- **Thrown out** (**Thrown out by the engine**): the engine dropped the row; it is in no package.
- **Stage 1** (calibration): the per-place review, called the first AI reviewer in the hover texts.
  **Stage 2** (group review): the group reviewer, called the second AI reviewer there. Every word of the
  two columns: [Every word of the table](#every-word-of-the-table).
- **Disagreement**: stage 2 disagreeing with stage 1; stored beside stage 1's answer.
- **Escalation** (**escalated**, **ESC**): a place the group reviewer picked for a person to read, or
  the engine did by itself (its quoted code was not found, or its severity was raised after the review).
  Each reason: [Every word of the table](#every-word-of-the-table).
- **Escalation queue**, **the line**, **budget**: the queue holds the escalated places in rank order;
  the line is where the budget ends; the budget is the larger of the floor and the rate times the
  counted lines per 1,000.
- **Over budget** (**over**): escalated past the budget for a reason that may exceed it.
- **Candidate** (**below the line**): wanted by the group reviewer or the engine but not reached by the budget.
- **Needed me**: the reviewer's note on whether an escalated row needed a person.
- **Outlier**: a place that does not share its group's cause (reason from a closed list). A group decision leaves it out unless you tick it, and a major or unsure outlier is always left out. Each reason: [Every word of the table](#every-word-of-the-table).
- **Kept their own decision** ("N rows kept their own decision"): rows you decided on the row itself, whatever their severity, with a decision record of their own. A group or Fix decision never changes them. The tree and the bar after a decision say how many, and **Apply to them too** is the one action that applies the group decision to them; each row's earlier decision stays in the record. A row decided only by a severity edit has no record to replace, so it is left as it is and no apply is offered for it. When the severity was set on this same group, the decision covers the row and the severity stays.
- **New since decision**: a member the group decision did not cover.
- **Stale**: a decision or edit that no longer applies because the code under it changed.
- **Carried by** / **Also matches**: a rule that fires at a place where another row already stands;
  the other row carries it.
- **Promoted row**: after the row heading a place is ruled out by name, the next open rule at the
  place, which now heads it and carries the rest. **Ruling on the whole place**: a False positive or
  Ignored that says nothing is wrong at the place for any rule; never over a rule rated High or
  Critical, and never at a place whose heading row is so rated.
- **Flag** (on a group or a row): a check found something odd in a text, for example a summary that does
  not name a place that differs. Each flag and what to do: [Every word of the table](#every-word-of-the-table).
- **Possible false positive** and **Possible duplicate**: the two review-aid flags (§3a).
- **Engine Check**: the internal quality control sample. **Second look**: its check on rows the
  operator ruled out while they were flagged. **Verdict**: one Yes or No.
- **Review level**: personally reviewed, reviewed with others like it or engine verified. The workbook
  prints the first two as **Reviewed in person** and **Reviewed with others like it**. A critical or
  unsure row decided with its Fix reads **Reviewed with others like it**, and the PDF says it was shown
  and decided on its own or together with the others of its fix. The wire value of the second is
  still `reviewed_as_pattern:<node>`; it is not a **Pattern** (below).
- **Review timer**: the internal clock in the progress strip over the table (§3).
- **Order**: how the table lays out its rows (Area first, Flat or Critical first).
- **Stack** (the stacked view): every row of a rule group as cards with
  code, to decide together.
- **Code viewer**: the file as it was at the inspected commit.
- **Rule Hub**: everything an inspection knows about one rule, in one repository. The rule id at the
  head of the pane beside the table opens it, and so do `H` in the code viewer and the palette. A
  rule the inspection recorded nothing under (its row was moved to it) says so instead.
- **Conventions** panel: conventions the audit derived from the code. **Adopt** writes one into that
  repository's `AGENTS.md`. **Recommend** does the same for a rule where the codebase is split.

**The run**

- **Finder** (**agent** or **engine**), **piece**, **review room**, **checklist**, **joints**, **lead**,
  **coverage**, **tool trace**, **repair turn**: §3b.
- **Pre-flight estimate**: the cost estimate before a run. **Spend limit**: the cap on a run.
  **Approved amount**: the spend limit, as the cost panel names it. **Projected**: the cost panel's
  forecast. **Approve and continue**: resume a paused run at the advised limit.
- **Part** (also **pass**, **piece**): one unit of work the run saves. A **failed part** failed after
  its retries; a part that **did not run** was never tried.
- **Incomplete**: some part failed or did not run. **INTERNAL INCOMPLETE**: the marking on an export
  of an incomplete run; it is not for a client.
- **Run what remains**: resume a saved run, sending only what is not stored.
- **Client engagement**: a project mode that allows only the Anthropic API and Anthropic models and
  never runs the client's own code unless the operator opts in.
- **Package**: the client export (PDF, Excel workbook, `json/inspection.json`, CSV, tickets, manifest, README).
- **Release gate**: the check that refuses a package with a held row, a secret, a mismatch or an
  incomplete run.
- **Tailored fix** and **Standard fix**: the two labels on every fix (§11a).

---

## 21. How do I... (task index)

| I want to... | Do this |
|---|---|
| Add credentials | Settings, cross-project section: Anthropic API key, GitHub token (§0). |
| Create a project | Projects home, "Create a project", name, **Create & open** (§1). |
| Move a project to another machine | **Export** on its card, **Import project (JSON)...** on the other (§1). |
| Start over on a repo | **Reset onboarding** on the project card; it asks **Confirm reset** (§3). |
| Run a first guided inspection | The **Guided inspection** switch on the Inspection tab, or Help > **Start walkthrough** (§2a). |
| Run scheduled inspections with the app closed (Mac) | Inspection > **Schedule health** > **Install scheduler entry** (§3e). |
| Onboard a repo | Inspection > browse to the folder > pick rules > audit (§3). |
| Choose the agent finder | Review > Settings > **Finder** (§3b). |
| Run Opus 5.5 as finder and group reviewer | §3b, "How to run a project with Opus 5.5". |
| Change a stage's model | Review > Settings > **Stage models** (§3b), or Settings > **Helper-agent models** (§17). |
| Stop an inspection | **■ Stop inspection** (§3c). |
| Limit what a scan can spend | **Spend limit (USD)** on the scan screen, or `--max-cost-usd` (§3c). |
| Keep going after a cost pause | **Approve and continue**, then **Confirm and resume** (§3c). |
| Finish a scan that failed or was interrupted | **Run what remains** (§3c, §11a). |
| Do a free pass first | Untick **AI architectural review** (§3c). |
| Decide the findings | **Queue** over the one table of the results (§3a). An inspection opens there. |
| Review an inspection run with `camerata inspect` | Close the app, run `camerata run import --run <ID>`, open the app (§3d). |
| Decide a whole group at once | Tree > the node > **Confirm all** / **Ignore all** / **False positive all** / **Tech debt all** (§3a). |
| Decide one row from the keyboard | `C`, `I`, `T`, `F` on the row (§19). |
| Undo a decision | **Undo** in the bar (five seconds). After that, decide the row again, or press **Move to Unresolved** in its detail (§3a). |
| Rule out a row the engine flagged | **False positive** or **Ignore**, with a reason (§3a). |
| Edit a row's wording, severity or group | `E` then a letter, or the pencil buttons (§3a). |
| Merge duplicate rows | **merge into** or `M` (§3a). |
| Add a finding the engine missed | **Add finding** or `A` (§3a). |
| Edit the group summary or the two "why" texts | **Edit** at the node (§3a). |
| See why a severity changed | The severity line in the detail pane (§3a). |
| Read the code of a finding | **Code** or `O` (§3). |
| Review many rows of one rule together | **Stack** or `B` (§3). |
| Change the escalation budget | The gear > Escalation formula, or **Change** in the line over the **Escalated** filter (§3a). |
| Turn the Engine Check off or on | Review > Settings > **Sample size per run** (0 is off) (§3a). |
| Answer an Engine Check card | **Yes (Y)** or **No (N)**, then pick what was wrong (§3a). |
| Release a held row | In the export panel open **Held work by Fix**, open its Area and Fix, then **Go to row** and decide the row, or **Open Fix** and decide its rule groups (§3a). |
| Apply a group decision to rows I decided myself | After the decision, press **Apply to them too** in the bar or on the node head (§3a). Without it they keep their own decision. |
| Export the package | Set the **Client name**, resolve held rows, fill **Project title** and **Prepared by** (the name in the PDF's closing block; the app has no signing step), then **Export product (ZIP: PDF + Excel + JSON)** (§11a). |
| Export a package from a terminal | `camerata inspect --export` (§11a). |
| Check a package | `camerata release-gate <zip>` (§11a). |
| Resolve a repo path | Rules view, repo paths (§5). |
| Delete a client's source code and get it back | §5a. |
| Run governed development on a story | Governed Development (§6). |
| Schedule a routine | Routines (§18). |
| Ask the assistant a question | The chat bubble (§8). |
| Read these docs in the app | Docs > **User Guide** or **Technical**. |

---

## 22. Troubleshooting: what a message means and what to do

Each entry is a message or symptom the app can show, with its meaning and the next step.

### Starting a scan

| Message or symptom | What it means | What to do |
|---|---|---|
| "Scan not run" or "Scan blocked", with "Add an Anthropic API key in Settings, or enable "Allow Claude CLI (personal subscription)" for this project, to run this scan." | The scan could not start; the usual cause is an API backend with no key saved. | Add the Anthropic API key in Settings. The "Allow Claude CLI" checkbox the message names no longer exists: the choice is now the project's **Backend** (CLI or API) in Settings, and CLI is for the operator's own development with **Client engagement** off. Camerata never falls back to the CLI silently. |
| "AI review did not run" (with a reason) | The AI part was asked for and blocked (no key, or the project is API only). The deterministic floor still ran. A run set to **Deterministic checks only** never shows this: it asks for no AI review, ends complete and exports. | Fix the reason (usually add the key), re-run the audit. |
| "AI review failed" | The AI pass hit a hard failure (a bad model id, an API or login error). | Check the model id and the key or CLI setup, then re-run. |
| "Scan failed: The background scan stopped before it could finish..." | The background job died. | Check the backend setup, then retry the scan. |
| "This is a client engagement, so it runs only on the Anthropic API under Anthropic's commercial terms. The `cli` backend ... is refused for client work. Nothing was read and no model was called." | A client engagement with the CLI backend. | Set the project's Backend to API with a key, or (own development only) turn **Client engagement** off. |
| "This is a client engagement, so every model must be an Anthropic API model (an id starting with `claude-`)... group review is set to `x`..." | One of the models the run would call is not an Anthropic model. The message names each one. | Pick a Claude model for the stage named (§3b). |
| "The spend limit cannot be enforced: `x` has no price in the model registry... Nothing was run." | A spend limit is set and a model has no known price. | Choose a priced model or remove the limit. |
| "The spend limit "x" is not a positive dollar amount. Enter a number such as 25, or clear the field for no limit." | The Spend limit field holds a typo. | Fix or clear it. A typo never means "no limit". |
| "This client inspection did not start: it needs a spend limit..." | A client inspection was started with a blank or zero spend limit (§3c step 4). | Enter a spend limit; the pre-flight suggests one. |
| "This inspection did not start. The pre-flight says a real run would refuse to go on: the spend limit is under the projection..." | The spend limit is below what the pre-flight projects (§3c step 3a). | Raise the limit to at least the amount named, then start again. |
| Refused before the first model call on the CLI backend, naming a version and "update Claude Code, or set `CAMERATA_CLAUDE_PROGRAM`" | The `claude` program is too old for a model the run calls (`claude-fable-5-2` needs 2.1.290 or newer), or its version could not be read. | Update Claude Code, or point `CAMERATA_CLAUDE_PROGRAM` at a newer binary (an absolute path). |
| "--finder agent cannot be combined with --consensus" | The two options contradict (command line). | Drop `--consensus`. |
| "--finder agent needs a full inspection ... Pass --full" | An earlier inspection of the same code exists (command line). | Add `--full`. |
| "--finder-force-pieces is for internal runs only" or "...needs --finder agent" | Misused internal flag. | Add `--internal` and `--finder agent`, or drop it. |
| "CAMERATA_TEST_CLOCK is set, so this run would be dated by a test clock..." | A test's fixed clock is set in the environment, and a client inspection is never dated by it. | Unset `CAMERATA_TEST_CLOCK`, or add `--internal`. |
| "...was saved before Camerata recorded when an inspection started... cannot be dated" | A run saved by an older Camerata has no inspection date, and neither its saved report nor its record gives one. | Start the inspection again. |
| "Select at least one rule (tick its checkbox) to audit against." | No rule is ticked. | Tick a rule. |
| "Source for <repo> was deleted. Re-fetch source from the Workspace tab to rescan." | The client's source was deleted from this machine (§5a). | Re-fetch it, then rescan. |
| "Paused" (a dash on screen) "link this project's repo before you can run it." or "...N repos still need a local clone before this project can run." | A repo has no local folder. | Use **Link repo** or clone it (§5). |
| "Can't reach the engine" | The local server is not answering on its port. | Keep the app open and follow the line at the bottom of the window. The app starts a server that crashed by itself; otherwise press **Start again** there. |
| "Proposing rules could not start: no model key is set..." / "The model refused the request..." / "...the service could not be reached..." / "...took too long and was stopped..." / "No repository could be read..." (a red notice under **Propose rules**) | Propose rules failed for the cause the sentence names (§3). Nothing you chose was changed. | Do what the sentence says (add a key in Settings, check the connection, check the repository folder), then press **Retry**. A failure marked "does not recognise" shows what Camerata saw; send that to support if Retry fails again. |
| "These rules come from the repositories that could be read. Not read: ..." (an amber note under **Propose rules**) | Some of the repositories you asked for could not be read; the rules shown are for the others. | Fix the folder of each repository the note names, then press **Propose rules** again. |
| An amber pulsing "rate-limiting" badge on the usage meter | The provider is throttling; the request retries. | Wait; it clears when a request succeeds. |

### During and after a run

| Message or symptom | What it means | What to do |
|---|---|---|
| "No progress for 2m ...: the inspection may be stalled" | No progress for about two minutes. Informational. | Wait, or press **■ Stop inspection**. |
| "Semgrep is still reading large files. ..." | No progress for two minutes while Semgrep runs. It shows its results at the end. | Wait. |
| "Paused before going over the approved amount..." | The cost projection passed the spend limit (§3c). | **Approve and continue** then **Confirm and resume**; or **Stop here**. |
| "Incomplete: N pass(es) or stage(s) did not run" | A part failed or the spend limit stopped it. | Read the list, then **Run what remains**. Do not give a client the result. |
| "Cannot resume now: <why>" | The saved run no longer fits (the repo moved; a file changed; the models or rules differ; **another version of Camerata** made it; another process works on it), or the spend limit cannot count what it already spent (a stored reply recorded no cost and its model has no list price). **Start: run only these parts** stays on screen but is switched off; hovering over it or focusing it gives the same reason, and pressing it sends nothing. | Read the reason. For a different version, open the build the reason names, or use **Start again on this build** (§3c) to start a new run. When the spend limit cannot count the run, start the inspection again from the Inspection setup to run it under a limit. |
| "This scan was not saved, so it cannot be resumed. Run it again." | The run was never saved. | Run it again. |
| "This inspection was interrupted" / "did not finish" | The app closed or the run ended with parts left. | **Run what remains**; it is offered after a restart too, above the restored rules (§3c, 6a). |
| "Proposing rules could not be completed ..." after **Run what remains** | The rules the results are drawn over could not be proposed again; the inspection keeps running. | Press **Retry** in the red notice. |
| Exit code 4 / 6 / 130 / 143 / 129 / 3 (command line) | Spend limit / incomplete, resume it (a failed part or the AI service unreachable; the reason is in `run.json`) / stopped by the operator with Ctrl+C / stopped with SIGTERM / stopped by SIGHUP (the terminal was closed) / release gate refused (§11a). | See the table in §11a. |
| "N rules are listed on more than one tab" on a result | Camerata gave the results of one rule two kinds, which it should not do. Every result is still counted once, on the tab that lists it; only a count of rules added up over the tabs would count such a rule more than once. | Read what each tab says about the rule together, and report it (a fault of Camerata): **Copy for a report** copies the rules with their tabs, and no repository. |
| "N unspecified" chip on the Queue tab | Rows reached the screen with no kind. | Report it (a gap in Camerata); the rows are in the Queue, never silently a defect. |

### On the review screen

| Message or symptom | What it means | What to do |
|---|---|---|
| "No inspection to review. Run a scan or open a saved inspection." | There is nothing to review yet. | Run a scan. |
| "This project has no completed inspection to review. Run an audit first." | The server refused the review read: the project has no completed inspection. | Run an audit first. |
| "Loading the review" that does not end, or a red banner with **Retry** | The read failed or is slow. | Press **Retry**. |
| "Your last decisions are not stored yet: the Camerata server does not answer..." | A decision was made after the server stopped answering. Camerata holds it and sends it again every few seconds, also while you are on another screen. The row says "not stored yet" until then. | Keep the app open until the line leaves. |
| "It is not known whether the decision was stored..." | The server did not answer a decision on a group. | Wait until the table is read again, look at the group and press **Commit** again if it is not decided. |
| "The stored decisions could not be read just now..." | You pressed an export and the server did not answer when Camerata read your decisions. Nothing was exported. | Export again in a moment. |
| "How severe a row is changed since you opened it: ..." | You decided a row, or a group with a row, that became high or critical after you looked. Nothing was changed. | Look at the row as it is now and decide again. |
| "A decision is still being saved. Nothing was exported..." | You pressed an export while a decision of yours was on its way to the server. | Look in the Queue that the decision is there, then export again. |
| "not stored" on a row, with "The server refused it" beside the table | The server took no decision on this row, for the reason it gives. It is in no export. | Solve the reason, then decide the row again. |
| "Your decision Ignored on 12 rows was not stored: ... Take it back here to decide the rows again." | The server took no decision on this group, for the reason it gives, for example because the group is not in the latest inspection. An export waits for it. | Press the button on the line, then decide the rows again. |
| "This decision was taken back before, so it was not recorded again." | The same decision arrived a second time, after it was taken back. | Decide again if you want it. |
| "The undo was refused: ... The earlier decision still stands, also in an export." | The server did not take your decision back, for the reason it gives. | Solve the reason, then use **Move to Unresolved** or **Take the group decision back**. |
| "This group is still being saved as..." | You made another decision or changed a text on a group before its last one was saved. The second one was not sent. | Wait a moment and do it again. |
| "This inspection has no findings to review." | The inspection is there and found nothing. | Nothing to do. |
| "src/app.rs:12 was decided again elsewhere and is Confirmed now. Your earlier decision on it was not stored." | The decision had to wait and the row was decided in Review or in another window meanwhile. The newer decision stands. | Open the row and decide it again if you do not agree. |
| "Reading the decisions made in Review" | The Queue reads your decisions again each time you come back from Review, so both show the same. | Wait a moment. |
| "This inspection was not reviewed by the group reviewer..." | An old inspection with no stage 2. | Re-run the scan to get the summaries. |
| "Reading your decisions" in place of the Queue | The screen has just opened and your earlier decisions are still being read. The Queue shows once they are. | Wait a moment. If they cannot be read, one of the next two messages says so. |
| "Decisions not loaded: the decision store could not be reached... You are seeing your decisions as of the last time it could be..." | The server cannot be reached; changes are saved here and stored when it is reachable. **An export waits until they are.** | Wait for the server; the export button works again afterwards. |
| "Decisions not loaded: ... so what you have decided on these findings is unknown. It is not shown as Unresolved." | Nothing earlier to show. | Retry once the server is reachable. |
| "Export blocked: N held rows need a decision." | The release gate refuses held rows (a row a rule raises to critical at export counts) or group decisions with missing records. | Open **Held work by Fix** under the line and work it Fix by Fix: **Go to row** and decide the row, or **Open Fix** and decide its rule groups (§3a). |
| "the evidence re-check held N finding(s) for review: ..." | The cited file or the quoted code of these rows is not in the code at the inspected commit. | Decide each row by name, then export again (§3a). |
| "This finding was already ... when it was held, so the same answer records nothing and the hold stands..." | You gave a held row in the Queue table the answer it already had. | Press **Move to Unresolved**, then decide it again. |
| "the export was refused because the evidence in the findings could not be re-checked against the inspected code: ..." | A repository's code could not be read at the inspected commit; the message names each one and why. | Check out that commit in the repository's folder, or inspect again, then export. For an earlier inspection ("does not hold the commit ... that the inspection read") the folder only has to hold that commit: fetch it, then export. |
| "the re-check at export held this finding: ... It cannot be released: an earlier inspection cannot be decided any more. Export the latest inspection instead" | A row of the earlier inspection cites a file or quotes code that is not in the code at its commit. Nothing was written, and the latest inspection's holds are unchanged. | Export the latest inspection. |
| "A reason is required to move 1 site to “X”." / "This decision needs a reason. Only Confirm can be left without one." / "A reason is required to ..." | Ignore, False positive, every batch decision but Confirm and most corrections need a reason. | Type one and commit. |
| "Nothing to write: every site here is held, an outlier you did not tick, already recorded or kept its own decision." | The batch has nothing it may write. | Tick outliers or decide held rows by name. A row that kept its own decision changes only through **Apply to them too**, which is offered after a group decision that wrote something. |
| "These rows were thrown out by the engine. Put one back from the Engine Check; a batch decision does not apply." | A batch on a thrown-out node. | Use the Engine Check. |
| "This group changed after you looked: ... No severity was changed. ..." | A row of the group has another severity, is held, was merged or left the group since the form opened. | The form shows the rows as they are now. Check them and save again. |
| "A rule or an area cannot make rows critical or high. ..." | One severity for a rule or an area can only be medium or low. | Raise the row itself, or its Fix or rule group. |
| "An edit needs a reason. Say what was wrong." / "That is the value it already has." / "Severity must be critical, high, medium or low." / "The fix type must be Tailored fix or Standard fix." | An edit was refused. | Fix the field. |
| "A row can be moved to the kind defect. A deviation needs the convention numbers the engine measured, so it cannot be set by hand." | Kind edits only go to defect. | Choose defect or leave the kind. |
| "A rule group needs a name." / "The site is already in that rule group." / "A new rule group needs a label." | A move was refused. | Fix the name or pick another group. |
| "Undo the decision on this group first." | The move made a rule group that now carries a live decision. | Undo the decision on that group, then undo the move. |
| "A merge needs a reason. Say why these are one problem." / "A site cannot be merged into itself." / "Pick the site to merge into." / "No loaded site matches. Open its rule group in the tree first." | A merge was refused. | Open the target's group, pick it, give a reason. |
| "A finding needs a repo and a file path" / "a line number" / "a headline and an explanation" / "Load the code at that line first: the finding quotes it." / "That line is blank or past the end of the file." / "A finding the engine missed needs a reason." | An added finding is incomplete. | Fill the field; press **Load code**. |
| "Finding added, but the evidence check held it..." | The quoted code was not found at that line. | Decide the row; it stays out of every export until then. |
| "Only an Ignored row can be acknowledged by the client." / "Say who at the client acknowledged it." | An acknowledgement was refused. | Ignore the row first, name who acknowledged. |
| "A stale merge cannot be carried over: its target belongs to the earlier run. Discard it and merge again." | A stale merge cannot be reapplied. | **Discard**, then merge again. |
| "Engine Check is off: the sample size is 0..." | The sample is off. | **Open Settings**, set a sample size. |
| "A run is in flight, so these settings are locked until it finishes." | The settings are locked. | Wait for the run. |
| "The rate must be between 0 and N escalations per 1,000 lines." / "The floor must be a whole number between 0 and N." / "The sample size must be a whole number between 0 and N." | A settings value is out of range. | Fix it; **Esc** puts the field back. |
| "That row is not in the tree any more." | The row left the tree (a rerun or a merge). | Pick another row. |
| "That undo expired (the window is five seconds). Move the finding back from its triage table." | The Undo window closed. | Move the row back by hand. |
| "Finish or cancel the reason first, then open the command palette." / "Close the code viewer or the stacked view first..." / "Close the open dialog first..." | The palette cannot open now. | Do what it says. |
| "Click Confirm to reset onboarding..." / "Click Confirm to remove ... from the list. This does not delete its data on this machine." | Two-click guards on project cards. | Click **Confirm reset** or **Confirm remove** if sure. Removing from the list keeps the data; **Delete project and all its data** is the separate action that deletes it. |

### Export, files and settings

| Message or symptom | What it means | What to do |
|---|---|---|
| "Enter the client name in the inspection setup before exporting..." | The Client name is empty. | Fill the **Client name** field. |
| "The client name is longer than N characters" / "contains a line break..." / "too long for the workbook footer" | The name does not fit the footer. | Shorten it. |
| "This package records an inspection that did not run to completion, so it is not for a client" | The release gate refused an incomplete package. | Finish the run, then export again. |
| "Not started: the rule library could not be fully loaded. <file or folder>: <problem>. Fix it and start again." (Start inspection, the pre-flight, `camerata inspect` and every other start) | A rule file did not load (not valid TOML, a required field missing, not readable) or the rule library folder is missing, empty or not readable. Nothing was sent to a model and no run was saved. | Fix the named file (in the app, **Show** opens the Rules screen at it) or point the library path at the rule library folder, then start again. |
| "The rule corpus did not load in full when this inspection started: <file or folder> was missing or could not be parsed. ..." (on an export, the export panel, a group decision or `camerata inspect --export`) | An inspection saved before runs refused to start on a short library (#816) started with a rule file that did not parse, with no corpus folder or with an empty one, so the rules in it never ran. The export (an internal export is refused too) and group decisions are refused; nothing was recorded. | Fix the named file, or point the corpus path at the rule corpus folder, then run the inspection again. Re-running is the only way: deciding rows one at a time does not make the inspection exportable. |
| "<file> ... holds the wallet private key (or recovery phrase, Solana keypair or keystore ciphertext) the secret search found at <repo>: <path>, line N; no file may ship a key value the search found" (on an export, the PDF, the triage log, the deep report (as an error toast; no report opens) or `camerata inspect --export`) | Text in the export still carries a key value the inspection found in the code, written in a form the redaction did not mask (a model quoted it split over lines, with commas between the words or cut short). Nothing was written. The message names the file and the row, cell or line, never the value. | Open the named row and edit the text that quotes the key (or rule the row out), then export again. |
| "This inspection was saved by a build that did not record the key values its secret search found, so no export of it can be checked for them yet. It needs the key-value check first: choose Check this inspection for key values in the app..." / "The key values recorded with this inspection cannot be read (...), so no export of it can be checked for them yet. It needs the key-value check first..." (on the package, the PDF, the triage log or the deep report, with a **Check this inspection for key values** button under it) | The inspection has no readable record of the key values it found, so the check above cannot run, and the export is refused rather than shipped unchecked. | Click **Check this inspection for key values**, then export again. The check reads the saved inspection's code again at the commit it read, with no model call, and costs nothing (see "Check this inspection for key values" in section 11a). Running the inspection again is not needed. |
| "The key-value check could not read <repo>: ... Nothing was written, and every export of this inspection stays refused." | The check reads a repository only when it is exactly the code the inspection read. The sentence names the repository and the problem: it is at another commit, it has uncommitted changes, its folder is not on this machine, its commit cannot be read, or the project's exclusion list now leaves out a file the inspection read (the sentence names the first one). | Put the repository back at the commit the sentence names (for example `git checkout <commit>` in its folder, with your changes committed or set aside), link its folder again if it moved, or put the exclusion list back as it was for the inspection (Settings, This project), then click **Check this inspection for key values** again. |
| "The key-value check could not run: it cannot reach N files in which the inspection found a key. ..." | The exclusion list or the `CAMERATA_SCAN_EXCLUDE_DIRS` setting changed since the inspection, and the check would no longer read a file in which the inspection found a key (for example, the list now leaves out a different build file than it did). The record would miss that key, so nothing was written. | If the exclusion list (Settings, This project) or CAMERATA_SCAN_EXCLUDE_DIRS changed since the inspection, put it back as it was, then click **Check this inspection for key values** again. If neither changed, run a new inspection; it costs model calls. |
| "The key-value check could not run: it now reads fewer files than the inspection read (N then, M now); ..." / "The key-value check could not run: it now reaches fewer <kind of file> than the inspection searched (N then, M now); ..." (the kind is lockfiles, generated files or vendored code) | The project's exclusion list, or the `CAMERATA_SCAN_EXCLUDE_DIRS` setting, now leaves out files the inspection read or searched for key values: a build folder such as `dist/`, a lockfile, a vendored folder. These files are left out without being named, so the check compares how many it reaches with how many the inspection did. Nothing was written. | Take the patterns added since the inspection off the exclusion list (Settings, This project), or put `CAMERATA_SCAN_EXCLUDE_DIRS` back as it was for the inspection, then click **Check this inspection for key values** again. |
| "The project's exclusion list now leaves out <file>, and the inspection named only N of the M files it left out, so the check cannot tell whether the inspection read it. If the exclusion list changed since the inspection, put it back as it was and try again. If it did not change, this inspection cannot be checked; a new inspection can be, and it costs model calls." | The inspection left out more files than it could name, so its record does not say whether it read the named file. The inspection saved the names of the files it left out, not the exclusion list itself, so the check cannot tell a changed list from an unchanged one. Nothing was written. | If the exclusion list changed since the inspection, put it back as it was (Settings, This project) and click **Check this inspection for key values** again. If it did not change, run a new inspection: it makes the record, and it costs model calls. |
| "The project's exclusion list or CAMERATA_SCAN_EXCLUDE_DIRS now leaves out N files of build output, vendored code or lockfiles, and the inspection saved no count of such files, so the check cannot tell whether the inspection read them. If the exclusion list or CAMERATA_SCAN_EXCLUDE_DIRS changed since the inspection, put it back as it was and try again. If it did not change, this inspection cannot be checked; a new inspection can be, and it costs model calls." | The inspection was run without the deterministic pass (AI review only) or by an older build, so it saved no count of these files, and its model could still open them. The exclusion list or `CAMERATA_SCAN_EXCLUDE_DIRS` now leaves some out, so the check cannot show it reads everything the inspection could. Nothing was written. | If the exclusion list or `CAMERATA_SCAN_EXCLUDE_DIRS` changed since the inspection, put it back as it was (Settings, This project) and click **Check this inspection for key values** again. If it did not change, run a new inspection: it makes the record, and it costs model calls. |
| "This inspection cannot be checked for key values: it saved no commit for <repo>, so Camerata cannot prove the code here is the code it read. A new inspection of <repo> is the only way to make the record, and it costs model calls." The same sentence with "it read <repo> with uncommitted changes" in place of "it saved no commit for <repo>". | The inspection read a folder with no commit, or read changes that were never committed. What it read cannot be read again, so nothing can show the code here is the code it read. This is the one case the free check cannot cover. | Run a new inspection of the repository. It makes the record, and it costs model calls. |
| "This earlier inspection cannot be exported again: a <record> is dated \"<value>\", which is not a date, so what stood at the time is not known." | A stamp on the later inspection, a decision, an edit or an added finding cannot be read as a date, so the export cannot tell what was in force at that inspection. Nothing was written. | Repair the record's date, or start a new inspection; the export never guesses. |
| "This earlier inspection cannot be exported again: a decision, an edit or an added finding changed after the next inspection finished, and that inspection was saved by an older Camerata that did not keep when it was recorded, so what stood at the time is not known." | The next inspection was saved before Camerata kept the moment an inspection is recorded, and something was changed after it finished. It cannot tell which of the two inspections the change belongs to. Nothing was written. | Export the latest inspection. An inspection recorded from now on keeps the moment. |
| "... the word \"certified\" (a form of \"certified\") in a client file; the package never implies that a client is compliant or certified with a framework (the framework wording contract)" or "\"meets\" (a form of \"meets\") in a sentence that names EU AI Act ..." (on an export, the PDF or `camerata inspect --export`) | Text in the export says a client is compliant, certified, conformant or accredited. Or a sentence that names a framework says the code meets, satisfies, fulfills, passes, adheres to or is aligned with it or that it was approved or audited against it (#487). The client's own names, file paths and quoted code are not held to this. This is a warning: the package was written. It names the file, the row, cell or line and the word. | Read the named places. In the app, edit or accept the texts in the window **Export product** offers, then export again. |
| "Product export failed." / "Export failed." / "Could not export the project JSON." | The export did not complete. | Read the cause in the message; fix and retry. |
| "Import failed." (project) / "Import failed" (a dash on screen) "check the JSON shape." (ruleset) / "Overwrite project?" | A bad file, or a project of the same name exists. | Check the file; confirm **Overwrite** only if intended. |
| "Could not save <setting>." toasts | A settings save failed (the server is unreachable or refused it). | Retry; check the server. |
| "Each tier requires at least one model id." | A fleet band was saved empty. | Give each band a model. |
| "Choose an alternative first for: <rules>" | A rule needs an option before arming. | Pick the option (§3). |
| "Apply failed" (a dash on screen) "set a workspace folder + connect GitHub (Contents write)." | Apply needs a workspace folder and a token. | Set both (§0, §3). |
| "Open PR failed: needs PR write on the connected token." | The token cannot open PRs. | Use a token with PR write. |
| "TESTING MODE" (a dash on screen) "data safety OFF. Prompts may be retained or trained on. Do not use with client repositories." | Provider safety testing mode is on. | Turn it off before any client work. |
| "Corpus freshness: ..." banner | A rule pack is overdue for its sweep (§9). | See §9. |
| "Camerata X is available (you are running Y)." | An app update exists. | **View release**. |

---

## The whole loop, in one line

**Create/open a project → configure credentials in Settings (Anthropic API key + GitHub token; an OpenRouter key only for own development,
keychain-backed) + set model configuration (profile, fleet bands, Designer band, helper steps, L3
review) → onboard each repo (browse to its local folder → scan the local code, choosing AI review
and/or deterministic scans → pick per-repo rules (opt-in rules are never pre-checked) → Add rules
to repo(s): local branch+push → optionally audit + triage (check Test badge + Scan coverage
section) + wire CI via two separate stories (mechanical and architectural)) → manage the ruleset
in the Rules view (rules-only; Re-emit rules to bring local clones up to date; rules grouped by
domain, collapsed by default, click to expand) → in Governed Development, pull work items (or
author a new story from a blank UoW with AI), create a Unit of Work from one → 3-phase cockpit
(Intake: inline story view, set repos-in-scope at top, add/edit/delete context for the
investigation agent → Investigation: run investigation agent, approve decisions, settle prose
contract for cross-boundary work → Development: run three-tier orchestrator-led build with optional
Designer band for visual work, use per-repo Ship panel, mark Done/archive) → use PR lifecycle
buttons to push, open PR, pull CI status and resolve feedback with a gated agent → sign off.**

Onboarding is local-first (no GitHub needed); connect GitHub and a model provider for the push/PR
and the AI audit + governed dev. Export/import a project (config only; UoWs stay local) to move it
between machines; resolve local repo paths on the receiving side. Multiple UoWs can run
concurrently, each in its own isolated git worktree. Wire custom checks via `.camerata/checks.toml`
(the SSOT for both the dev loop and CI); pin exact tool versions to prevent drift. Watch the token
usage meter in the nav for cumulative spend. Use the chat bubble to ask data-driven questions about
the operator's active project; it retains context across messages.

---

## Appendix: where each control is covered

Each row gives the screen, the control and the section of this guide that covers it. Section numbers are the headings
above. A control not listed has its own heading in the section named for its screen.

| Screen | Control | Section |
|---|---|---|
| App menu | About, Hide, Quit, Window, Edit (Cmd+C, X, V, A, Z) | 19 |
| App menu | Help > **Start walkthrough** | 2a |
| Projects home | **Create & open**, project name field | 1 |
| Projects home | **Open**, **Export**, **Reset onboarding** (**Confirm reset**), **Remove from list** (**Confirm remove**), **Delete project and all its data** (Danger zone) | 1, 3 |
| Projects home | **Import project (JSON)...**, **Overwrite project?** dialog | 1 |
| Projects home | "Onboarding in progress", "This project has an inspection" or "An inspection is running": **Continue where you left off**, **Start over** (**Confirm: clear and start over**) | 1, 3 |
| Projects home | "Want a guided first inspection?" **Guide me**, **No thanks** | 2a |
| Nav | **← Projects**, Inspection, Governed Development, Rules, Routines, Repository Workspace, Design Canvas, Docs, Settings | 2 |
| Nav row | Usage meter (click to expand), rate-limit badge | 16 |
| Nav row | Chat bubble | 8 |
| Banners | App update ("View release"), corpus freshness | 9 |
| Banners | "Can't reach the engine", toasts | 22 |
| Settings (cross-project) | Credential rows: **Save**, **Remove** | 0, 17 |
| Settings (cross-project) | **Refresh models** (OpenRouter, Anthropic) | 17 |
| Settings (cross-project) | Chat backend CLI or API, Chat assistant model, Chat input limit | 0, 8, 17 |
| Settings (cross-project) | Chat context budget, Chat router model: **Save** | 8, 17 |
| Settings (cross-project) | Data safety **SAFE MODE** or **TESTING MODE** | 17 |
| Settings (cross-project) | Background Animation: Animate, Preview | 17 |
| Settings (project) | **Backend** CLI or API | 0, 17 |
| Settings (project) | **Client engagement**, **Run client tooling** | 0, 3b, 17 |
| Settings (project) | **Stall thresholds** | 6 |
| Settings (project) | **Limits**: **Loop guard** and the other Run limits rows | 6, 17 |
| Settings (project) | **Suggested model levels**, **Fleet model bands**, Designer band | 17 |
| Settings (project) | **Helper-agent models** (Audit, Calibration, Fix, Story authoring, Decomposition, Escalation, Clarification) | 17 |
| Settings (project) | **L3 AI code review** | 6a, 17 |
| Settings (project) | **Commit / PR gate** (four rules, PR coverage, Test bypass) | 17 |
| Settings (project) | **Soft context**: product brief, operating principles, work hierarchy, project memory | 17 |
| Inspection | Brownfield or Greenfield, folder picker, repo chips, **Scan repos** | 3 |
| Inspection | **Guided inspection** switch | 2a |
| Inspection | **Schedule health**: Scheduler entry row, **Install scheduler entry**, **Show entry**, **Reinstall**, **Remove** | 3e |
| Inspection | Per-repo rule table, repo select, "Needs option" filter | 3 |
| Inspection | **Audit code against selected rules** | 3, 3c |
| Scan screen | **Client name** | 3c, 11a |
| Scan screen | **Audit model**, **Calibration model**, **What to scan**, **Scan mode**, **Full scan**, **Spend limit (USD)**, **Deep security review (opt-in)** | 3c |
| Scan screen | Estimated cost, **Actual cost** | 3c |
| Inspection screen | **■ Stop inspection**, stall warning, progress bar | 3c |
| Scan screen | **Cost** panel, **Approve and continue**, **Confirm and resume**, **Stop here**, **Back** | 3c |
| Scan screen | **Incomplete** banner, **Copy as JSON**, **Run what remains**, **Start: run only these parts** | 3c, 11a |
| Scan screen | "This inspection was interrupted" | 3c, 11a |
| Scan screen | Deterministic scan progress, Scan coverage | 3 |
| Scan screen | "AI review did not run", "AI review failed", "Scan failed" | 22 |
| Scan screen | **Rule options (n)** view and the **Option** popover: **Why?**, **Change**, **Re-run inspection for N changed rule(s)**, **Accept alternatives** | 3 |
| Results screen | The buttons over the one table: Queue, Conventions, No convention, Not assessed, Rule options, Patterns across services | 3a |
| Scan screen | Conventions panel: **Open**, **Adopt** or **Skip**, **Write N into <repo>...** dialog | 3, 20 |
| Code viewer | all keys, popover, search, references, permalink | 3, 19 |
| Stacked view | cards, keys, pages | 3, 19 |
| Command palette | Ctrl+K or Cmd+K, **Commands**: the row in hand (decide, Undo, next, previous, viewer, stacked, Rule Hub), the page's buttons, the order, the export, the timer, the review time, the walkthrough | 3, 19 |
| Queue | Progress strip, **Pause** or **Resume**, **Review time**, **Commands**, the gear, `1` to `6` and `S` | 3a |
| Queue | Node arrows, counts, flags, Summary **Edit**, two "why" **Edit** buttons | 3a |
| Queue | **Confirm all**, **Ignore all**, **False positive all**, **Tech debt all**, outlier checkboxes, **Apply to them too**, **Keep their own** | 3a |
| Queue | The one table (group rows, rows, markers), column drag, **Reset widths**, **Undo**, **Retry** | 3a |
| Queue | Statuses (All, Unresolved, Confirmed, Ignored, False positive, Tech debt, Merged), **Held**, the chips, **Severity** and **Kind**, all with their numbers, the search box, **Clear filters**, **Read them**, **Retry** on "groups could not be read" | 3a |
| Queue | **Back to** (row), **Move to Unresolved**, **Resolve now** and **Resolve later**, **Tech debt now, all**, **Take the group decision back** | 3a |
| Queue | **All areas** and a button for each area, with the rows that come up under it; **Order** (Area first, Flat, Critical first), **Export CSV**, the palette's "Order the table" and "Export CSV of the rows shown", the detail's "Cited standard" and code around the row | 3a |
| Site detail | Fields' **edit** buttons, **Merge into**, **Add finding**, move to rule group | 3a |
| Site detail | **Possible duplicate of**, **merge into** and **Go to it**, **Also matches**, **Decide alone**, **Carried by**, **Go to carrier**, the outlier links of a group | 3a |
| Site detail | **Possible false positive** | 3a, 20 |
| Site detail | **Reapply**, **Discard**, **record acknowledgement** | 3a |
| Queue | **Process ignored + tech-debt buckets** | 3 |
| Escalated | The budget line, **Change**, **Needed me** | 3a |
| Engine Check | **Prev**, **Next**, **Yes (Y)**, **No (N)**, "What was wrong?", **Commit the correction**, **Leave uncorrected** | 3a |
| Engine Check | **Put it back into review**, **Confirm thrown out**, **Keep it as a problem** | 3a |
| Engine Check | **Open Settings**, **Engine Check report (operator only)** | 3a |
| Settings | Stage model selects (Scan, Calibration, Group review, Fix, Finder model, Rule fit, Duplicate check, Clone judge, Chat) | 3b, 8 |
| Settings | **Finder** select | 3b |
| Settings | Rate per 1,000 lines, Floor, May exceed the budget, **Apply** | 3a |
| Settings | **Sample size per run** | 3a |
| Export | **Client name**, Project title, Prepared by, Executive summary override, **Triage log** | 11a |
| Export | **Export product (ZIP: PDF + Excel + JSON)** | 11a |
| Export | "Export blocked" panel, **Show them**, **Open Review**, **Held work by Fix** (Area, Fix, Rule group, place, row, with counts; Other holds), **Open Fix**, **Go to row** | 3a, 22 |
| Export | **Export deep report (Markdown)**, **Save to file** | 11 |
| Rules | Rule tables, rule modal, **+ Custom rule (this repo)**, **+ Global custom rule**, **Export CSV**, Project or Repo override | 4, 10 |
| Repository Workspace | Folder, clone status, **Link repo**, Pull, Push, **Fetch all**, branch list | 2, 5 |
| Governed Development | Work items, UoW, phases | 6 |
| Governed Development | **Approve & resume**, **Amend & resume**, **Reject & revert**, **■ Stop** | 6 |
| Governed Development | **Gate self-check**, reviewer findings **Accept with reason** | 6, 6a |
| Design Canvas | **← Designs**, **Materialize N child(ren)**, **Clear** | 6b |
| Routines | Templates, form, **Add routine**, Start or Stop, Run now, Set up | 18 |
| Docs | **User Guide**, **Technical** | 2 |
| Chat panel | Model select, **Send**, **New chat**, **+ Add to learnings**, context strip, see more | 8 |
| Chat panel | A question on a seeded project and a question on the projects home: answers that cite a section, no 413 | 8 |
