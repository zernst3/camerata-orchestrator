Cloud review (custom claims)
Head: 3864d6778987476e1cd3219514406b0f652b0d67
VERDICT: APPROVE

**Both repairs work and nothing else moved. Of the 160 packages exactly the eight change that should. To
your question: yes, `validate` can bring a wrong row, but only in one rare form, when the call checks a
proof (a ticket, a session, an invite code) and gives back the person it belongs to. Plain schema code
that reads something else than the request stays silent.**

Read: only the difference to 47ac9bd33 (one commit, three files). Paths are in `crates/checks/src/`. The
examples are short and made-up code. No model was run.

## Your questions

**1. The 160 packages again.** Eight differ, all as asked:

- Wrong rows gone (4): `const requireAdmin = require("./requireAdmin")`, `require("./guards").requireAdmin`,
  `const isAdmin = require("./isAdmin")` and `guards.role("admin")`.
- New right rows (4): `safeParse` in a callable and over HTTP, `validate` of Joi and of Yup.

The other 152 are the same with their whole text. So are the 11 rows in the repository's own function
packages and the packages with a Firestore write in place of the claims.

**2. Does following `validate` bring rows where the id doesn't come from the request?** I wrote 52 more
packages, 23 of them for this question.

Silent, as they should be:

- the input is validated and the id comes from somewhere else: a fixed id, a document, a new account made
  with the validated data, an answer from another server
- `const ok = validate(request.data)`, which only says yes or no
- the schema reads a document, `process.env` or an answer from another server
  (a document whose path has an id from the request gives a row as before, for the path)
- `Schema.safeParse({ ...request.data, uid: request.auth.uid })`, also with a session cookie over HTTP

New wrong rows, 4 packages in 2 forms:

- `const x = await tickets.validate(request.data.ticket)`, then `x.uid`. The same with a session token or an
  invite code. The request sends a proof here, and the check says whose it is. See Later 1.
- `validate(staff, request.data)` that gives back `staff`. A made-up case, I wouldn't do anything for it.

I don't hold the change for this. The row is held for review, a Firestore write in the same function has the
same row, `parse` already behaved this way, and Joi and Yup are far more common than such a check.
The word `validate` was my proposal, so this side effect comes from my review and not from the author.

**3. The other way to call a schema** is found too: `z.object({...}).safeParse(...)` in place, `.strict()`
before it, `const { data: input } = parsed`, `const { value: input } = schema.validate(...)`, Valibot's
`safeParse(Schema, input)`, `let x; try { x = await schema.validate(...) }`.

**4. The admin check.** Three more forms are silent now, and rightly: `require("./requireAdmin").default`, a
bound method, and `const isAdmin = await guards.isAdmin(context); if (!isAdmin) throw ...`. The last one is
quite usual and gave a wrong row before. A check that is an ordinary function in the file and asks nothing
keeps its row, also with a type or with `export`.

## Must fix

None.

## Later

1. **`validate` of a single value** (`firebase/claims.rs:39`). A schema gets the whole input, a check of a proof gets one
   field. For the three `validate` names the argument could be asked for that: `request.data`, `req.body` or a
   name is followed, `request.data.ticket` is not. Not tried. It would not help when the ticket was taken
   out into a name before.
2. **A check with a body in the file that doesn't stand alone** (`firebase/claims.rs:229`). In
   `const requireAdmin = ((context) => {...}) as Guard`, with `satisfies`, in brackets only, inside
   `traced(async (context) => {...})` or as a second name for a function of the file, the body isn't seen and
   the function is silent. Before the repair these had a row. It matters only when the check asks
   nothing, so it is rare. The other side gains: a good check in such a wrapping no longer gives a wrong row.
3. **Still no row, as before:** `Schema.spa(...)`, `Joi.attempt(...)`, `Schema.safeParse(req)` with the whole request
   and an own function in the file that gives back `parsed.data`. The last belongs to the own validators, which are
   already in the list of the design text.

The six points of my last review stand in the design text and are given correctly there.

## How this was checked

- The Firebase tests at this commit: 280 passed, none failed. With the old condition for the admin check
  back in place, its new test fails. With each of the five new names taken out alone, the schema test fails.
- 160 old and 52 new packages with a small program over the checker, at 47ac9bd33 and at this commit.
- Format and clippy are clean for the crate's library. The rule's text is untouched.
- Not run: the server's tests, a full scan, any model.
