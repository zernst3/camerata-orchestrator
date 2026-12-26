# Second reader for the rule cases

Each batch of cases (`docs/design/2026-12-25_rule-case-batches.md`) is read by the author of another
batch. You didn't write what you read, so read it as somebody who doubts it.

`git fetch origin`, then read batch `MM` on `origin/claude/rule-cases-MM`. Don't change that branch.

## For each case, with the rule's own text beside it

1. **Is the planted fault really a fault by the rule's words,** at the place the key names? Would an
   experienced reviewer agree without a stretch?
2. **Is it the only one?** Look for a second real fault in both twins, against the neighbouring rules
   and against how the libraries really behave. This is the most common mistake, so take the most
   time here.
3. **Is the look-alike really correct,** and would a hasty reader report it?
4. **Is the corrected twin really corrected,** the way the rule's remediation says?
5. **Severities:** does the text say what the key demands? For a pair: does only the severity's reason
   differ? A key that is stricter than the text is wrong, and so is one that lets a wrong rating pass.
6. **Giveaways:** a name, comment, file name or commit that hints at the fault, the rule or the
   severity.
7. **Does the code work?** Imports, calls and versions that exist. Look up what you aren't sure of in
   the official documentation.

Then read the batch's questions file: is each question a real one, and is the proposal right?

## What to leave behind

On your own branch, `docs/design/rule-case-review-batch-MM.md`: one line for each case that is right,
and for each mistake the file, the line, what is wrong, why (with the sentence of the rule or the
documentation) and the exact correction. Only what is wrong goes there, no matters of taste. Push it
with a last empty commit, `Review ready: batch MM [skip ci]`, whose text says how many cases are right
and how many need a correction. Then stop.

You will be told when the review of your own batch is there. Every rule of the first brief under
"Never" holds here too.
