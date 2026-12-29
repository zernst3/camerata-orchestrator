# Who builds, who reviews, and what comes next (December 29)

The connection of the Engineering Manager's computer is poor today. So every session carries on by itself, from
this page and from the branches. Don't wait for a message. This page is updated on the branch
`brief/review-chain-1229`: fetch it again whenever you finish a step.

## The night of December 29 to 30: nobody answers

**The Engineering Manager's computer is off from about 14:15 UTC on December 29 until at least 11:00 UTC on
December 30.** Nobody reads a message or wakes a session in that time, and the owner is asleep. So:

- **Everybody waits longer:** until 12:00 UTC on December 30, not 4 hours. When you have nothing to do, look for new
  markers every 30 minutes. If your environment can wake you at a set time, use that. If not, keep a waiting command
  running in the background that ends as soon as a new marker for you is on GitHub.
- **Don't ask, decide:** where a choice stays open, take the one that hides nothing and can be taken back, write down
  why, and go on. What only the owner may decide (see below) goes under "For the owner", and you go on with the rest.
- **When your piece is approved,** take the open points of your own design page that hide, lose or falsify something,
  as a piece of its own with its own marker. When there is none, end your turn.
- **Push after every step.** What is only in your container is lost when it stops.

**Landing in the night:** PR 1868 has landed, `feat/audit-report-export` is at `dbdbd2208`. "Review: three comparisons"
lands exactly one more, and nobody lands anything else: **PR 1869**, `integrate/landing-train-1229-2`, head
`010eb490ab7bd6eeb9a63e41d23468acdb868596`, only when all of this is true:

1. The head is exactly that commit, the pull request is no draft, and its base is `feat/audit-report-export`.
2. A review comment of this repository's owner account names that head and says `VERDICT: APPROVE`. The reviewer writes
   that comment after the review of the last commit, `010eb490a` (the four before it are approved at `625a03da9`).
3. CI, UI checks and Script tests are complete and green on that head. A job that never got a machine or couldn't
   download its files is started again. A test that fails is a failure, also when it looks random: read it, write down
   the cause, and don't land. One exception, because its cause is known and lies in the test:
   `the_report_and_the_prompts_are_those_of_the_old_order` with "already running" may be started again, once.
4. Nothing else landed on the base since that touches the same files outside `docs/`.

Then `gh pr merge <number> --merge --match-head-commit <head>`, no squash, no force, no administrator's override. If one
condition isn't met or the environment doesn't allow the merge, leave it open and write into the pull request why.

**After that the same session joins batch 3** on `claude/next-batch-1230`, from the newest `feat/audit-report-export`:
only pieces with an `APPROVE`, one commit for each, conflicts solved so that both sides stay, counted lists counted
again. It runs format, clippy with `--tests` and `-D warnings`, and the tests of what it joined, and writes
`docs/reviews/next-batch-1230.md` with each piece, its approved commit and each conflict. **Batch 3 isn't landed at
night.** Its first commit is the repair of that test (wait for the end of the job before the resume). Navigation stays out of it: the owner tries it first.

## How it runs

- **Author:** when a review of your piece says `CHANGES`, repair its must-fixes right away, in your branch, with a
  test for each that fails before. Take small points from "Later" when they cost little, and write the rest on your
  design page. Then push the marker commit with the next number. The last commit of that push has no `[skip ci]`.
- **Reviewer:** when a marker of your list is on its branch and has no review yet, review it. A first review reads the
  whole piece, a later one the difference and your own must-fixes. Must-fix only what hides, loses or falsifies
  something, breaks the gate or misleads a person. Everything else is "Later".
- **A review** is `docs/reviews/<name>.md` on the reviewer's branch, with the first lines `Cloud review (<piece>)`,
  `Head: <full 40 character sha>`, `VERDICT: APPROVE` or `VERDICT: CHANGES`. The commit message is
  "<Piece> <number>: review done".
- **A marker can be on another branch than the table says**, because some sessions may push only to their own branch.
  Look for the marker and not for the branch:
  `git fetch -q && git log --remotes='origin/claude/*' --since='1 day ago' --format='%h %D %cd %s' | grep -E ': (ready|measured|stuck|stopped)|review done'`
- **Waiting:** fetch every 10 minutes, until the time named above. When nothing came by then, end your
  turn. That's fine.
- **At most three rounds** for one piece. After a third `CHANGES` both stop, and the Engineering Manager decides.
- **Nobody else's branch** gets a push from you. No pull requests, no merge into `feat/audit-report-export` or `main`.
  The Engineering Manager joins and lands what is approved.
