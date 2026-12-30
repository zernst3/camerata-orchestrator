Cloud review (AI tools and stored data, usable 0: measured)
Head: 7203015a5e20809330c4f7363c0950e6631beaba
VERDICT: none, this is the starting point

# AI tools and stored data: the start

Measured on ten real open source apps that no page of this repository names: six for the tools (four in
TypeScript or JavaScript, two of those with the package `ai`, one more in plain JavaScript, one in Python) and four
for stored data. Each case changes one thing in a copy of one app. The expected answers were written down before the
first run (SHA-256 of the list: `b370259e5b0eb35464be98c1117eabfbec7b99a3d3816ab857f6700b89b61829`).

| | Tools | Stored data | Both |
|---|---|---|---|
| Faults planted | 24 | 6 | 30 |
| Reported for certain | 0 | 0 | **0** |
| Can't tell, or only named in a note | 24 | 4 | 28 |
| Passed over without a word | 0 | 2 | **2** |
| Correct look-alikes | 17 | 6 | 23 |
| False reports on them | 0 | 0 | **0** |
| False reports on the unchanged apps | 0 | 0 | **0** |
| "Can't tell" on the unchanged apps | 41 in 6 apps (6.8 each) | 28 in 4 apps (7.0 each) | |

## The five points

1. No false report: holds, but nothing is reported for certain yet, so this says little.
2. 8 of 10 for certain: 0 of 30.
3. Fewer than two "can't tell" per app: 6.8 and 7.0. Three of the six tool apps have no "can't tell" only because no
   tool of theirs is read at all.
4. Coverage: the notes name the packages that are not read. Two gaps: see causes 2 and 6.
5. Time, two apps of 127,000 and 141,000 lines: tools about 2.0 s and 1.7 s, stored data about 2.6 s and 1.7 s. This is
   the number to compare with.

## Causes, most frequent first

1. **The package `ai` is not read.** Seven faults. Tools made in one file and used in another, tools that a function
   gives back, a tool without its own code whose code stands in a second table, the list of names that are active.
2. **Tools that one registering function takes in, one call for each (Python).** Four faults. No tool is described; one
   note says that a name is made while the app runs, at the place where all of them are called. The names, the
   descriptions and the code stand as plain values at each registering call.
3. **The arguments pass through code in between before a tool reads them**: a loop that also logs, counts or saves the
   call, then a function that picks by name. Every tool of such an app ends as "can't tell". Six faults. A place that
   only looks at the arguments does not change which ones a tool reads.
4. **Tools as a list of objects, each with its description and its code, looked up by name in a map made from the
   list.** Four faults.
5. **A list of descriptions that is joined from several lists and handed on through another module.** Three
   faults. Causes 3 and 5 meet in the same app.
6. **Stored data: what stands inside a value is not compared.** Two faults, passed over. The line for the whole run says
   that values are not looked at; nothing says it for the key.
7. **Stored data: a key that is only read, or only written, is a note and never a difference.** Four faults. A key that
   nobody writes any more is sometimes right (a reader that still looks under the old name): one of the look-alikes is
   of this kind and has to stay without a certain report.

## For the owner

Nothing.

## Where this is

This session may push only to `claude/laughing-gates-9m24gu`. Its reviews are there, not on `claude/usable-review-a`.

## An early look at the unfinished version, before the first marker

Not a review and no verdict: a measurement at `de569bdd0e050c5fc11259e3ee698559e7a67cba`, first set of apps.

| | Start | Early look |
|---|---|---|
| Tools: planted, reported for certain | 0 of 24 | 5 of 24 |
| Tools: planted, can't tell | 24 | 19 |
| Stored data: certain, only in a note, passed over (6 planted) | 0, 4, 2 | 0, 4, 2 |
| Correct look-alikes reported | 0 of 23 | 0 of 23 |
| False reports on the unchanged apps | 0 | 0 |
| Tools: can't tell on the unchanged apps | 41 in 6 apps | 75 in 6 apps (17, 20, 4, 2, 0, 32) |
| Stored data: can't tell on the unchanged apps | 28 in 4 apps | 28 in 4 apps |

The five certain ones are right, and each names the field or the tool that differs. They come from the package `ai`.
The "can't tell" went up because tools are read now that no line spoke of before. That is progress, not a step back.

**In four apps one single place stops nearly all tools.** 72 of the 75 come from four places:

1. **32, one app (Python):** the tools and their functions are found, but no call shows which parameter of the function
   gets the arguments. The class or function that holds the registered tool passes them on, once for all.
2. **20, one app:** the arguments go on in a loop that is not followed.
3. **16, one app:** the list of descriptions goes on through another module.
4. **4, one app:** the name of the called tool goes into a map that is made from the list of tools.
5. **3, two apps:** a tool without code whose code stands in another table; a description that takes a finished schema
   from a package; the arguments go to a list that only keeps a record of them.

