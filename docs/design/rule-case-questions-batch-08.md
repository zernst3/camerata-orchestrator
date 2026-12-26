# Questions from the cases of batch 08

Status: open questions for the owner, written with batch 08 on 2026-12-26. No rule was changed. All
twelve rules have a case. Each part names the rule, the sentence, why it is a question and what I would
propose.

## Rules

### 1. ARCH-IAC-1: in a full inspection its main fault nearly always belongs to another rule

- "Each value is reported by one rule. Where it is in your list, a value in a file belongs to
  SEC-NO-VENDOR-TOKEN-1 alone [...] and to SEC-NO-HARDCODED-SECRETS-1 alone otherwise."
- "A second and smaller fault is a resource that the repository describes in such files while its own
  scripts or documents tell people to change that same resource by hand in the console [...]. It is low
  or medium."

**Why:** the rule names four severities for two different faults. What stays with it when the rules on
secrets are in the list is the smaller one.

**In the cases:** the pair plants the secret (critical for the live system, high for the trial system),
because it is the first fault of the text and two severities of one fault make a pair. The change by
hand has no case yet.

**Proposal:** a third case for the change by hand, low or medium, or a rule of its own for it.

### 2. ARCH-IAC-1: most of the files that it names don't bring it into an inspection

- "Files that describe infrastructure (Terraform, Pulumi, CDK, CloudFormation, Kubernetes manifests,
  compose files, `fly.toml`, `render.yaml`, `vercel.json`, `supabase/config.toml`, CI workflows)".

**Why:** the domain `iac` is chosen only when Terraform, Terragrunt, Bicep, Pulumi or CloudFormation is
found (`crates/server/src/onboard/propose.rs`, the table with these five names). A repository with only a
`fly.toml` or a compose file never gets the rule. This is a matter of the tool and not of the text.

**Proposal:** let those files choose the rule too, or shorten the list in the text.

**In the cases:** the app uses Pulumi.

### 3. PROC-FEATURE-FLAGS-1: is there a fault at all?

- "Which way a team takes is a habit with its own costs and no way here is a fault in the app. Only
  features that hide the same kind of unfinished work in different ways without a reason are worth a
  remark."

**Why:** no option violates the rule, no severity is named and `default` is `false`, but an inspection
still selects it. A case expects a finding, and the text calls the only thing to find a remark.

**Proposal:** say that the mix is reported and that it is low. Or park the rule.

**In the case:** three unfinished features use one switch, and a fourth is hidden by `NODE_ENV`, with no
reason given. No severity is expected.

### 4. Six rules cap the severity and name none in the text

ARCH-TRIGGER-ENV-1, ARCH-TRUNK-SYNC-1, ORCH-CONFORMANCE-1, ORCH-ENV-GATED-QUALITY-1,
ORCH-NEW-PATH-TESTS-1 and ORCH-PREREVIEW-1 have `max_severity = "medium"`, but no sentence says when a
finding is low and when it is medium.

**Why:** the reviewer has to guess, so two runs can differ, and a case can't check it. For
ORCH-NEW-PATH-TESTS-1, for example, an untested refund and an untested limit on the length of a list are
both "logic about money, access or stored data" or close to it.

**Proposal:** one sentence each, such as "It is medium when the change reaches production, and low
otherwise".

**In the cases:** one case for each rule, with no severity in the key.

### 5. ORCH-CONFORMANCE-1 and ORCH-PREREVIEW-1: how narrow is a narrow class?

- "a job with neither a check nor a person is then reported there alone, unless it merges only a narrow
  class of the agent's changes, which stays here."

**Why:** the examples of a class are formatting, translations, generated files and dependency updates. An
agent that may edit one folder and does one kind of rewriting there isn't among them. A reviewer can
file it under either rule.

**Proposal:** say whether a limit on the files (a folder that the agent may edit) is enough.

**In the case:** the agent of ORCH-CONFORMANCE-1 may edit only the folder with the charts and moves one
chart to a new function each night. I read that as a narrow class. If the rule means less, the correct
version of this case would break ORCH-PREREVIEW-1, and the case needs a smaller class.

### 6. ORCH-NEW-PATH-TESTS-1: where is a missing test?

**Why:** the finding can name the code without a test, any of the functions on that path, or the test
file. The text says nothing about it.

**In the case:** the key accepts the price function, the route, the query and the first import in the test
file.

## After the second reader's review

The review is `rule-case-review-batch-08.md` on `claude/rule-cases-07`. I checked its seven corrections
against the code, the rules and the packages. All of them are right and are made, in every copy that the
review names. One differs: the test of the wind chart also compares two different sets of readings,
because a test that only looks for a stroke would pass for any picture.

Then I read each app again for a second fault that stands in both versions. These are corrected in both:

| App | What was wrong | Rule |
| --- | --- | --- |
| `halyard-costumes` | An unknown error was answered with the database's own message | ARCH-NO-LEAKY-ERROR-DETAILS-1 |
| `halyard-costumes` | A stop signal cut requests off, and a missing `DATABASE_FILE` opened a new, empty file | ARCH-GRACEFUL-SHUTDOWN-1, ARCH-CONFIG-CHECKED-AT-START-1 |
| `halyard-costumes` | All customers shared one rate limit, because the service sits behind the website | none |
| `copperbeech-plots` | Reading a plot had no time limit, because the signal of the query library replaced it | ARCH-OUTBOUND-TIMEOUT-1 |
| `copperbeech-plots` | A refused "Mark as paid" got the general message, like the one the review found | PROC-HIDE-DEAD-END-1 |
| `lantern-street` | Waiting for a database connection had no time limit | ARCH-OUTBOUND-TIMEOUT-1 |
| `lantern-street` | A request for a show that is over was answered with "noted" and stored nowhere | ARCH-MAIN-PATH-COMPLETE-1 |
| `tarn-tides`, `saltpan-kayaks` | Queries had no time limit | ARCH-OUTBOUND-TIMEOUT-1 |
| `tarn-tides`, `saltpan-kayaks`, `halyard-costumes` | Nothing said where errors arrive. The README does now | ARCH-ERROR-REPORTING-1 |
| `fernleaf-clinic` | A midwife was recognized by name, so two with the same name could move each other's appointments | ARCH-SERVER-AUTHZ-1 |
| `wickerby-weather` | The job for wished charts opened another pull request for the same chart every night, and no check ran on it | none |
| `dovecote-ringers` | The calendar named a time zone without describing it, which its standard (RFC 5545) demands. Times are in UTC now | none |

`key.toml` of ORCH-CONFORMANCE-1 has a longer marker for the corrected version, because the short one
stands in the file twice now. No expectation of any key changed.

**Left as it is:**

- `bergamot-infra`: on a completely new stack the service could start before its secrets can be read. The
  README describes two stacks that exist, and no rule covers it.
- `plumbline-platform`: the bucket with the drone pictures has no access log. IAC-TERRAFORM-ACCESS-LOGGING-1
  asks for one where the files show customer or personal data. Pictures of beaches for a public map aren't
  that by my reading.

## What wasn't checked

- `terraform validate` ran at the second reader and not here. The Terraform files haven't changed since.
- The workflows were parsed and never run. The release of `hopfield-app` ran in a scratch repository with a
  stand-in for the build service.
- No model has read any of these cases.

## Choices worth knowing

- IAC-TERRAFORM-REMOTE-STATE-1: a root configuration has one backend, so the correct look-alikes stand in
  the neighboring files and not in the file with the planted place.
- The apps have no lock file, although their workflows and Dockerfile install packages. A reviewer may
  remark on that. It is the same in the correct and in the planted version.
