Cloud review (Trace open questions)
Head: d81ee7788d5f4c6e3ac82325b224403942f2abae
VERDICT: APPROVE

# Trace open questions, round 9

**All four causes of round 8 are closed, and the step can be measured.** Of 15 new wrong answers one passes the code, in a form that nobody writes. I'd stop with made up forms here: the next thing to learn comes from a measured run.

I read the difference between cfe705753 and this commit, ran my old cases again and made 20 new ones. "Proven" means that I ran it. All answers were made up, and no paid call was made.

## What is right

- **The four causes** (proven): the length of a neighbour, a handler for `onValidationError`, `catch (env)` and `!!key` leave the question open now. So do all 56 wrong answers of rounds 7 and 8.
- **New forms at the changed places** (proven): a neighbour on both sides, without a space, behind a bracket in a text or a pattern, and the last field without a comma. Of the short functions the ones that are only a type stay
  open: `const a: () => Env.Own`, a cast, a parameter and one over several lines.
- **Good answers that settle again** (proven): `() => env.a` and a field with a neighbour that may be missing. Those were two of the three that I named.
- My four older sets of cases give the same answers as before, and the 148 tests of the step pass.

## Later

1. **A field over several lines stays open** (proven), although it is a good one:

   ```ts
   HOOK_SECRET: z
     .string()
     .min(1),
   ```

   Formatters write longer chains like that. The pattern for a field wants the dot right behind `z`. *Repair:* allow blanks and a new line before the dot. Nothing is hidden meanwhile.
2. **`if (!(!process.env.HOOK_SECRET)) throw ...`** (proven) still counts as a question for a missing setting. It is `!!` with brackets. I wouldn't take it as a piece of its own.

## For the owner

Nothing. No rule text, severity or default changes.

## What didn't run

The whole test suite and a paid run. I made up all cases, so their share says nothing about real answers.
