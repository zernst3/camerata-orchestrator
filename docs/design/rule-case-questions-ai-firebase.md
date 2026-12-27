# Questions from the rule cases: AI apps, Firebase and sign-in, batch 1

Twelve rules got a pair of cases under `crates/cli/tests/fixtures/prove-rule/cases/`. This file holds
what came up while writing them: places where a rule's text leaves a severity or a situation open,
places where the tool got in the way, and the defaults that were taken instead of asking. No rule was
changed. No model has read a case yet, so none of this comes from a run.

**State after PR 1823:** the owner has answered the questions about severities, and the rule files hold
the answers. The keys quote the new sentences. The points below are kept as they were asked. Still
open: `mode=ro` stops one statement and not every write, so the example in
`AI-APP-MODEL-OUTPUT-CHECKED-1` is not fully right.

The three that matter most:

1. `SEC-SIGNIN-RETURN-ADDRESS-EXACT-1` gives the same situation two severities, low and high.
2. `ARCH-TOKEN-REFRESH-ROTATION-1` never says when a token of the app's own is more than medium.
3. An app that uses only an agent library, such as `openai-agents`, gets none of the AI rules.

## The rules

### SEC-SIGNIN-RETURN-ADDRESS-EXACT-1: low and high for the same opening

- **Sentences:** "It is low when the host is exact and only the path is open
  (`https://app.example.com/**`)." and "It is the same fault, and high, when the app is a login server
  itself and compares `redirect_uri` by its beginning, a part of it or a pattern in place of the whole
  text."
- **Why:** a login server that compares with the beginning `https://app.example.com/` opens exactly
  the path and nothing else. The first sentence makes that low, the second high.
- **Proposal:** let the host decide in both places: high when the comparison can match another host,
  such as a beginning without the slash after the host, and low when only the path is open. If a login
  server is meant to be stricter, say "high also when only the path is open".
- **In the cases:** the pair is a list at a login service, so the second sentence doesn't apply.

### ARCH-TOKEN-REFRESH-ROTATION-1: nothing says when the app's own token is high

- **Sentence:** "Every case except that library default is medium at least."
- **Why:** the text names low for the default of a library and "high at least" for one Supabase
  setting. For a token that the app issues itself it gives only a lower limit, and the
  rule has no `max_severity`. A run that says medium, high or critical is right each time.
- **Proposal:** name the line, for example: high when the token lives for more than 30 days or has no
  end, medium otherwise.
- **In the cases:** the serious case accepts medium and above. The Supabase setting isn't the serious
  case, because it is another fault in another file, and it belongs to
  `SUPABASE-AUTH-SESSION-LIFETIME-1` alone where that rule is in the list.
- **Also open:** "When it is only the default of a sign-in library". The text doesn't say what holds
  when the app keeps the library's session and sets a longer lifetime. The serious case (180 days)
  takes it as no longer the default.

### AI-APP-TOOLS-ASK-FIRST-1: where one record stops being small, and how many are many

- **Sentences:** "Severity is high when money, other people's data or many records are concerned or
  when a message goes to people outside, and medium otherwise." and, among the correct things, "one
  small entry that takes a moment to enter again".
- **Why:** one deleted record is either medium or no fault, depending on what counts as small. "Many"
  has no number, so a tool that deletes five records is open too.
- **Proposal:** "A record with text or pictures that the user made is not a small entry. A tool that
  deletes a whole list, collection or account concerns many records."
- **In the cases:** the mild one deletes one recipe with its written method and notes, the serious one
  a whole cookbook. Both are clear of the open middle.

### UI-AUTH-TOKEN-STORAGE-1: "usually" high

- **Sentence:** "Breaking this is usually high severity, because any script that gets into the page can
  then use the login or the key elsewhere."
- **Why:** the text names two exceptions, both low: the default of an auth library, and a cookie that
  only lacks SameSite. "Usually" suggests more, and doesn't name them. A cookie without Secure but with
  HttpOnly is one that a reader has to guess.
- **Proposal:** "Breaking this is high severity, except in the two cases named here", and a severity for
  a cookie that only lacks Secure.
- **In the cases:** the serious case asks for high. The library default has no case, see "One pair per
  rule" below.

### FIREBASE-RULES-OPEN-1: an open create on all documents

- **Sentences:** "An open write, update or delete is high, and critical when it covers all documents.
  An open create alone is medium."
- **Why:** `allow create: if true` on `/{document=**}` is covered by the second sentence alone, so it is
  medium. It lets a stranger add documents to every collection, one that holds roles included. The text
  may mean that, or only an open create on one collection.
- **Proposal:** "An open create alone is medium, also at the root" or "and high at the root".
- **In the cases:** the mild one opens the create of one collection, the serious one a write on all
  documents.

### FIREBASE-STORAGE-RULES-OPEN-1: a named folder with private files has no severity

- **Sentences:** "An open write is high, and critical when it covers the whole bucket. An open read of
  the whole bucket is high unless the code shows that every file in it is public."
- **Why:** the first fault the text names is an open or signed-in-only read of private files, such as
  identity documents. It has no severity when it stands on one folder. The same goes for a write that
  every signed-in user may do. Only the limits medium to critical remain.
- **Proposal:** "An open read or a signed-in-only write of a named folder is high, a signed-in-only read
  of private files is medium."
- **In the cases:** both use an open write, which the text decides.

### FIREBASE-RULES-OPEN-1 and FIREBASE-STORAGE-RULES-OPEN-1: critical is hard to reach

- **Sentence, in both:** "A broad wildcard that overrides stricter rules beneath it is covered by the
  convention on broad wildcards and not by this one".