**Stored data** has not moved yet: its two causes of the start (what stands inside a value; a key with one end) stay.

### The same look at `0855c83004424742f73b4ef3dc057dbe404c99f7`

Nothing changed on the first set: 5 of 24 for certain, 75 "can't tell" (17, 20, 4, 2, 0, 32), no false report. The
causes were taken up, but the real apps have a further turn in each of them, and one turn is enough to stop. In general
words, what a small test of the same cause may lack:

1. **32, tools taken in one by one (Python).** The registering call gets one object with name, description, schema and
   code by keyword. One function for all tools looks the object up by its name in a module-wide table, turns
   the arguments from a text into an object **only if they are a text**, checks that they are an object, and then calls the
   code that the object holds, with a context **first** and the arguments **second**.
2. **20, own form of a call.** A function per provider turns the answer of the model into the app's own list of
   calls, each with a name and the parsed arguments under **new field names**, and gives it back as one field of an
   object. A second function tries several providers and gives back what the first one answers. Only then a
   loop runs the calls.
3. **17, functions handed to a class.** The list of tools and the function that runs a tool both reach the class
   as **arguments of its constructor**, the list as a function that builds it. The loop calls them later through a
   field of a context object. The calls are first sorted into two lists (reading and writing).
4. **4, a list of objects with a map.** The name and the schema stand **one level down** in the object, beside
   the code, and the model gets only that inner part. Before the code runs, the name and the arguments also go to a
   `yield` and to a function that asks a person for consent.

### Stored data at `6a190bbb5909a0717c35eeba784ead1de8ef0e25`

A look without a marker, so no verdict. Tools have not changed: 5 of 24 for certain, 75 "can't tell".

| Stored data, first set | Start | This look |
|---|---|---|
| Planted, reported for certain | 0 of 6 | 2 of 6 |
| Only in a note | 4 | 4 |
| Passed over | 2 | 0 |
| Correct look-alikes reported | 0 of 6 | 0 of 6 |
| False reports on the unchanged apps | 0 | 0 |

What stands inside a value is compared now, and the two faults of that kind are certain. A second set of four apps says
that this is not yet enough: 0 of 8 for certain, 4 of them without a word. The causes, each with the smallest code that shows it:

**Correct code that is reported for certain.** Small made-up apps, six of twelve:

1. **Two keys that only share a file.** One is only read, the other only written, and nothing else holds them together:

   ```ts
   if (localStorage.getItem('debug') === '1') ...            // a developer sets it by hand
   localStorage.setItem('last_visit', String(Date.now()));   // another program reads it
   ```

   The same with a sign-in token that another page of the same address writes. The place alone is no proof. It belongs to
   what a person decides, or stays a note.
2. **An old field beside a field that nothing reads.** The value is `{ version: 2, items }` or `{ theme, savedAt }`, and the
   reader still takes over `coupon` or `colour` from values that an older version saved (`p.coupon ?? null`, or
   `if (old) return old`). Without `version` the check rightly says "worth knowing". The one unread field makes it a certain
   fault with a wrong partner. A date and a version number that nobody reads are the usual case. "The code does without it"
   should count here too, unless the two names are alike. The same for texts: `getItem('mode') === 'night'`, where only an
   older version wrote `night`.

**Faults that are passed over, or where the run says too much.**

3. **`.svelte` and `.vue` files are not read, and nothing says so.** An app with nothing but such files gives "0 keys" and no
   line about it. This breaks point 4 of the page. The script part can be read like any other file, and until then the
   coverage line has to name them.
4. **The key comes from a function with a parameter, and the app calls it.** Then the fields are no longer
   compared, and the run doesn't mention it. If only the reader is called with a plain text, that key counts as "with both ends" too:

   ```ts
   const key = (s: string) => `ui.${s}`;                      // load(s) and save(s, a) both use key(s)
   // in this file or another: load("a"), save(user.id, 1)
   ```

   Without the call the same fault is certain. Two of the eight.
5. **A key with a gap takes in every key with the same beginning.** The app keeps `'quiz_' + subject`. A key
   `quiz_side_collapsed` that is written and a key `quiz_collapsed` that is read then both count as "with both ends". The
   exact key should win, and what only fits a gap should be "can't tell", with that reason.
6. **One unreadable file anywhere takes away every certain report on a key.** Three of the apps have such a file: a
   source file with a single zero character inside a text (valid code), or a large file that is no code. The zero character
   needs no stop, and a file without any code can't hide a key. After taking out that one character the planted
   fault in that app was certain.
7. **Two keys alike in all but one word, where the shared words stand in many keys** (`app.lang` and `app.language`, or
   one word more at the end). They stay two notes. When each of the two lacks exactly the other end and no third key fits, the common
   beginning should not count against them.

**Smaller:** a lone `&` in the text of a page (`<h2>Notes & tasks</h2>`) and `import('./x').T['id']` in a type make the reader
call the file partly unreadable. Both are valid. 14 of 84 apps with pages have the first one, one of them in 50 files. The
certain reports survive it, but the coverage line fills up with files that were read well.

