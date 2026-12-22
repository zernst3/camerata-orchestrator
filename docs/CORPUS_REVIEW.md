# The quarterly review of the rule corpus

How to check once a quarter that every rule still rests on current sources. Anyone can follow it. The
first run is Q1 2027 (#1221). Its files are in `docs/corpus-reviews/2027-Q1/`.

One idea carries the whole process: **a review is not a confirmation.** A session reads, judges and
proposes. Only the owner changes a rule or says that a domain is confirmed.

## What only the owner does

- Decide on every SHIFTED and UNCERTAIN rule.
- Approve a new rule. A candidate is a line in a list until then.
- Run `camerata corpus confirm`, the one thing that moves a date in
  `crates/rules/CORPUS_FRESHNESS.toml`.

A session never edits a rule, its severity or its text during a sweep, never runs `corpus confirm`, never
touches `CORPUS_FRESHNESS.toml` and never marks a new rule as approved.

## The steps

### 1. Open the review

Make the folder `docs/corpus-reviews/<year>-Q<n>/`, copy `FORMAT.md` from the last review into it and work
on a branch named `park/corpus-q<n>`. See which domains are due:

```bash
cargo run -p camerata -- corpus check
```

### 2. Check the links

```bash
cargo run -p camerata -- corpus check-sources --no-save --strict
```

It asks for every cited address once, politely, and takes a few minutes. It exits 1 and says what is
wrong if a link is dead, lands on a home page, has lost its cited section or gave no answer. The full
meaning of each line is in `docs/USER_GUIDE.md` under "Keeping the corpus's sources current". The
`--strict` flag comes with pull request 1627.

- **Dead or moved:** open the new page, check that it still says what the rule says, then change the
  address, bump the rule's `version` and run `camerata corpus lock`. These fixes go in one pull request of
  their own, never in the sweep's.
- **Unreachable:** not a verdict. Look at the network of the machine first. List the addresses in
  `unreachable.md` and do not call them dead.

### 3. Compare the fixed source list

Open every source in the list below. If its version differs from the one in the table, read what is new
or changed. Each entry that our stacks could hit becomes a candidate in `candidates.md`: the source
entry, why it applies, which stacks, whether a deterministic check is possible and the id of any rule that
covers it. Search the corpus for the CWE number and for the subject in plain words before you write
"nothing covers this". If a rule seems to cover it, read its `qualifies` text. If there is a checker, try
the case on it.

### 4. Sweep the rules

One session per group of domains, one file per domain, in the format of `FORMAT.md`. Check each file
before you push:

```bash
python3 docs/corpus-reviews/check_queue.py docs/corpus-reviews/2027-Q1/queue/<domain>.toml
```

A file that does not pass is not finished. CURRENT needs every cited page opened that day. The model's
memory and the text of a search result are not a page.

### 5. Second look

A different session checks 1 in 10 of the CURRENT rules of each domain again, from the pages and without
reading the first record. The rules are chosen by a fixed rule: sort the CURRENT rule ids by the SHA-256
of the id and take the first tenth, rounded up.

```bash
python3 -c "
import hashlib, math, sys, tomllib
ids = [e['rule'] for e in tomllib.load(open(sys.argv[1], 'rb'))['entry'] if e['verdict'] == 'CURRENT']
ids.sort(key=lambda i: hashlib.sha256(i.encode()).hexdigest())
print(*ids[:math.ceil(len(ids) / 10)], sep='\n')
" docs/corpus-reviews/2027-Q1/queue/<domain>.toml
```

More than 1 wrong in 20 means that the domain is swept again. A small domain gives a sample of one or two,
where a single wrong answer is already more than that.

### 6. The two pages

```bash
python3 docs/corpus-reviews/owner_table.py docs/corpus-reviews/2027-Q1
```

It merges the first look (`queue/`), the second look (`queue-*/`) and the lists of the correcting
sessions (`fixes/`) and writes two pages:

- `FACTS.md`, for the Product Owner: each fact with its exact text, first what stops correct code from
  being reported, then real problems missed, then wording.
- `OWNER_TABLE.md`, for the owner: the open choices with a recommendation, new rules to consider, the rules
  nobody looked at twice and every rule that is not current.

`--ref <branch>` adds the files of a branch that is not merged yet. Questions and candidates are written in
`owner_notes.toml`. Marks, the rules another story changes and how common the code is stand in `marks.toml`.

### 7. After the owner's answers

- An accepted change is a normal rule change in its own pull request: follow `docs/RULE_AUTHORING.md`,
  bump `version` and run `camerata corpus lock`.
- An accepted candidate becomes a story under #176.
- When the owner is satisfied with a domain, the owner runs:

```bash
cargo run -p camerata -- corpus confirm <DOMAIN> <YYYY-MM-DD>
```

### 8. Close the review

- Write `docs/corpus-reviews/<year>-Q<n>.md`: each source with its version, the counts per domain, the
  links fixed, the candidates proposed and accepted and the owner's decisions.
- Update the table below.
- File the story for the next quarter with a link to the report. After Q1 2027 comes **Q2 2027**, start
  about 2027-04-04. It also brings the sweep command that was moved out of Q1.

## The fixed source list

"Version" is what the page showed on the day in the last column. "Not reached" means that the page could
not be opened from the session, so its version is unknown and nothing was compared. It does not mean that
nothing changed.

### Standards and lists

| Source | Address | Version | Read on |
|---|---|---|---|
| MITRE CWE List | https://cwe.mitre.org/data/index.html | 5.1, released 2026-12-16 | 2026-12-22 |
| CWE release news | https://cwe.mitre.org/news/archives/news2026.html | 5.0 on 2026-10-28, 5.1 on 2026-12-16 | 2026-12-22 |
| CWE Top 25 | https://cwe.mitre.org/top25/archive/2026/2026_cwe_top25.html | 2026 edition | 2026-12-22 |
| OWASP Top Ten | https://owasp.org/projects/top-ten | 2025. Its own pages: not reached. Category titles read at https://cwe.mitre.org/data/definitions/1450.html | 2026-12-22 |
| OWASP ASVS | https://owasp.org/www-project-application-security-verification-standard/ | not reached | |
| OWASP API Security Top 10 | https://owasp.org/projects/api-security-project | 2023. The pages of the single risks: not reached | 2026-12-22 |
| OWASP Top 10 for LLM Applications | https://genai.owasp.org/top-10-for-llm-applications-2026/ | 2026 | 2026-12-22 |
| OWASP Top 10 for Agentic Applications | https://genai.owasp.org/top-10-for-agentic-applications-2026/ | 2026, published 2025-12-09. Only the list was read | 2026-12-22 |
| OWASP Cheat Sheets, those below | https://cheatsheetseries.owasp.org/ | states no version | 2026-12-22 |
| CIS Benchmarks (AWS Foundations) | https://www.cisecurity.org/benchmark/amazon_web_services | not reached | |
| PCI DSS | https://www.pcisecuritystandards.org/document_library/ | not reached | |
| NIST SSDF, SP 800-218 | https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-218.pdf | 1.1, February 2022. A public draft of 1.2 is dated December 2025. Whether a final 1.2 exists: not known, the publication page is not reached | 2026-12-22 |
| NIST SP 800-53 | https://nvlpubs.nist.gov/nistpubs/SpecialPublications/NIST.SP.800-53r5.pdf | Revision 5 with updates of 2020-12-10 | 2026-12-22 |
| NIST AI 600-1 | https://nvlpubs.nist.gov/nistpubs/ai/NIST.AI.600-1.pdf | July 2024 | 2026-12-22 |
| SLSA | https://slsa.dev/ | not reached. The corpus cites v1.0 | |
| CISA Known Exploited Vulnerabilities | https://www.cisa.gov/known-exploited-vulnerabilities-catalog | not reached. Read it for kinds of weakness that keep coming back, never for one CVE | |
| RFCs 3339, 6749, 9110 and 9457 | https://www.rfc-editor.org/ | not reached. A published RFC does not change, but check its page for "obsoleted by" | |
| IETF drafts: Idempotency-Key and OAuth security | https://datatracker.ietf.org/ | not reached. Drafts do change | |

Cheat sheets that rules cite: Authorization, CI CD Security, Cross-Site Request Forgery Prevention, Cross
Site Scripting Prevention, Cryptographic Storage, Deserialization, Error Handling, File Upload, HTML5
Security, Input Validation, Logging, Logging Vocabulary, OS Command Injection Defense, REST Security, SQL
Injection Prevention, Secrets Management, Session Management, Transport Layer Security and Unvalidated
Redirects and Forwards. All 19 answered the link check on 2026-12-22. Judging whether they still support
each rule is the sweep's work.

The editions behind the framework mappings (EU AI Act, NIST AI RMF, ISO/IEC 42001 and the OWASP AI lists)
have their own register with dates, `crates/rules/FRAMEWORKS.toml`. `camerata corpus check` says when one is
due.

### Stack packs

The newest stable release on 2026-12-22, read from the package registry or the publisher's own page. For
each one that moved since the last review, read its release notes and security advisories. **In Q1 2027
only the versions were compared here.** The sweeps read the documentation behind the rules, not every
release note.

| Pack | Newest release | Read from |
|---|---|---|
| `rust` | Rust 1.100.1, tokio 1.55.0, axum 0.8.9, sea-orm 2.0.4, sqlx 0.9.1, dioxus 0.7.10 | static.rust-lang.org, index.crates.io |
| `javascript` | TypeScript 7.1.2, React 19.3.1, Next.js 16.5.3, Vue 3.5.48, Angular 22.3.4, Express 5.3.0, NestJS 12.7.4, Redux Toolkit 2.16.0, ESLint 10.17.0, Vitest 5.1.2, Jest 30.5.2, Playwright 1.66.1, Node.js 26.15.1 (long-term support) | registry.npmjs.org, nodejs.org |
| `python` | Python 3.15.3, Django 6.1.4, FastAPI 0.168.4, Flask 3.1.3, Pydantic 2.14.4, SQLAlchemy 2.1.10, pytest 9.2.0, Ruff 0.17.8 | pypi.org, docs.python.org |
| `go` | Go 1.27.5, gin 1.12.0, GORM 1.31.2, gRPC 1.86.0, echo 4.16.6 | proxy.golang.org |
| `java` | Spring Boot 4.2.1, JUnit 6.1.3. The Java version itself: not read | repo.maven.apache.org |
| `csharp` | .NET 11.0.1, EF Core 11.0.1, xunit.v3 4.0.4 | api.nuget.org |
| `ruby` | Rails 8.1.4.1, RSpec 3.13.2, RuboCop 1.93.0, Brakeman 8.1.1. The Ruby version itself: not read | rubygems.org |
| `supabase` | supabase-js 2.121.0, ssr 0.12.7, CLI 3.7.0. Advisor checks page updated 2026-10-02 | registry.npmjs.org, supabase.com |
| `firebase` | SDK 13.5.1, Admin SDK 14.7.0, Functions SDK 7.4.1, CLI 16.0.1 | registry.npmjs.org |
| `sql` | PostgreSQL 19.0 | www.postgresql.org |
| `iac` | Terraform 1.17.3. The AWS provider: not read | proxy.golang.org |
| `ci-cd` | GitHub Actions has no version. Secure use reference read | docs.github.com |

The other domains (`universal`, `api-layer`, `permissions`, `integration`, `fullstack`, `ui`, `testing`,
`process`, `concurrency`, `agentic` and `ai-app`) rest on the standards above and on the pages that each
rule cites.

## How to add a source

1. It must be the publisher's own page for a standard, a language, a framework or a service in a stack we
   inspect. A blog does not go in this list, however good it is.
2. Say which domain needs it and what it would have caught.
3. Add one row with the address and the version you read, in the pull request that needs it.
4. Remove a row only with the owner's yes, and write in the report why.

## Known limits

- The link check cannot see a page that answers 200 and says "not found".
- A session in the cloud reaches only the hosts its network settings allow. In Q1 2027 that left 345 of
  705 addresses unread. Settle the settings before the sweep starts.
- `docs/USER_GUIDE.md` describes a quarterly pass over a rotating quarter of the pattern rules. Q1 2027
  covers every rule, because no domain was ever confirmed. Which of the two holds from Q2 on is the
  owner's choice.