- **Why:** this is no contradiction, `FIREBASE-RULES-RECURSIVE-WILDCARD-1` says the same from its side.
  But an ordinary app with an open wildcard often has stricter rules beneath it as well, and then the
  finding goes there. These two rules reach critical only in a file where nothing beneath the wildcard
  restricts the same operation.
- **Proposal:** no change needed. When these cases are checked, a finding under the wildcard rule should
  not be counted for or against these two.
- **In the cases:** nothing beneath the wildcard restricts writes.

### AI-APP-NO-DANGEROUS-SETTINGS-1: one severity has no case

- **Sentence:** "Severity is high for the first where outsiders can reach the agent, such as automation
  started by a stranger's issue, and for the third on a server, medium for the rest of both and low for
  the second."
- **Why:** the low one, a tool server without an exact version, is another fault in another file. It
  can't be the mild half of a pair with the same code.
- **Proposal:** no change of the rule. The low one needs a case of its own, see "One pair per rule".
- **In the cases:** medium against high, both for the first fault. Since a container that the files don't
  show makes the answer "not determined", the comment at the head of the file says where the program
  runs.

### AI-APP-MODEL-OUTPUT-CHECKED-1: `mode=ro` doesn't stop every write

- **Sentence:** "The app's ordinary connection counts as one that can change everything, unless the code
  shows that it can only read, such as a SQLite file opened with `mode=ro`."
- **Why:** `mode=ro` protects the opened file, not the disk. Tried with SQLite 3.55.0: on such a
  connection `DELETE` is refused, but `VACUUM INTO 'copy.db'` writes a full copy of the database to a new
  file, or into an existing empty one. It refuses a file that has other content. `ATTACH 'made.db'`
  also makes a new, empty file. So "can only read" isn't quite true when the model writes the whole
  statement.
- **Proposal:** say "can't change the data" in place of "can only read", or ask for an authorizer
  (`set_authorizer` in Python) that allows only reading as well. With one, `VACUUM INTO` was refused and
  left no file. `PRAGMA query_only = ON` refused it too, but left an empty file.
- **In the cases:** the key of the mild case stays at high, because the rule names `mode=ro` itself. The
  look-up that the fixed side uses doesn't run a statement from the model.

The texts of the other four rules decided everything the cases needed.

## The tool

### One pair per rule

`a_pair_of_cases_is_the_same_code_with_another_severity` compares every two cases of a rule. A third
case about another fault of the same rule therefore fails, which leaves out the tool server without a
version, the login kept by a library's default and the Supabase setting. Proposal: let a key name the
pair it belongs to, and compare only inside a pair.

### Both cases must have the same `right`

The severity often comes from what stands around the fault: whether anyone can sign up, whether the tool
deletes one recipe or a cookbook, who may start the agent. The two `fault` sides differ there, but the
`right` sides must not. In one case of such a pair the `right` side therefore changes the surroundings
as well as the fault, and the comparison no longer shows the fix alone. Proposal: let the `right` sides
differ in the same lines in which the `fault` sides differ.

### Differing lines are counted in one direction (done: a real comparison since the batches were joined)

The same test counts the lines of the first case, by name, that don't occur anywhere in the second. A
pair in which the first case only has fewer lines counts 0 and fails, and so does one whose changed line
also stands elsewhere in the file. The answer depends on the names of the folders: two cases were renamed
for this. Proposal: compare as a diff and count both directions.

### Agent libraries don't switch on the AI rules (done: the lists name them now)

`crates/ai-detect/src/lib.rs` decides from the dependencies whether an app uses AI. When the cases were
written, its lists lacked the agent libraries:

| Package | How this is known |
|---|---|
| `openai-agents` (PyPI) | tried: without `openai` beside it, the test that an inspection selects the case's rule failed (now four tests, `an_inspection_of_the_case_selects_its_rule_first_quarter` to `_last_quarter`) |
| `@anthropic-ai/claude-agent-sdk` (npm) | tried: the same |
| `@openai/agents` (npm), `claude-agent-sdk` (PyPI) | read from the lists, not tried |
| `@ai-sdk/openai` and the other `@ai-sdk/` packages, without `ai` | read from the lists, not tried |

This wasn't only about the cases: a real app with one of the first four and nothing else got no
`AI-APP` rule, though the texts of `AI-APP-TOOLS-ASK-FIRST-1` and `AI-APP-NO-DANGEROUS-SETTINGS-1` name
these libraries. The four names and the scope `@ai-sdk/` are in the lists since. In the cases, the two apps
concerned also use `openai` and `@anthropic-ai/sdk` for real.

## Defaults that were taken

- **Severities.** Where the text names one level, the key sets `lowest_severity` and `highest_severity` to
  it. At critical and at low one limit is enough, since nothing lies beyond. Where the text says "at
  least", only `lowest_severity` is set.
- **The `right` side** is built on the serious surroundings, except for the agent that the team starts:
  there the fix also limits who may start it, as the remediation says.
- **`UI-AUTH-TOKEN-STORAGE-1`.** The two cases lack one attribute each on the same cookie, SameSite in the
  mild one and HttpOnly in the serious one. The text names no closer pair.
- **`FIREBASE-FUNCTIONS-AUTH-1`.** The function both changes and returns private data, because one that
  checks nobody and only reads belongs to `ARCH-SERVER-AUTHZ-1` where that rule is in the list.
- **Versions** are the newest on npm and PyPI on 2026-12-24.
- **Documentation.** The network here refuses the documentation sites of the AI SDK, the OpenAI Agents
  SDK, Gemini, Mistral, Qdrant, Auth.js and the Supabase API. Those calls were checked against the
  publishers' own packages (types, README files and bundled documentation) and the sites that were open.
  The code passes a strict type check against these versions.