### A third set of apps at `6a190bbb5909a0717c35eeba784ead1de8ef0e25`

Four more apps with tools and three with stored data, not used before. The expected answers were written down before the first run. This is still no verdict, there is no marker yet.

| | Planted | Reported for certain | Can't tell | Passed over | False reports on look-alikes | Can't tell on the unchanged apps |
|---|---|---|---|---|---|---|
| AI tools | 16 | 3 | 13 | 0 | 0 of 9 | 0, 18, 0, 0 |
| Stored data | 7 | 5 | 2 | 0 | 2 of 6 | 0, 0, 0 |

No false report on the seven unchanged apps. Of the 13 tool faults under "can't tell", 10 are in the two apps where none of the planted tools is compared. There only one line says that the tools given through the package are not read. The slowest app took 3.2 seconds in a debug build.

What works: tools registered with a schema and a function are compared well, also when the schema is in another file. All three faults there are certain, and all 13 tools of that app agree unchanged.

Causes, checked again on small made-up code:

1. **The low level server of the official MCP package isn't read.** The app gives its list of tools to `setRequestHandler(ListToolsRequestSchema, ...)` and runs them in `setRequestHandler(CallToolRequestSchema, ...)`, with a `switch` or a chain of `if` on the name. The chain is often in a function of its own that the handler calls. Neither end is found, even when both are in one file. This is the largest cause in this set, 10 of 16.
2. **A second description of the same tool makes the whole tool "can't tell".** An app registers a tool with a schema, and describes it once more in the form of the model's own package, then passes the call on. With the registration alone, the fault is reported for certain. With the second description beside it, the same fault is "can't tell", and so is a tool where all three agree. The reason given is not true either: "code runs for every name that is not asked for". The function belongs to one registered name. Each description can be held against the schema of the registered tool, and that schema against the function.
3. **A typed template call is taken for damage.** ``sql<Row[]>`select ...` `` is ordinary TypeScript, and common with database packages. The file is then listed under "a part of the file could not be read". In one app this is the cause for 11 of its 12 files in that list; without the type in front of the text they are read. The cause of the twelfth is still open. As one unreadable file can turn a certain report into "can't tell", this costs reports elsewhere. It joins the lone `&` in the text of a page and `import('./x').T['id']`.
4. **Both false reports on stored data have causes already named above.** Two keys with no likeness are taken for a pair because they are in one file, one only read and the other only written. And an older field that is still accepted is paired with a new field that nobody reads.
5. **The two stored faults that aren't certain** are a key with a changing part, noted on one end only, and a key in an app with one large file that isn't read.

Later: with the model's own package, the coverage line says its tools are not read, although their descriptions were read.

### A short look at `b43e57e00ab414226b7e029d88c57d6ef68561c2` (descriptions that go on out of sight)

No verdict, there is no marker yet. In my three sets nothing changed: 14 of the 60 planted tool faults are reported for certain, no look-alike is reported wrongly, and the unchanged apps have as many "can't tell" as before (17, 20, 4, 2, 0, 32 in the first set). The step helps apps of another kind, as its description says.

**New false reports, reported for certain.** The new reading rests on the sentence that code which puts a field into a description, or takes one out, has to write the name of that field. That is not so when the code goes through all fields. All of these are correct, small made-up apps. The version before said "can't tell" for each, this one reports a certain fault:

1. A loop puts the same beginning in front of every field (`props["p_" + k] = props.pop(k)`), and the function takes the field with that beginning. The same in TypeScript with `Object.fromEntries(Object.entries(...).map(...))`.
2. The old and the new names stand in a list in another code file, which doesn't speak of tools itself. With the list in the same file the answer is still "can't tell", which is right.
3. The old and the new names come from a data file (`renames.json`).

Another spelling of all names (`box_color` for `boxColor`) goes to a person, as the page of the code says. That is no certain report, but it is still a question about a correct app.

What decides is the step that is on the way, not only the names in the files. If a step on the way writes to a field whose name is computed (a key that is not a fixed text, or an object built from the entries of another one), the names of that tool are open and stay "can't tell". A step that only copies, sorts, checks or sends on can go on being compared as written.

### A short look at `dcc3876ced38cb081fd2c7fd4fc234cb8d3b9202` (stored data: pages, places, files that aren't read)

No verdict, there is no marker yet. The counts for tools are the same as before, with the new false reports of `b43e57e00` still there. For stored data, all three sets together:

| Stored data | `b43e57e00` | Now |
|---|---|---|
| Planted faults | 21 | 21 |
| Reported for certain | 7 | 8 |
| Likely a fault, for a person | 0 | 1 |
| Can't tell, or a note on the key or field | 10 | 12 |
| Passed over, or lost in a general line | 4 | 0 |
| Correct look-alikes reported for certain | 2 of 17 | 0 of 17 |
| Reports and "can't tell" on the 11 unchanged apps | 0 | 0 |

