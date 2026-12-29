Cloud review (Trace open questions)
Head: 8b534a224d66a174986a5548bb7c7dd7e17822bb
VERDICT: APPROVE

# Trace open questions, round 7

**My later point of round 6 is closed.** A script or another app that asks for a setting no longer clears the code that compares it. **The step can still be measured now.** Three causes are left that I'd close
in the next change. They don't hold up a measurement.

I read the difference between dce6197d0 and this commit, ran my old cases again and made 36 new ones. "Proven" means that I ran it. All answers were made up, and no paid call was made.

## What is right

- **The script** (proven): "asked at the top of a script" stays open now. Of my four older sets of cases on secrets and lists nothing else changed but one good answer. It stays open, because its file never brings in the schema. That is
  right, and the page names the kind.
- **Loaded files** (proven): an import for its effect, one of a used value, one over several lines and one through a second file count. Comments, texts, `import type` and a question in a `try` or a branch don't.
- **Two repositories with the same file** (read): both have to ask. That is the careful way.
- The 146 tests of the step pass.

## Later

Of the 27 new wrong answers 21 pass the code and reach the second reader. That sounds like a lot, but they come from three causes. The first one makes up 15 of them.

### 1. An import that is only a type counts as loaded (proven)

`import { Env } from './env'` without the word `type`, and the file uses `Env` only as a type. The compiler of TypeScript drops the import, so `env.ts` never runs and nobody asks for the setting. I let the compiler
(6.0, its normal settings) translate each form, and the import was gone every time.

`is_used` looks only at the sign in front of the name. These get through:

| Form | Example |
| --- | --- |
| Second place in brackets | `Map<string, Env>`, `Record<string, Env>`, `[string, Env]`, `extends A, Env` |
| Behind a word | `keyof Env`, `satisfies Env`, `a is Env`, `readonly Env[]` |
| Behind another sign | `type Own = Env;`, `() => Env`, `(Env)[]` |
| Handed on | `export { Env }`, `export type { Env }` |

A file two steps away has the same gap.

### 2. A name that stands for something else (proven)

`{ env: 1 }`, `(env) => env.a` and `class A { env = 1; }` count as a use of the imported `env`. The compiler drops the import here too.

**Repair for 1 and 2:** turn the question round. An import counts when it is for its effect, or when its name stands in front of `.` or `(` and isn't a parameter of the function around it. Everything else leaves the
question open. A few good answers more stay open, such as `log(env)`, and nothing is hidden.

### 3. A schema that doesn't stop the app (proven)

The file is loaded, but nothing fails when the setting is missing:

- `export const load = () => schema.parse(process.env)`, which runs only when somebody calls it;
- `.safeParse(process.env)` whose result nobody looks at;
- `.parse(process.env)` in a `try` that only logs.

This is older than the piece. *Repair:* the schema counts when `.parse(` stands at the top, outside a function and a `try`. For `safeParse` a condition on `success` that leaves has to follow. Such a condition is read already when a setting
is asked for by name.

### Smaller

- `z.string()` without a length lets an empty setting through (proven). A request with an empty key would then match it. *Repair:* ask for `.min(` or `.nonempty(`.
- `createEnv` with `skipValidation: true` counts as a question (proven). It should only when the switch isn't there.

## For the owner

Nothing. No rule text, severity or default changes.

## What didn't run

The whole test suite and a paid run. I made up all cases, so their share says nothing about real answers. For Python I tried no new forms.