- **Not yours to decide:** a rule's text, a severity, a default, a switch, a sentence that a client reads, or
  anything that makes a check catch less. Write it under "For the owner" in your review or design page and go on with
  the rest.
- No real app, company or person in public text, no costs, no totals about this repository.

## The pieces

| Piece and marker | Author's branch | Reviewer and branch | State |
|---|---|---|---|
| Trace open questions 3, then 4 | `claude/trace-callers` | "Review: changed rule texts", `claude/review-rule-texts` | 2 was CHANGES |
| Chat per row 2, then 3 | `claude/intelligent-rubin-qfbe0m` | the same | 2 was CHANGES, three small repairs |
| Next rules drafts 4 | `claude/next-rules-drafts` | the same, `next-rules-drafts-4.md` | being written |
| Text per place 2, then 3 | `claude/jolly-hopper-y4638s` | "Review: more accurate findings", `claude/reviews-1229` | **2 is ready** at `d1817b385` |
| Always wrong way | `claude/always-wrong-way` | the same, `always-wrong-way-1.md` | 1 was CHANGES |
| Cost words | `claude/cost-words` | the same, `cost-words-1.md` | after Chat per row 2 |
| Depends on a check 1c | `claude/depends-on-a-check-build` | "Review: navigation screens", `claude/nav-screens-review` | approved, in the second pull request |
| Navigation settings overlay 2 | `claude/nav-screens` at `dcead2839` | the same, `nav-screens-5.md` | ready |
| Navigation walls of text | `claude/nav-screens` at `42f7da958` | the same, `nav-walls-of-text-1.md` | ready |
| Depends on a check 2, Look up in the code | `claude/depends-on-a-check-build` | the same | 2 is **ready** at `44c29087d` |
| Group confirm 2 | `claude/eager-thompson-gbkcu7` at `aff4d6b4c` | "Reviewer B", `claude/gallant-carson-2mztaa` | approved, in the next batch |
| Group severity 2 | `claude/eager-thompson-gbkcu7` | "Reviewer B", `claude/gallant-carson-2mztaa`, `group-severity-1.md` | **ready** at `f94fe685a`. Then "Group decision stopped" |
| Rescan follow-up | `claude/rescan-follow-up` or `claude/funny-dirac-o9o5ox` | "Reviewer C", `claude/friendly-ramanujan-6orphw` | **ready** at `51b70cae7` |
| Missing tests client_server, Missing tests comparisons | `claude/missing-tests-comparisons` | the same, `missing-tests-comparisons-1.md` | client_server 1 was CHANGES, the rest being written |
| Missing tests recent | `claude/missing-tests-recent` | the same, `missing-tests-recent-1.md` | started today |
| Landing train 1229 b | `integrate/landing-train-1229` at `436a2a49b` | "Review: three comparisons", `claude/review-three-comparisons` | landed |
| Next batch | `claude/next-batch-1229` | the same, `next-batch-1229.md` | second pull request, join to be reviewed at its head |

**The comparison checks** (AI tools, messages, settings, app against database) have their own page with their own
rules: `docs/plans/2026-12-29_comparisons-until-usable.md`. They are worked on until they are usable.

## What to look at, piece by piece

- **Trace open questions:** only what the code can follow to a known good end clears a finding. Unknown stays open.
  Raising a rating and "high if" stay easy. For the reviewer: is there still a way to a "no fault" or a lower rating
  without the second reader, and how many of the good answers still pass?
- **Next rules drafts 4:** twelve points of two outside reviewers, sorted by evidence. Is each decision proven by a
  source or a counterexample, is every new sentence true and free of contradictions with its rule, and is every
  sentence that catches or rates less marked "less strict"?
- **Text per place:** through the merge, the rescan and the package. Switched off, everything stays byte for byte the same.
- **Always wrong way:** a rule whose way is always wrong must not report places that do it right, and must not lose
  one that does it wrong.
- **Cost words:** true with every setting (subscription and API, tools before the model, a resumed run), and the same
  figure everywhere.
- **Depends on a check:** nothing typed is lost, a refused save is said where a person sees it, and what the client
  reads is exactly the approved text.
- **Group severity:** a group decision covers rows whose only decision is the severity of that same group. A row that a
  person rated singly stays out. Undo takes back exactly this step.
- **Rescan follow-up:** no problem disappears from a rescan that a full inspection would still find.
- **Missing tests:** break the code in ten places of your own choice and see whether a test fails. Is every repaired bug
  a real one, and does nothing catch less?
- **Next batch:** three approved pieces joined on the landing train: the words of the review table, the cheaper chat,
  the check for rights that a request hands out. Is each join the same as your own merge, and do the pieces harm each other?