**Solved:** pages in Svelte, Vue, Astro and HTML are read, keys that only share a file are a question and no report, an older field that is still accepted is a note, a typed template is no damage any more, and an exact key wins over one with a gap. The coverage line now says how many keys had their fields compared, and which not. This is a real gain. The second app of set 3 now has one certain report less, because there only the place holds the two keys together. That is right.

**What keeps the rest from being certain**, by general cause:

1. **A file that is no code still opens every key.** Three of the thirteen. Weights and indexes of a model (`.onnx`, `.q8`, or a file without an ending) are too large or no text, and count as if a key might stand in them. `.wasm` and `.DS_Store` don't. A list of endings will always miss some. The content decides better: a file with many zero signs is no source text, whatever its name is.
2. **Reader and writer in one function.** That is the usual form of a React component or hook:

   ```tsx
   const [s, set] = useState(() => localStorage.getItem('list_sort_method') ?? 'x');
   useEffect(() => { localStorage.setItem('list_sort', s); }, [s]);
   ```

   The two become two notes. With the same two lines in two functions, the fault is certain. The rule means a reader that looks under an old name after the new one. That needs two **reads** (or a read and a removal) in one function. One read and one write are no sign of it.
3. **Two keys with a changing part and one other word** (`visit.{}` read, `session.{}` written, the same value put in): two notes. Set side by side as one question for a person they would be much easier to see.
4. **Fields that the code can do without** (`?? 'x'`) are "worth knowing" and never a report. Two of the thirteen. This is a decision and no mistake: see below.

**Correct apps that are still reported for certain.** All made up, all the same in the version before:

1. **A key with one more word is another key**, when each has its other end in another program:

   ```ts
   Cookies.get('session');                     // set by the login server
   Cookies.set('session_hint', '1');           // read by the page of another team
   localStorage.getItem('debug') === '1';      // set by hand
   localStorage.setItem('debug-log', text);    // read by a tool
   ```

   `access_token` with `access_token_seen`, and `app.lang` with a list `app.langs`, are the same. When one word is added, the names alone don't prove a fault. What `holds_the_same` already looks at could decide: the same fields or the same texts make it certain, otherwise it is for a person. The spelling cases (`cart-items` and `cartItems`) can stay certain.
2. **An old form of the value that the code asks for first.** `if (p.v === 2) return p.name; return p.title;` and `if ('title' in p) return p.title; return p.label;`. Both read the old field only for a value that an older version stored. A read behind a condition on the same value should be a note, as with `p.label ?? p.title`.

**For the owner:** a field that nothing writes, where the code goes on with a default, loses what the person had stored without any error. Today it is a note. (A) Leave it, and count such faults as "can't tell". (B) Make it a question for a person when a field of the same value is written and nothing reads it. In my sets B brings two more faults to a person, and also one look-alike.

## A short look at `9db01b867b09ad49110e929862dc56844c834bc5` (AI tools: steps that rename every field)

No verdict, no marker yet. One step, about a cause that I had published. **It is solved:** the correct apps where a loop puts the
same beginning in front of every field, or a list in another code or JSON file gives the new names, are now "can't tell"
with the line of the step. No fault became uncertain by it, and a plain sorting step doesn't open anything.

| AI tools, all three sets | Before | Now |
|---|---|---|
| Planted faults | 60 | 60 |
| Reported for certain | 14 | 14 |
| Correct look-alikes reported | 0 of 38 | 0 of 38 |
| False reports on 15 unchanged apps | 0 | 0 |
| Can't tell on the 15 unchanged apps | 104 (6.9 per app) | 104 (6.9 per app) |

**The distance to the page is in another place.** 14 of 60 is far from 8 of 10, and 6.9 "can't tell" is far from two. Seven of the 15 apps have
all 104 points. The two causes that count most are the ones I have named before: the low-level server of the
official MCP package isn't read, and a second description of the same tool makes the first one uncertain with a reason that isn't true.
The next step should go there.

**What is left of the renaming**, all made up, all reported for certain in the version before too. In each, one other
field keeps its name, and that counts as the proof that no rule renames. For a rule with a condition or a list it is none:

```python
for old, new in load().items():           # the list is in a file that a setting names, or in a .txt or .csv file
    if old in props: props[new] = props.pop(old)
props[k.replace("our", "or")] = props.pop(k)      # changes `colour`, leaves `size`
```

When the list behind a step isn't found, or the new name is made by a function that may leave some names as they are,
the step has not been understood, and the tool should stay "can't tell". When the list is found and doesn't have the name,
a certain report is right, and it is given today.

## A short look at `4eff1831c0e27536de715304582f21cdb1838e3d` (protocol servers, tools described twice, stored data)

