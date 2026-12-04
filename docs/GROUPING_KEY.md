# Key to the grouping words

This page explains every word the inspection uses for a group of things: what it is, what it holds
and what holds it. It describes the engine as it works today. The client package's glossary
(`docs/CLIENT_PACKAGE.md`) defines each word in one line; this page shows how they fit together.
`docs/TECHNICAL.md` section 6l has the code behind each step.

Each entry gives the client word first, exactly as the workbook prints it, then the word the code
uses when the two differ. One word names one thing (#614).

## The short version

- The finder reports **finder problems**. The engine stores each one as **rows**, one row for each
  rule at each place.
- Rows at the same file and line form a **Place**. The row that heads the place is the **Problem**
  the client reads.
- When the engine merges the same problem found at several places, the Problem keeps one main place
  (its Primary row) and lists the other places under **Also found at**.
- Rows of one rule that share one cause form a **Rule group**.
- Rule groups that are one change form a **Fix**. A Fix sits in one repo.
- A **Task** covers one or more Fixes. The client plans work by Task: one ticket each.
- Rule groups sit under a **Rule**. Rules sit under an **Area**.
- A reviewer **decision** is stored on a row. A decision made on a group is copied to each row in it.

## Code word to client word

| Client word | Code word | Where the client reads it |
|---|---|---|
| source row | finding, site, row (`Finding`) | All source rows |
| Row id | site key (`site_key`, `site_id`) | the technical columns |
| Primary (a Row role) | a row of its own, not a line behind another | All source rows |
| Collapsed source | `flagged_by` | All source rows |
| Place | place, `place:<id>` (`PlaceNode`) | the File and Line columns; every Places count |
| Problem | the row that heads a place (the carrier) | All problems |
| Also matches | a carried row | All problems |
| Also found at | the places merged into a row (`also_locations`) | All problems; Your conventions |
| Also found, Also affected, Also flagged here (Row roles) | a merged place (`MergedLocation`); Also affected is one marked `consequence` | All source rows |
| Rule group | sub-group, `sub:<rule>/<n>` (`Subgroup`) | How problems were grouped |
| Fix | cause, `fix:<id>` (`FixNode`) | Fix plan |
| Task | `TaskFacts` | Tasks; the tickets file |
| Rule | rule node, `rule:<id>` | Rules checked; the Rule and Rules columns |
| Area | category, `cat:<id>` | the Area columns; the scorecard |
| Pattern | a cell of `PatternsAcrossServices` | Patterns across services |
| Convention | convention observed | Your conventions |
| Departure | deviation | Departures |
| Decision so far | disposition | All problems; Needs a decision |

Two code words are not client words at all. The **finder problem** is the finder's own unit. The
**first row** of a rule group (`group_role` `Primary` in the code) is the row that best stands for the
group; the client never sees it named. "Primary" in the client package is only a Row role.

## The words

### Row

- **Client word:** source row (the All source rows sheet). **Code words:** finding, site, row.
- **What it is:** one rule broken at one place in one file. It is the smallest thing the engine tracks,
  and none is ever dropped: a row merged into another stays listed as one of that row's places.
- **Its id:** the site key, which the workbook prints as **Row id**. It is made from the repo, the
  file, the rule and the code seen. It does not hold the line number, so it survives a new inspection
  after the code moves. Two rules broken on one line are two rows with two Row ids, at one place.
- **Row role:** on All source rows, a line is a row of its own (**Primary**) or a line behind one: a
  Collapsed source, Also found, Also affected or Also flagged here (see Row roles below). A line
  behind a row carries that row's Row id.

### Collapsed source

- **Client word:** Collapsed source (a Row role on All source rows). **Code word:** `flagged_by`.
- **What it is:** a row that was folded into another row because the two were the same finding from
  two sources, for example a tool and the model at the same spot. The surviving row keeps a note of
  each one.

### Row roles

The Row role column of All source rows says why each line is there. Every problem has one Primary
line, then one line for each source or place behind it, in this order:

- **Primary:** the problem's own row, at its main place.
- **Collapsed source** (code: `flagged_by`): the same finding from a second source at the same spot.
- **Also found** (code: a merged place that is not a consequence): the same problem found at another
  place. It needs the same change there too. These places are listed under **Also found at** on All
  problems.
- **Also affected** (code: a merged place marked `consequence`): a place that shows the effect of the
  problem but has no code of its own to change. Fixing the main place clears it.
- **Also flagged here** (code: a merged row at a place already named): another rule's row merged at
  the problem's own place, or at one of its other places.

### Place

- **Client word:** Place. **Code words:** place, `place:<id>`.
- **What it is:** one file and line, or one whole file, in one repo. Every row at that exact spot
  belongs to the place.
- **What it holds:** one or more rows, from one or more rules. One row heads the place (code:
  carrier). The others are carried and show on it as **Also matches**.
- **Whole files:** a problem with the whole file is at a place of its own: line 0 of that file.

### Problem

- **Client word:** Problem. **Code word:** the row that heads a place.
- **What it is:** what was found, named at one main place: the place of its Primary row. The All
  problems sheet lists every problem once and names every rule broken at its main place.
- **Merged problems:** the merge pass can find that rows at several places are the same problem (its
  cause reads "one thing found at several places"). It keeps one row as the Primary and merges the
  others into it. The problem is still listed once, at its main place, and the other places are
  listed under **Also found at**. On All source rows each of them keeps a line of its own, with the
  Row role Also found, Also affected or Also flagged here.
- **Finder problem:** the finder uses the word for one thing that is wrong, together with every place
  it was seen. One finder problem with three places becomes three rows, and so three client problems
  that share one Rule group.

### Rule group

- **Client word:** Rule group. **Code words:** sub-group, subgroup, `sub:<rule>/<n>`.
- **What it is:** the rows of one rule that share one cause.
- **Who makes it:** the engine makes a first pass with fixed tests. Then a model, the group reviewer,
  reads all the rows of each rule together and sorts them by cause. It may keep, merge or split the
  first pass's groups.
- **What holds it:** exactly one Rule. Every row is in exactly one Rule group.
- **Not to be confused with:** a rule and all its rows. That is a **Rule** (code: rule node). The group
  reviewer reads one rule at a time and makes the Rule groups inside it.

### Fix

- **Client word:** Fix. **Code words:** Fix, cause, `fix:<id>`.
- **What it is:** one cause and one change that clears a whole set of problems in one repo.
- **What it holds:** one or more Rule groups, which may be of different rules. Two Rule groups join one
  Fix when they cover the same places, or when the places of one sit inside the places of the other.
  That is how six rules that all flag one committed secret become one Fix. Partial overlap never joins
  them.
- **One repo:** when a Rule group has rows in two repos, its Fix is split into one Fix for each repo.
  Each names the others in **Same change in**.
- **One upgrade:** a dependency Fix is one package upgrade. It never joins another Rule group.
- **Where the client meets it:** the Fix plan sheet has one row for each Fix.

### Task

- **Client word:** Task. **Code word:** `TaskFacts`.
- **What it is:** one thing a developer needs to do. It covers one or more Fixes and is one ticket in
  the tickets file.
- **How Fixes become Tasks:** the dependency upgrades of one repo are one Task; the tool-fixable lint
  of one repo and one tool is one Task; two or more Fixes with the same main rule are one Task, in one
  repo or in several;
  any other Fix is a Task of its own. `docs/CLIENT_PACKAGE.md` gives the rules in full.

### Rule

- **Client word:** Rule. **Code word:** rule node, `rule:<id>`.
- **What it is:** one thing the inspection looked for. It holds every Rule group of that rule.

### Area

- **Client word:** Area. **Code word:** category, `cat:<id>`.
- **What it is:** the part of the system a rule belongs to, such as security or testing. It holds
  rules.

### Patterns across services

- **Client word:** Patterns across services. One cell is a **Pattern**.
- **What it is:** a table with one line for each rule and one column for each repo, for a project of
  several repos. Each cell says how that service follows that rule: violated in some places, clean, not
  applicable or not reviewed. A rule has a line only when it is violated in one repo and clean in
  another.
- **How it relates:** it groups nothing. It is an observation built from the rows, it has no severity
  and it is in no count. It is the only place the package compares one repo with another.
- **Not to be confused with:** the group reviewer, the model step that makes Rule groups. "Pattern"
  means a cell of this table and nothing else.

### Convention, option and split

- **Client words:** Convention, Departure, Alternative applied. **Code words:** convention, option,
  split rule, standard ruling.
- **What it is:** some rules have several accepted ways to do a thing. Each way is an option. For each
  repo and each such rule the engine records which options the code uses and how often.
- **Convention:** the code mostly uses one option. Places that use another are Departures.
- **Split:** the code has no single habit. The rule is split between options. The reviewer must rule on
  it once for that repo: accept one option as the convention, or leave the choice to the client.
- **How it relates:** a split is decided for a rule in a repo, never for a row.

### Decision

- **Client words:** Reviewer decisions, Decision so far, Reviewed in person, Reviewed with others like
  it. **Code words:** decision, scope, site, node.
- **What it is:** what the reviewer ruled: confirmed, ignored, false positive (the client reads Ruled
  out), tech debt or merged into another row. Changing a row's severity by hand is also a decision.
- **Where it is stored:** on a row, under its site key. Always.
- **A decision on a group:** the reviewer can decide a Place, a Rule group, a Fix, a Rule or an Area in
  one act. The engine writes one record for the group and one copy on each row it covers.
- **Critical and unsure rows:** a decision on a Fix or a Rule group covers them, because the reviewer
  is shown each of them with the group first. A decision on a Rule, an Area or a Place never counts for
  them.
- **What a group decision leaves out:** a row another check holds (unverified evidence, for one), a
  critical or unsure row that does not share its group's cause (an outlier) and a row the reviewer
  decided on its own, which keeps its own decision. Each of those needs a decision made on that row.
- **Needs a decision:** on the client sheet this means a problem a reviewer must rule on before the
  client acts. It is a class of problem, not the same list as the rows the export waits for.

## How the pieces fit

```mermaid
flowchart TD
    subgraph FIND["1. Finding"]
        FP["Finder problem<br/>one thing wrong, with its places"]
        TOOL["Tool and dependency checks"]
    end

    subgraph ROWS["2. Rows"]
        ROW["Row (code: finding, site)<br/>one rule at one place"]
        COL["Collapsed source<br/>same finding from a second source"]
    end

    subgraph GROUPS["3. Grouping"]
        PLACE["Place<br/>all rows at one file and line"]
        PROB["Problem<br/>the row that heads a place"]
        RG["Rule group (code: sub-group)<br/>rows of one rule with one cause"]
        FIX["Fix<br/>rule groups that are one change, in one repo"]
        TASK["Task<br/>one or more Fixes, one ticket"]
        RULE["Rule"]
        AREA["Area (code: category)"]
    end

    subgraph REVIEW["4. Review"]
        DEC["Decision<br/>stored on each row"]
        SPLIT["Split rule ruling<br/>one for each repo and rule"]
    end

    subgraph PACKAGE["5. Client package"]
        TASKS["Tasks and tickets<br/>one line for each Task"]
        PLAN["Fix plan<br/>one line for each Fix"]
        ALLP["All problems<br/>one line for each Problem"]
        ASR["All source rows<br/>one line for each row"]
        PAS["Patterns across services<br/>each rule by each repo"]
        CONV["Your conventions and Departures"]
    end

    FP -->|one row for each place and rule| ROW
    TOOL --> ROW
    ROW -->|identical rows fold| COL
    ROW -->|same file and line| PLACE
    PLACE --> PROB
    ROW -->|same rule and cause| RG
    RG -->|same places| FIX
    FIX --> TASK
    RG --> RULE
    RULE --> AREA
    DEC -.->|always lands on| ROW
    DEC -.->|may be made on| FIX
    DEC -.->|may be made on| RG
    DEC -.->|may be made on| PLACE
    SPLIT -.-> CONV
    TASK --> TASKS
    FIX --> PLAN
    PROB --> ALLP
    ROW --> ASR
    COL --> ASR
    ROW -->|counted for each rule and repo| PAS
    RULE --> CONV
```

Containment in one line: an Area holds Rules. A Rule holds Rule groups. A Rule group holds rows. A Fix
ties together one or more Rule groups, which may come from different rules. A Task ties together one
or more Fixes. A Place ties together rows at one spot, which may come from different rules and
different Fixes.

So there are two ways to cut the same rows. By cause: row, Rule group, Rule, Area, with the Fix joining
Rule groups and the Task joining Fixes. By location: row, Place. A row is in exactly one Rule group, one
Fix and one Place.

## A worked example

The names below are made up. A project has two repos, `acme-api` and `acme-web`.

**What the finder reports in `acme-api`**

1. Finder problem 1: a database query is built by joining text. Main place `orders.js` line 40.
   Further places: `orders.js` line 88 and `refunds.js` line 12.
2. Finder problem 2: user input is not checked. Place: `orders.js` line 40, the same line as above.
3. A lint tool also flags the query at `orders.js` line 40, under the same rule as finder problem 1.

**Rows**

| Row | Rule | Where |
|---|---|---|
| A | Raw SQL | `orders.js` line 40 |
| B | Raw SQL | `orders.js` line 88 |
| C | Raw SQL | `refunds.js` line 12 |
| D | Input validation | `orders.js` line 40 |

The lint tool's row matched row A, so it folded into A as a Collapsed source. Four rows remain.

**Places and Problems**

- Place 1 is `orders.js` line 40. It holds rows A and D. Row A is more severe, so it heads the place.
  The client sees one Problem there. It lists Raw SQL and shows Input validation under Also matches.
- Place 2 is `orders.js` line 88, with row B. Place 3 is `refunds.js` line 12, with row C.
- All problems shows three Problems. All source rows shows five lines: the four rows and the collapsed
  lint source, which carries row A's Row id.
- Had the merge pass judged rows B and C the same problem as row A, All problems would show one
  Problem at line 40, with line 88 and `refunds.js` line 12 under Also found at. All source rows
  would still show five lines, with B and C as Also found and carrying row A's Row id.

**Rule groups**

- Rule group 1, under the Raw SQL rule: rows A, B and C. One cause: queries are built by joining text.
- Rule group 2, under the Input validation rule: row D.

**Fixes and Tasks**

- Rule group 2 covers only `orders.js` line 40. Rule group 1 covers that line and two more. The places
  of group 2 sit inside the places of group 1, so the two join.
- Fix 1 holds both Rule groups: "Use parameterized queries in the order and refund code". It lists 3
  places and 2 rules. The Fix plan has one line for it.
- Fix 1 is a Task of its own, so the tickets file has one ticket for it.

**Areas and Rules**

- Raw SQL and Input validation are both in the Security area.

**Decisions**

- Row A is critical and row D was marked unsure. The reviewer opens Fix 1, is shown A and D with it,
  and rules once. The decision covers A, B, C and D. The engine writes one record for the Fix and one
  copy on each row, and the workbook marks them Reviewed with others like it.
- Had the reviewer decided row B on its own first, B would keep that decision. Had row D been an
  outlier of its group, it would be left out and need a decision of its own.

**The second repo**

- `acme-web` breaks the Raw SQL rule in one file as well. The group reviewer reads the rule across
  both repos and may put those rows into Rule group 1. Fix 1 is then split in two: one Fix for
  `acme-api` and one for `acme-web`, each naming the other in Same change in.
- When the two Fixes have the same main rule, as here, they are one Task with one ticket, which names
  both repos.
- Patterns across services has no line for Raw SQL: the rule is violated in both repos and clean in
  neither.

**A split rule**

- The rule on pagination has two accepted options. `acme-api` uses one in about half its places and
  the other in the rest. It has no single habit, so the rule is split. The reviewer rules once for
  `acme-api`: accept one option, or leave it to the client. Until then the client export is refused.

**Dependencies**

- `acme-api` has one lockfile. The dependency check finds 3 advisories on a package named
  `acme-parse` and 2 on a package named `acme-crypto`. That is 5 rows, all at the same place: the
  whole lockfile.
- When both are direct dependencies, each upgrade is its own Rule group and its own Fix: one Fix
  upgrades `acme-parse` and lists its 3 advisories, the other upgrades `acme-crypto` and lists its 2.
- The dependency upgrades of one repo are one Task, so both Fixes sit in one Task, "Upgrade
  dependencies in acme-api", with one ticket.
