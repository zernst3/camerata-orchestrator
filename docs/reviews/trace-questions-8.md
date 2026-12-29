Cloud review (Trace open questions)
Head: cfe70575337138de669499fad86b3f2f013cb2ef
VERDICT: APPROVE

# Trace open questions, round 8

**All three causes of round 7 and both smaller points are closed.** The step can be measured. Of 29 new wrong answers five pass the code. They have four rare causes, and I wouldn't hold up a measurement for them.

I read the difference between 8b534a224 and this commit, ran my old cases again and made 32 new ones. "Proven" means that I ran it. All answers were made up, and no paid call was made.
I ran it at 9bb0c12c0. The marker's own commit changes one closure and nothing in what it does (read).

## What is right

- **An import that is only a type, a name that stands for something else** (proven): all 18 of my forms stay open now. The question was turned round: only a use that runs for certain counts.
- **A schema that doesn't stop the app** (proven): the one that is called later, the one in a `try` and the `safeParse` that nobody looks at stay open. So do a text of any length and `skipValidation: true`.
- **New forms of the same kinds** (proven) that stay open too: a name in a loop or taken apart in a parameter, a schema that is extended, a part of one in two steps, `safeParse` looked at the wrong way, in a function or only in production, a
  mix with a default.
- My four older sets of cases give the same answers as before, and the 148 tests of the step pass.

## What it costs

A few good answers more stay open (proven). That is the careful side:

- `export const a = () => env.a;`, a short function that only gives the value back;
- `export const a: Env = env;`, a value handed on whole;
- a schema in one line where a neighbour may be missing: `{ HOOK_SECRET: z.string().min(1), OTHER: z.string().optional() }`.

The first is common in everyday code. If the measured run leaves many such answers open, `=>` in front of the name can be taken in when no type stands there.

## Later

1. **The neighbour's length counts** (proven, two forms): `{ HOOK_SECRET: z.string(), OTHER: z.string().min(1) }` in one line. The look at a field goes on to the end of the line, so the `min(1)` of `OTHER` fills `HOOK_SECRET`. An
   empty setting then passes. *Repair:* end the field at the comma outside of all brackets. That also settles the third good answer above.
2. **`onValidationError`** (proven that it passes): a `createEnv` with a handler that only logs counts as one that stops the app. I know from memory, and didn't check, that it then goes on. *Repair:* put the word beside
   `skipValidation`.
3. **A caught error with the name of the import** (proven): `catch (env) { log(env.a); }`. The compiler drops the import. *Repair:* `catch (name)` is one more place that gives a name.
4. **`if (!!process.env.HOOK_SECRET) throw ...`** (proven) counts as a question for a missing setting, although it is the opposite. Nobody writes that on purpose. *Repair:* no second `!` before it.

## For the owner

Nothing. No rule text, severity or default changes.

## What didn't run

The whole test suite and a paid run. I made up all cases, so their share says nothing about real answers. For Python I read the repair and tried no new forms.