No verdict, no marker yet. This is the largest step so far. Same three sets and the same unchanged apps.

| | Before | Now |
|---|---|---|
| **AI tools:** planted faults | 60 | 60 |
| Reported for certain | 14 | **21** |
| For a person to decide | 0 | 1 |
| Can't tell | 46 | 37 |
| Passed over without a word | 0 | **1** |
| Correct look-alikes reported | 0 of 38 | 0 of 38 |
| False reports on 15 unchanged apps | 0 | 0 |
| Tools found to agree on these apps | 52 | **118** |
| Can't tell on these apps | 104 (6.9 per app) | 127 (8.5 per app) |
| **Stored data:** planted faults | 21 | 21 |
| Reported for certain | 8 | **10** |
| For a person to decide | 1 | 4 |
| Can't tell, or a note | 12 | 7 |
| Correct look-alikes reported for certain | 0 of 17 | 0 of 17 |
| Reports and "can't tell" on 11 unchanged apps | 0 and 0 | 0 and 0 |

**Good:** the low-level server of the protocol package is read: three unchanged apps and half of a fourth, which only the coverage line named, are now compared with
no false report. "Can't tell" rises only because one of them has 23 such tools. In stored data all my
made-up look-alikes with one word more, and those that read an older form, no longer give a certain report. Files that hold data and no
code don't open keys any more.

### Must be mended

1. **Stored data takes 2.5 to 19 times as long.** Measured three times on five apps, the machine otherwise idle: 2.5 to 48 seconds, 2.7 to 12, 3.1 to 15, 2.9 to
   7.5, 0.5 to 2.3. The app of 87,000 lines goes from 2.7 to 12 seconds, so point 5 of the page doesn't hold. The cause is certain: with the new step
   that follows a value through the names of a page (`held`) switched off, the times are the old ones, and on the two apps where I compared it the answer is the same to the letter. It walks the
   whole file for every use of a key, and once more for every call inside that walk. Collect the names and the setters of a file
   once and keep them. Or ask only for the pairs of keys that `holds_the_same` really has to decide.
2. **A type that differs is passed over without a word.** The description says `"string"`, the zod schema that the server checks the
   arguments with says `z.boolean()`. Every call with a text is refused. The tool is counted as "agree". Before, the coverage line said that the
   package isn't read, so a person knew. Either compare the types of the two schemas, or say that only names were compared.

### What makes the 127 points: seven apps, eight causes

All examples are made up. The first five make 101 of the 127 points.

| Points | Cause | Form |
|---|---|---|
| 32 | A handler `(ctx, args: dict)` stands in a registry, and the one place that runs it is in another file | `tool = REGISTRY.get(name)`, then `await tool.run(ctx, args)` |
| 20 | The calls are first brought into a form of the app's own | `calls.map(c => ({ id: c.id, name: c.function.name, args: JSON.parse(c.function.arguments) }))` |
| 18 | The code behind each `case` calls a small shared helper first, and that helper is taken for code that runs for every name. The reason isn't true | `case "add": return add(args.title, token)`, and in `add`: `const api = client(token)` |
| 17 | The whole call goes into a list that is worked through later, and 3 descriptions come out of a function that is handed over | `if (reads(name)) later.push(call); ... await Promise.all(later.map(run))` |
| 14 | A helper reads one key by its name, and the name stands at the call | `const v = args[key]` in `text(args, "title")` |
| 9 | All values or all names are only looked at, with no name of a field | a walk that hides secrets (`value.trim()`), `Object.keys(args).some(...)` |
| 11 | The raw text is searched when it can't be parsed, and a table holds the description beside the function | `re.search(..., raw)` after a failed `json.loads`; `{"spec": SPEC, "fn": run}` |
| 6 | A map by name made from the list of the tools, and tools that hold no code | `new Map(TOOLS.map(t => [t.spec.name, t]))` |

None of these hides a fault by itself. Looking at the raw text, walking over all values, `trim` and `Object.keys` read no named
field, so they may be passed. The planted faults show the same picture: 30 of the 37 open ones are in these seven apps.

**Rename steps:** four of my made-up correct apps are still reported for certain (a list in a file named by a setting, in `.txt` or
in `.csv`, and a `replace` inside the name). Nothing has changed there since the last look.

## A short look at `9c78209affc15a1beba8badaf03f0a853f0465d2` (forms of the app's own, kept functions, tables made from a list)

No verdict, no marker yet. The same three sets and the same unchanged apps. The step in between, `6d51244a3`, changed none of the numbers.

| | `4eff1831c` | `9c78209af` |
|---|---|---|
| **AI tools:** planted faults | 60 | 60 |
| Reported for certain | 21 | **27** |
| For a person to decide | 1 | 1 |
| Can't tell | 37 | 29 |
| Passed over without a word | 1 | **3** |
| Correct look-alikes reported | 0 of 38 | 0 of 38 |
| False reports on 15 unchanged apps | 0 | 0 |
| Tools found to agree on these apps | 118 | **142** |
| Can't tell on these apps | 127 (8.5 per app) | **103 (6.9 per app)** |
| **Stored data** | | the same, and just as slow (2.5 to 47 seconds in the worst app) |

