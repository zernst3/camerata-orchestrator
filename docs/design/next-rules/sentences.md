# Sentences for existing rules

Drafts for review. No rule in the library is changed. Each change names the file, the field and the
number of options in which the same text stands (**Places**), then the text before, the new text and the
text after. Between them stands one space in the file. Where a change replaces words, they stand under
**Taken out**. In the file each `"` inside a directive is written as `\"`. A rule that gets a change goes
up by one version.

The changes were applied to a copy of the library outside the repository, by a script that stops when a
text before or after isn't found exactly as often as stated.

## AI apps

### ORCH-NEW-PATH-TESTS-1: a prompt that decides is logic too (subject A3)

The rule already reports logic about money, access or stored data that no test reaches. A prompt that
decides about them is such logic, and today nothing says so.

**File:** `crates/rules/principles/agentic/orch-new-path-tests-1.toml`
**Field:** directive of the three options that are no fault
**Places:** 3

Text before:

```text
A project without any tests has this fault once and not once for each function.
```

New:

```text
A prompt whose answer decides about money, access or stored data is such logic too, because other words or another model change the decision. A test that replaces the model with a prepared answer runs the code around the prompt and not the prompt. Saved examples with the decision that is expected for each do run it, when a test, a script or an evaluation tool sends them to the real model, also when somebody has to start it by hand. All such prompts of the app are one problem. A prompt that only writes a text for people, or whose answer a person confirms, needs no examples. When the code shows that examples are kept at an outside service, the answer is "not determined".
```

Text after:

```text
These are correct and not a fault: a test at any level that runs the path,
```

**File:** `crates/rules/principles/agentic/orch-new-path-tests-1.toml`
**Field:** remediation of all four options
**Places:** 4

Text before:

```text
never live data, a real card or a real key. When a new test shows that the code is wrong today,
treat the repair as a change of its own: customers may rely on the present result, and rows that
were stored with it may need a correction after a backup. A check of the coverage of changed lines
can follow later, first as a warning. Verify on your own machine by turning the decision around
```

Taken out:

```text
(such as `<` into `>`), confirming that the new test fails and undoing the change.
```

New:

```text
(such as `<` into `>`), confirming that the new test fails and undoing the change.
For a prompt, save twenty or more real examples without names and with the decision you expect,
unusual ones and ones that must be refused included. Send them to the real model with a script or a
test that is off by default, because each run costs a little, and write down how many must be
right. Run it whenever the prompt or the model changes. Verify by taking one rule out of the
prompt: the number of right decisions drops below your limit.
```

Text after:

```text
"""
```

**File:** `crates/rules/principles/agentic/orch-new-path-tests-1.toml`
**Field:** sources, after the last one
**Places:** 1

Text before:

```text
title = "Software Engineering at Google, chapter 11, Testing Overview: test everything that you don't want to break; code coverage can point to untested code and doesn't replace thinking about behaviors"
```

New:

```text
[[sources]]
url = "https://developers.openai.com/api/docs/guides/evaluation-best-practices"
title = "OpenAI: Evaluation best practices: evaluate early and often and run evals on every change"

[[sources]]
url = "https://platform.claude.com/docs/en/test-and-evaluate/develop-tests"
title = "Claude: Define success criteria and build evaluations: test cases from the real task, with its unusual cases, graded automatically where possible"
```

Text after:

```text
[decision]
```

### ARCH-BOUNDARY-VALIDATION-1: an answer of a model that code reads as JSON (subject A4)

There is no rule for a malformed example inside a prompt. A wrong comma in an example is no fault as
long as the answer is checked, and the missing check is what this sentence names. The rule has two
options with the same text.

**File:** `crates/rules/principles/api-layer/arch-boundary-validation-1.toml`
**Field:** directive
**Places:** 2

Text before:

```text
`JSON.parse(message.body)` or `csv.DictReader` checks no field.
```

New:

```text
An answer of an AI model that code reads as JSON counts like such a message: `JSON.parse(text) as Invoice` checks no field, and an example of the form in the prompt is no check either. An answer that a library or the provider holds to a schema, such as `Output.object` in the AI SDK, `responses.parse` or `messages.parse`, is checked.
```

Text after:

```text
It is the same fault, and high, when the whole body is written to a record
```

**File:** `crates/rules/principles/api-layer/arch-boundary-validation-1.toml`
**Field:** qualifies
**Places:** 1

Text before:

```text
qualifies = "Applies to code that takes values from a request (body, query, path, headers), a queue message,
```

New:

```text
an answer of an AI model,
```

Text after:

```text
an imported file or a job argument that comes from outside or from users, and stores them
```
