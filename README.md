# Camerata Orchestrator

*by Cantus Works*

[![CI](https://github.com/zernst3/camerata-orchestrator/actions/workflows/ci.yml/badge.svg)](https://github.com/zernst3/camerata-orchestrator/actions/workflows/ci.yml)

Camerata is a governed engineering platform for working on code with AI. It is built on one library of written, versioned rules, and two products use it: the **Codebase Inspection**, which reads a codebase against the rules and reports what it finds, and the **governed development console**, where AI agents change code only through a deterministic gate that enforces the same rules.

The rules are plain TOML files in [`crates/rules/principles/`](crates/rules/principles/), so every check Camerata makes is readable in plain text. The library holds 496 rules across 22 domains, each one versioned and locked by content hash so no rule can change silently. Every problem names the rule it was raised under, and rules point to the standard they rest on (a published style guide, a security reference or a vendor's own documentation): 488 of the 496 rules cite at least one published source, 2,064 citations in all, each with its link. [`docs/RULES_REFERENCE.md`](docs/RULES_REFERENCE.md) documents the format and [`docs/RULE_AUTHORING.md`](docs/RULE_AUTHORING.md) the authoring workflow.

## The Codebase Inspection

Two kinds of check run. A deterministic scan answers the questions that have a provable answer: hardcoded secrets, SQL built by string concatenation, file paths that escape their directory, plus the project's own linters. The secret checks also search committed build output, vendored code and lockfiles, which are never read or billed. An AI agent handles the judgment calls, such as a write path with no authorization check or a service that bypasses the repository layer: it reviews each part of the code in a read-only review room, with the selected rules as its checklist. Every problem it raises keeps the place it was seen, a quoted line that is looked up in the file and a fix that is checked against the code, and anything the engine is unsure of is marked as needing a decision from a person. A group reviewer then reads each rule's problems together, gathers them into fixes (one cause, one change, any number of places) and ranks the places that most need a person's eyes above an escalation line. What a client gets:

- **Five kinds of statement, not a yes/no:** a defect, a departure from the convention the codebase itself follows, a convention it follows well, a place where no convention exists and a rule that could not be completed. Each names its rule and the standard behind it, and carries a rough range of hours to fix.
- **A report a person has reviewed.** The reviewer works through a tree of areas, rules, rule groups and fixes, an escalation queue that orders places by severity with one slot per place and a code viewer at every cited line. Every decision is recorded, a problem that needs a decision waits until someone rules on it, and a chat assistant answers questions about any problem from the same view of the report. A review timer records the hours spent for the reviewer's own planning; it never reaches the client.
- **A complete client package in one ZIP**, marked "Confidential, prepared for" the client and pinned to the exact commit inspected:
  - a **PDF report** for decision makers, a summary of 20 pages at most: executive summary, area scorecard, a severity by effort matrix, the most serious problems, one line for every other fix, what is healthy, dependencies and the method with its limits, stated plainly as an assessment and not an assurance;
  - an **Excel workbook** for the engineers that holds every row: a Fix plan in the order to do the fixes, All problems (every problem once, at its place), Needs a decision, the code's conventions and departures from them, dependencies, Rules checked (found or clean), Ruled out with the reason for each and Not checked, then the reviewers' sheets (All source rows, Reviewer decisions and How problems were grouped);
  - **`json/inspection.json`, `json/decisions.json` and CSV and JSON copies of every dataset**, including a `csv/tickets.csv` with one ticket per Task (one thing a developer needs to do, covering one or more fixes) ready to import into Jira, Linear or GitHub Issues, plus a manifest and a README. [`docs/CLIENT_PACKAGE.md`](docs/CLIENT_PACKAGE.md) lists every file, sheet and PDF section.

  Before anything is written, a release gate runs 21 checks: no secret survives in any file, every dataset agrees with every other, every problem that needs a decision has one and the report's claims match the scan's own ledger. One failure refuses the export.
- **Several repositories as one project.** Every problem names its repo, each service's conventions are read separately and a **Patterns across services** section shows where services differ. It is an observation, never a problem.
- **Run to completion.** A call that fails on network or server trouble is retried, an outage stops the run cleanly and a client export is never written with a part that failed or did not run. Every inspection is saved part by part, so after any interruption **Run what remains** (or `camerata inspect --resume`) sends only the work that is left. Every model reply is kept, including one the engine turned down, so after a parser fix a resume reuses any reply the fixed parser accepts instead of paying for it again.
- **Accuracy checks on the client-facing text.** The explanation and the fix written for each problem are checked against the code, and a name the code does not contain is turned down.
- **Runtime end-of-life and vulnerability checks** on the runtime a repository declares, beyond the lockfile audit.
- **Cost under the operator's control.** An estimate is printed before any model call, a spend limit stops a run at the amount set, models come from project settings or command-line flags only (defaults: Opus 5.5 for the Agent finder and the group reviewer; Sonnet 5.5 for the duplicate check and the rule fit judge; Haiku 5.5 for fixes and the duplicated code judge) and every token-saving measure can be switched off for a run. The app's cost estimate is at API prices, with the batch discount and prompt caching the engine really applies, never at CLI backend prices, and it shows the batch discount when batch mode is selected (`camerata inspect` on the CLI backend still prices that backend).
- **One counted line.** A counted line is a non-blank line in a file the inspection reads. Files it does not read (generated, vendored, minified, lockfiles, binaries and the listed not-read types) are not counted, even where a deterministic search still covers them (secrets, lockfile advisories). Comments and test files count, because they are read. `camerata count` is the one implementation; the full inspection estimate (`camerata count --estimate`), the Agent finder's estimate, the quote, the report and the site use its number, and the Engine finder's estimate is sized in characters instead.

**The honest boundary.** This repository shows the engine's behavior on fixture repositories with planted defects and the test suite that pins it. It makes no claim, and holds no published measurement, of how precise or complete the AI pass is on a large real-world codebase; results at that scale stay unproven until they are measured. Every client report is reviewed by a person before it is delivered. [`DATA_HANDLING.md`](DATA_HANDLING.md) covers what leaves the operator's machine during an inspection and how to delete what stays.

## The governed development console

- **Agents work behind a deterministic gate.** Every agent tool call goes through a Rust MCP gateway that allows or denies it before anything executes. A forbidden write is blocked before a byte reaches disk. The gate is fail-closed, provider-neutral and binary pass or fail, not an AI grading an AI.
- **Four enforcement layers consume the same rules:** the gate before a write, mechanical checks after a task, an optional AI code review and the CI files Camerata generates for the team to own ([`docs/ENFORCEMENT_MODEL.md`](docs/ENFORCEMENT_MODEL.md)).
- **From work item to pull request.** Issues become Units of Work that move through investigation, decisions, development, update-branch, PR and sign-off. Each phase is saved as data, and a run that meets a rule's escalation condition pauses for a person to approve, amend or reject.
- **Every agent is grounded.** It can read all of a project's repositories and its rules. Writes are jailed to one worktree.
- **Onboarding turns an inspection into governance.** Triaged findings become baseline waivers, GitHub issues and governance files. Camerata reports everything but enforces only on new or changed code.

## How it is built

Everything load-bearing is Rust. `camerata-server` is one Tokio process that is the server, the brain and the gate. The Dioxus desktop cockpit spawns it as a subprocess, and the command-line tool, an MCP server and a typed client drive the same HTTP surface. Agents run behind the gateway through two interchangeable drivers: the Claude CLI and an in-process driver for any Anthropic API or OpenRouter model. The main crates, with an arrow where one depends on the other:

```mermaid
%% Generated from `cargo metadata --no-deps`: the crates shown, with an arrow where one depends on the other
%% directly. An arrow is dropped when the same dependency is already implied by a longer path drawn here.
graph TD
    agent["camerata-agent<br/>agent drivers"]
    api_types["camerata-api-types<br/>wire contract, no camerata deps"]
    app_core["camerata-app-core<br/>headless app orchestration"]
    checks["camerata-checks<br/>layer 2 checks and inspection checkers"]
    cli["camerata<br/>cli: the camerata binary"]
    client["camerata-client<br/>typed HTTP client"]
    core["camerata-core<br/>domain types and ports"]
    fleet["camerata-fleet<br/>tiered governed run"]
    gateway["camerata-gateway<br/>layer 1 gate, MCP"]
    llm["camerata-llm<br/>model providers, registry, usage"]
    mcp["camerata-mcp<br/>MCP server over stdio"]
    persistence["camerata-persistence<br/>versioned store, governance events"]
    rules["camerata-rules<br/>rule corpus and loader"]
    server["camerata-server<br/>Axum server, composition root"]
    ui["camerata-ui<br/>Dioxus desktop cockpit"]

    agent --> api_types
    agent --> core
    app_core --> fleet
    checks --> api_types
    checks --> rules
    cli --> client
    cli --> server
    client --> api_types
    fleet --> checks
    fleet --> gateway
    gateway --> agent
    gateway --> rules
    llm --> api_types
    mcp --> client
    persistence --> api_types
    persistence --> core
    rules --> core
    server --> app_core
    server --> llm
    server --> persistence
    ui --> api_types
```

The full graph of all 30 workspace members is in [`PLATFORM.md`](PLATFORM.md#the-crate-dependency-graph).

## By the numbers

I architected Camerata and orchestrated its build: supervised AI agents wrote the code, working under the same deterministic governance rules Camerata itself enforces. Every architectural decision, review gate and scope call is mine. In five months:

| | |
|---|---|
| Rust | over 700,000 lines of Rust across 32 crates and one maintainer tool, including tests |
| Tests | 12,000+ automated tests; roughly half the lines are test code |
| Test quality | mutation testing on the checks crate caught 97.9% of deliberately injected faults in an earlier run ([`docs/MUTATION_TESTING.md`](docs/MUTATION_TESTING.md)) |
| Rule library | 496 rules across 22 domains; 488 cite at least one published source (2,064 citations in all) |
| Commits | 2,800+, and every push to the main branches runs formatting, zero-warning lints and the full test suite in CI |

The discipline matters more than the numbers. A finding a client cannot verify is worse than a missed one, so deterministic detectors ship with a positive test and a "safe twin" that proves each stays quiet on the look-alike case. Wherever a question has a provable answer, code answers it and the AI covers only the judgment calls. Every prompt Camerata sends a model passes one redaction point, and a test fails if any code reaches a model around it, so client secrets never leave in a prompt; the release gate checks every export.

## How it runs

Camerata is not distributed; these are the maintainer's commands, listed to show how the pieces fit.

```
cargo run -p camerata-ui                    # the cockpit (a Dioxus desktop app): Inspection, then Governed Development
cargo run -p camerata -- acceptance         # the gate denies planted violations, no network and no model
cargo run -p camerata -- count <PATH>       # size a repository the way an inspection counts it, no model
```

Camerata never downloads git, and neither an inspection nor a re-fetch of a repository needs it: the inspection's reads of a git checkout (commit, branch, uncommitted changes, committed files, dependency files, history counts), the delta rescan's changed-file list, the clone, the remote probe, the one-commit fetch and its checkout run in-process through [gitoxide](https://github.com/GitoxideLabs/gitoxide) (MIT or Apache-2.0; notices in [`docs/THIRD_PARTY_NOTICES.md`](docs/THIRD_PARTY_NOTICES.md)), over HTTPS with rustls. Copying a repository from a local folder, deleting a source from disk, a finding's code view and symbol references, resuming a command-line run and the desktop app's branch, commit and push controls still use the system `git` when it is installed; a step that needs it and cannot find it stops before any model call with one plain line ([`docs/TECHNICAL.md`](docs/TECHNICAL.md#git-handling-without-a-system-git-587)).

A real inspection costs model tokens and needs an Anthropic key (saved in the app, or in `ANTHROPIC_API_KEY`); `--max-cost-usd` caps the spend:

```
cargo run -p camerata -- inspect --repo <PATH> --client "<CLIENT NAME>" --export <OUT.zip>
```

Nothing else needs installing: on first use Camerata downloads every scan tool, the Python and Node.js they run on and Typst for the PDF into its own tooling folder, each at a pinned version checked against a SHA-256, and runs them from there. Tools already on the machine are never used or changed ([`docs/USER_GUIDE.md`](docs/USER_GUIDE.md), "Camerata installs every scan tool itself").

A sample report costs nothing: `cargo test -p camerata-server --test generate_sample_report -- --ignored` builds one from a hand-built fixture (not a scan of real code) into `sample-report/` and needs Typst 0.15: the pinned one in Camerata's tooling folder when it is installed, else one on the `PATH` (a test never downloads). More commands are in [`PLATFORM.md`](PLATFORM.md#try-it-runnable-demos).

## Status

The Codebase Inspection and brownfield onboarding are built and run end to end on fixture repositories, and the gate is proven standalone against a real agent. **V1 accuracy testing has started, on fixture repositories with planted defects and decoys, graded blind against answer keys the engine never sees.** How precise and complete the AI pass is on large real-world codebases, and what each token-saving measure does to cost and to the problems found, have not been measured yet. The governed development console is wired end to end and unit-tested, but a live model doing multi-step work through the gate has not been run yet. The consumer app-builder, the architect surface for Jira, Azure DevOps and GitHub boards and the standing maintenance agent are earlier still. [`PLATFORM.md`](PLATFORM.md#status) separates what is proven from what is staged.

Roadmap: [Camerata roadmap](https://github.com/users/zernst3/projects/1) shows what is in progress, in review and next.

## Where to read next

| Read | For |
|---|---|
| [`PLATFORM.md`](PLATFORM.md) | The platform in depth: the inspection, onboarding, the governance gate, the enforcement model and the full crate graph |
| [`docs/USER_GUIDE.md`](docs/USER_GUIDE.md) | How to use it, screen by screen |
| [`docs/CLIENT_PACKAGE.md`](docs/CLIENT_PACKAGE.md) | What a Codebase Inspection delivers: every file in the package, the workbook's sheets, the PDF's sections and the glossary |
| [`docs/TECHNICAL.md`](docs/TECHNICAL.md) | How it works inside: the gate, the scan pipeline, agent grounding, persistence |
| [`docs/OVERVIEW.md`](docs/OVERVIEW.md) | The high-level map of the whole system in one sitting |
| [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) | The all-Rust stack, top to bottom |
| [`DATA_HANDLING.md`](DATA_HANDLING.md) | What leaves the operator's machine during an inspection and how to delete what stays |
| [`CONTRIBUTING.md`](CONTRIBUTING.md) | How to contribute |
| [`docs/decisions/`](docs/decisions/) | The design-decision records |
| [`docs/VISION.md`](docs/VISION.md) | The north star and where the architecture leads |

## Family

- camerata-ai: the conventions engine the corpus format originates from. The corpus is vendored into this repo at `crates/rules/principles/`, so the workspace is self-contained; override with `CAMERATA_CORPUS_PATH`.
- chorale: the headless, virtualized Dioxus and Leptos table library used for tabular surfaces.
- this repo: the conductor that leads the ensemble.

## License

Source-available under the [PolyForm Noncommercial License 1.0.0](LICENSE). The code is fully readable, and noncommercial use (study, evaluation, personal and research projects) is permitted. Commercial and competing use is reserved by the copyright holder, Cantus Works (Zachary Ernst). This is a deliberate choice over a permissive license: a license can be loosened later but never tightened, so it starts reserved.

**Tools Camerata downloads.** Camerata does not ship these; it downloads each from its project's official release on first use, into its own tooling folder, where each keeps the license files its release carries: ruff (MIT), Node.js (MIT), eslint and its plugins (MIT), CPython from python-build-standalone (PSF-2.0, with its components' licenses), semgrep (LGPL-2.1, run unmodified as a separate program), osv-scanner (Apache-2.0) and Typst (Apache-2.0, with its `LICENSE` and `NOTICE` beside the binary). The xz decoder used to unpack Typst, `lzma-rs`, is MIT. [`docs/THIRD_PARTY_NOTICES.md`](docs/THIRD_PARTY_NOTICES.md) lists every one of them, and every package semgrep and eslint install, with its version, license and source.