**Good:** two whole apps that were open are now compared, 24 tools, with no false report. All six new certain reports are right. In my made-up
apps a wrong field is found through a kept function, a setter, a `Map` and an `Object.fromEntries` made from a list, and a
wrapper that is given in place of the function is followed.

### Must be mended

1. **A field that the code insists on is passed over when the model may leave it out.** The two new silent faults. They were hidden behind "can't
   tell" before, now the tool counts as "agree":

   ```ts
   const text = (v: unknown, name: string): string => { if (typeof v !== "string") throw new Error(name); return v; };
   run({ title, body }) { return save(title, text(body, "body")); }        // the description: body isn't required, or is an "object"
   ```

   It isn't the helper alone. `if (!input.body) throw ...`, `if (typeof input.body !== "string") throw ...` and `if (!input.body) return { error }` in the
   tool itself are passed over in the same way, and were so before this step, for a field that isn't required and for one with a type that is always refused.
   `input.body.trim()` is found. A type that is always refused is a certain fault. A field that the description calls optional and the code
   refuses to do without is at least one for a person. Counting it as "agree" is the one answer that is wrong.
2. **What is changed after it was made still counts as it was.** Correct made-up apps, "can't tell" before and now reported falsely for certain:
   - one entry of a table made from a list is replaced: `BY_NAME.save = {...}`, `BY_NAME["save"] = {...}`, `Object.assign(BY_NAME, {...})`, `BY_NAME.set(...)` in
     another file, or `LIST[0] = {...}` before the table is made;
   - the arguments change inside the app's own form of a call: `call.params.label = call.params.tag`, or `call.params = { ...call.params, label }`;
   - a kept function is replaced from outside: `agent.runTool = wrapped`, in Python also `setattr(agent, "run_tool", wrapped)`.

   In Python the same change in a dataclass (`call.params["label"] = ...`, `.update(...)`) is reported falsely too, and already was before this step. For tables only
   `set`, `add`, `push`, `unshift` and `splice` in the same file are looked for. An assignment to the thing, to a member of it or to an entry has to count too, in every file
   that may get it. "Can't tell" is enough there.
3. **The place in the report is one where the name doesn't stand.** `({ id_wrong }) => shop.pass(user, id_wrong)`: before, the report named this line. Now it
   names a line inside `pass(user, itemId)` in another file, which has no `id_wrong` and is right. A person who opens it finds nothing. Two more
   reports have moved into the inner function in the same way, but there the name does stand on the line. Name the line where the field is taken out of the arguments, and the other one at most beside it.

**Small:** an app's own function that gives back its argument unchanged (`const same = (w) => w`, `case "find": return same(input.words)`) makes `words` count as read by
every tool. So a fault in another tool with a field of that name is passed over, and a note says that another tool reads `words`, which isn't true. It
was so from the start.

**Still open from the look before:** the time of stored data, a type that differs between two schemas (the third silent fault), and the four
rename steps that are reported for certain. In the unchanged apps, 32 points come from the registry that is run in another file, 18 from the small
shared helper that is taken for code that runs for every name, and 14 and 3 from the list that is worked through later. These three make 67 of the 103.

## A short look at `ba741bc9398ae3f7d3ff0e5c801986ffd730d6ac` (a schema that refuses what the model is told)

No verdict, no marker yet. The same three sets and the same unchanged apps.

| | `9c78209af` | `ba741bc93` |
|---|---|---|
| **AI tools:** planted faults | 60 | 60 |
| Reported for certain | 27 | **28** |
| For a person to decide | 1 | 1 |
| Can't tell | 29 | 29 |
| Passed over without a word | 3 | **2** |
| Correct look-alikes reported | 0 of 38 | 0 of 38 |
| False reports on 15 unchanged apps | 0 | 0 |
| Tools found to agree, can't tell on these apps | 142, 103 (6.9 per app) | the same |
| **Stored data** | 155 agree, 0 of the rest | the same |
| Time of stored data, worst app | 45 s | **3.2 s** |

**Good:** the time of stored data is mended. A type or a value that the schema in the code refuses is found, in TypeScript and in Python, and in 78
made-up forms of such a schema (preprocess, union, coerce, transform, default, omit, a value changed before the check, validators) almost all
correct ones stay quiet. The report names the right line.

### Must be mended

1. **A check whose refusal the code survives counts as a refusal.** Correct made-up tools, "agree" before and now reported falsely for certain:
   - `const r = S.safeParse(input); const a = r.success ? r.data : input;`
   - `const r = S.safeParse(input); if (!r.success) console.warn("odd");` and then `input` is used;
   - `try { S.parse(input) ... } catch { ...the old form of the arguments... }`, in Python `try: Args(**args) except ValidationError:` with a warning or another way;
   - `z.number().catch(1)` and `z.enum([...]).catch("a")`, which never refuse.

   With `safeParse` the check refuses only where the way without success ends (`throw`, `return`). In a `try` it does only where the `catch` ends or
   gives an error back. If that isn't clear, "can't tell" is right.
2. In Python, a validator under another name (`from pydantic import BeforeValidator as Before`) isn't seen, and the tool is reported falsely. Rare, but
   the imports are read anyway.

**Later:** `z.nativeEnum` and a Python `Enum` class with fewer values than the description are passed over; `S.required()` is "can't tell".

**Still open from the look before, unchanged:** the field that the code insists on by hand (`if (!input.body) throw`, both remaining silent faults), what is
changed after it was made, and the four rename steps. Most of the way to 80 of 100 is in the 29 "can't tell". On the unchanged apps, three causes make 67 of
the 103 points: the registry that is run in another file (32), the small shared helper that is taken for code that runs for every name (18), and the list
that is worked through later (17). **These three would help more than any further form of a schema.**

## A short look at `14095f8c49cb13a52034bb670b17a93e8c91fe50`

No marker yet, so no verdict. The step does what it says: the five forms of a renamed field that went by
a list or a function nobody shows, reported falsely before, are "can't tell" now, with the true reason.
Nothing is lost by it: the three sets are the same as before (28 of 60 for certain, 29 can't tell, 2
passed over, 0 of 38 look-alikes), and so are the unchanged apps (142 agree, 103 can't tell, 6.9 per app)
and the stored data (155 agree, 0 can't tell).

The must-fixes of the last look are still open: a check whose refusal is survived counts as a refusal
(`safeParse` with a fallback or only a warning, `try` and `catch`, `.catch()`), and a `BeforeValidator`
that is imported under another name.

**The way to the third point is still long, and it doesn't lead over single forms.** Of the 103 open points, 67 come from
three causes: the list of tools is run in another file (32), a helper that several tools share (18), and a
list that is worked through later (17). Please take these next; each further rare form wins one or two.

## A short look at `fc21c8832e511a08006eb813045cba96b778819d`

No marker yet, so no verdict. Three commits since the last look. **Nothing is passed over any more in the
three sets, and all must-fixes of the last looks but two are done.**

| | `14095f8c4` | `fc21c8832` |
|---|---|---|
| Planted faults in the tools, three sets | 60 | 60 |
| Reported for certain | 28 | **29** |
| For a person to decide | 1 | 2 |
| Can't tell | 29 | 29 |
| Passed over | 2 | **0** |
| Correct look-alikes reported | 0 of 38 | 0 of 38 |
| Can't tell on the 15 unchanged apps | 103 (6.9 per app) | the same |
| Stored data on the unchanged apps | 155 agree, 0 can't tell | the same |

**Good, checked with my own forms:** a check whose refusal the code survives is "can't tell" with the true
reason (fallback, warning, `try` and `catch`, in Python too), and `.catch()` in the schema is none; a table of functions that is
changed later, in whatever file (seven forms); a method replaced from outside; a dataclass that gets another value; a field the code
insists on by hand (28 forms in TypeScript, 19 in Python: no false report for certain).

### Must be fixed

1. **A false report is left where the app's own form of a call changes:** `call.params.label = ...` and
   `call.params = { ...call.params, label }` in TypeScript. In Python the same is "can't tell" now.
2. **A schema that only looks:** a function that parses the arguments in `try`, logs what it finds and gives
   nothing back (`audit(input); return save(input.text, input.tag)`) still counts as a refusal.
3. **`BeforeValidator` that is imported under another name** (from the last two looks).
4. **The new rule passes over common ways to insist**, without a word. In both languages, a value that may be missing but not be of
   another kind, where the model is told another kind: `if (x !== undefined && typeof x !== "string") throw`, `if x is not None and not isinstance(x, str): raise`.
   In Python also `if "tag" not in args: raise`, the same in a loop over the needed names, and `assert args.get("tag")`. In
   TypeScript `!Number.isFinite(x)` for a text. A yes or no that is refused when it is `false` (`if (!args.force) throw`) is a fault of its own kind: the model can't say no.

### Later

- An error that is thrown and caught in the same `try`, where the `catch` puts a value in, asks a person for nothing.
  So does `if (x === "") throw`: a field that is missing goes through.
- An enum of the language with fewer values than the description (`nativeEnum`, Python `Enum`) is still passed over.

### What decides about the third point

103 open points, the same as in the last three looks. 67 of them have three causes, which the look before
last names: a registry that is run in another file (32), a small helper that several tools share (18), a list that is worked
through later (17). All the work since then went into rare forms and into false reports. That was right for the first point of the
page, and it is nearly done. **Now these three causes are the way to fewer than two per app.** They also decide about the
second point: 16 of the 29 planted faults that are open stand behind one single call in each app, where the arguments of every tool go
to something "which is not read". One such place that gets read wins all faults of that app at once.

## The same step `fc21c8832e511a08006eb813045cba96b778819d` on new apps that nobody had run

There is no newer step, so I ran the planted faults of my newest apps now, to have the causes with you in time. The expected
answers were written down before. Two apps are for the tools, two for the stored data.

| New apps | AI tools | Stored data |
|---|---|---|
| Planted faults | 14 | 7 |
| Reported for certain | 8 | 4 |
| For a person | 1 | 0 |
| Can't tell, or a note that names the place | 5 | 3 |
| Passed over | 0 | 0 |
| Correct look-alikes reported | 0 of 8 | 0 of 6 |
| Unchanged: agree / can't tell | 56 / 13 | nothing false |

One of the two apps for the tools is right everywhere: 41 tools agree, nothing is open, and of its 6 faults 5 are certain and 1 is a note, which is right,
because the code can do without the field. The other app has all 13 open points, and **12 of them are one cause**:

1. **A tool that hands out its own description.** A class has `name`, `description`, `parameters` and `execute`, and beside them
   a method like `toToolDefinition() { return { type: "function", function: { name: this.name, description: this.description, parameters: this.parameters } } }`.
   The tool itself is compared and agrees, and then the method counts as a *second* tool, whose "description goes on in a way that is not
   followed". It is the same one: `this.parameters` is the field above it. With an object in place of the class it works already, and with
   the method in a base class as well. A certain fault is then reported and called "can't tell" at the same time.
2. **The fields set in the constructor.** `readonly parameters;` and `this.parameters = { ... }` in the constructor: the description isn't found
   at all, only the point of cause 1 stands there. Two of the planted faults are open for this reason.
3. **A getter:** `get parameters() { return { ... }; }`. Nothing is said about this tool, neither compared nor "can't tell". A tool with
   a name, a description and code that runs it has to stand in one of the two.
4. **A function that makes a tool from a small spec:** `make({ name: "read_file", description: "..." })` returns the object with `name: spec.name`. The
   name stands in the call. Now it is "the name of a tool is made while the app runs". One planted fault is behind it.

Causes 1 and 2 alone would bring this app from 13 open points to 1, and the class form is common in agents that people write themselves. Together with the
three causes of my last look (a registry in another file, a shared helper that calls the tool, a list that is worked through later) this is what stands
between the check and point 3.

## A look at the step `ba6021eddde7df6a23a7c2b95f80d88ae22b67dc`

The forms it is about work: a helper that gets the name of the field, a loop over needed names, a constant, texts that are trimmed in a loop.
No verdict, there is no marker.

| | `fc21c8832` | `ba6021edd` |
|---|---|---|
| Older apps, 60 planted faults: certain / for a person / can't tell or noted | 29 / 2 / 29 | 29 / 2 / 29 |
| New apps, 14 planted faults: certain / for a person / can't tell or noted | 8 / 1 / 5 | 8 / 1 / 5 |
| Correct look-alikes reported | 0 of 46 | 0 of 46 |
| Unchanged older apps: agree / can't tell | 142 / 103 | 144 / 101 (6.7 per app) |
| Unchanged apps: untrue "Likely a fault, for a person to check" | 0 | **3** |

Two of the open planted faults now have a better text (a field that "the code reads, which the description does not have"). The
number of certain ones stays, because the same calls also go through one more place that isn't read.

### Must be fixed

1. **New in this step: "Likely a fault ... never reads it" about a field that is read.** Three tools of one unchanged app. Their branch
   calls a small function that stands inside the same function and takes no arguments:
   `const ref = () => { if (typeof args.path !== "string") throw ...; return args.path.trim(); };` and further down
   `if (name === "read_file") return read(ref());`. The function sees `args` from outside. What it reads counts for every branch that calls
   it. Before this step an open point stood over it, so nobody saw it. When *no* branch uses `args` directly, the text is "the code asks
   for the name and never uses the arguments", which is untrue for the same reason, and a wrong name inside such a function is lost behind it.
2. The same with an inner function that gets the name: `const text = (key) => String(args[key] ?? "")` and `text("path")`. The step reads
   such a helper when `args` is handed to it, and not when it sees `args` from outside. The second way is the more usual one inside
   one long function.
3. Still open from the last looks: a tool's own form of the call that is changed before it runs is a false report (`call.params.label = ...`,
   `call.params = {...}`), a schema that only watches, a `BeforeValidator` imported under another name.

### Next, by what it brings

- One more unread place now holds 17 points of one app: the arguments go into a list of values that the program takes out of its logs
  (`out.add(value)` in a walk over all of them). It asks the names
  only by a pattern, to find what is secret, so it uses no field for the tool. That can be said beside the tool, as a note, and the rest compared.
- After that come the class forms and the registry in another file from the looks above.
