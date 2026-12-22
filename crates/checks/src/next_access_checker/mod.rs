//! `NextAccessChecker`: `JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1`, "access is checked where the data is
//! read, not only on the way in".
//!
//! Registered in [`crate::arch_checker::all_checkers`] together with the corpus rule
//! `crates/rules/principles/javascript/next/javascript-next-route-placement-1.toml`.
//!
//! # What it reports
//!
//! A page, a route handler or a server action of a Next.js app that reads or changes data with
//! no check of its own and none in anything it calls, when the app itself says that the place is
//! protected and the only thing that says so is one of these ([`Claim`]):
//!
//! - the proxy (`proxy.ts`, or `middleware.ts` before Next.js 16), read with its `matcher` and
//!   the addresses its code names;
//! - a layout, which does not run again on every navigation and never runs for a route handler
//!   or a server action;
//! - the name of a folder (`(authenticated)`, `admin`);
//! - for a server action, the page that shows it.
//!
//! Every place is a row of its own at the line that reaches the data, so another rule at the same
//! line is named on the same row, and every row of one app names the app in its first sentence
//! ([`app_named_in`]), which is what puts them under one fix.
//!
//! # What it never reports
//!
//! - a place with a check in it or in a function it calls, followed from file to file ([`flow`]);
//! - data a Supabase client reads with the visitor's own session while the migrations show row
//!   level security on with policies that name the person ([`rls`]);
//! - a place that reads nothing, and a table that the app also reads on an open page.
//!
//! # What it could not follow is said, once for each app
//!
//! A call into code that is not there, row level security that no migration shows, a proxy that
//! cannot be read: each gives a place in one [`ViolationGrade::NotAssessed`] row with the place
//! and the reason. It is never a finding and never silence.
//!
//! # Limits
//!
//! Values are followed by name inside one function, not by branch: a check that runs after the
//! data was read counts as a check (`ARCH-FETCH-THEN-AUTHORIZE-1` reads the order). Whether a
//! check asks for the right role is not judged. Inspection and CI only
//! ([`ArchChecker::runs_at_write_time`] is `false`): while an app is being written, the proxy
//! often comes first.

mod app;
mod data;
mod facts;
mod flow;
mod function;
mod gate;
mod names;
mod rls;
mod words;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};

use app::{App, Entry, Kind};
use data::{Client, DataOp, Source, Thing};
use flow::{Found, Who, World};
use gate::{Cover, Gate};
use rls::{Database, Verdict};
use words::{Op, Stake};

use crate::arch_checker::{
    ArchChecker, ArchViolation, RepoView, ViolationGrade, SEVERITY_HIGH, SEVERITY_INFO,
    SEVERITY_MEDIUM,
};

pub const RULE_NEXT_ACCESS: &str = "JAVASCRIPT-NEXT-ROUTE-PLACEMENT-1";

const RULE_IDS: &[&str] = &[RULE_NEXT_ACCESS];

const INTEREST_GLOBS: &[&str] = &[
    "**/*.ts",
    "**/*.tsx",
    "**/*.js",
    "**/*.jsx",
    "**/*.mjs",
    "**/package.json",
    "**/tsconfig.json",
    "**/*.sql",
];

/// How many places one "not determined" row names before it only counts the rest.
const NAMED_PLACES: usize = 25;

pub struct NextAccessChecker;

impl ArchChecker for NextAccessChecker {
    fn rule_ids(&self) -> &'static [&'static str] {
        RULE_IDS
    }

    fn interest_globs(&self) -> &'static [&'static str] {
        INTEREST_GLOBS
    }

    fn runs_at_write_time(&self) -> bool {
        false
    }

    /// A repository with no Next.js app has no answer here, and must not read "checked: clean".
    fn config_unsatisfied_for(&self, repo: &RepoView<'_>) -> bool {
        !app::is_there_one(repo.files)
    }

    fn check(&self, repo: &RepoView<'_>) -> Vec<ArchViolation> {
        let world = World::new(repo.files);
        let mut out = Vec::new();
        for app in app::find(&world, repo.files) {
            Inspection::new(&world, repo.files, &app).run(&mut out);
        }
        out
    }
}

/// What the app relies on to say that a place is protected.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Claim {
    Proxy,
    /// The proxy looks at who is asking, and its `matcher` or its code leaves this place out.
    LeftOut,
    Layout(usize),
    Folder(String),
    /// The page that shows a server action.
    Page(usize),
}

/// One place to report.
struct Place<'e> {
    entry: &'e Entry,
    claim: Claim,
    line: usize,
    ops: Vec<DataOp>,
}

/// One place that could not be decided.
struct Doubt {
    what: String,
    file: usize,
    line: usize,
    reason: String,
}

struct Inspection<'w, 'a> {
    world: &'w World<'a>,
    app: &'w App,
    gate: Option<Gate>,
    database: Database,
}

impl<'w, 'a> Inspection<'w, 'a> {
    fn new(world: &'w World<'a>, files: &[(String, String)], app: &'w App) -> Self {
        Inspection {
            world,
            app,
            gate: Gate::find(world, &app.root),
            database: Database::read(files, &app.root),
        }
    }

    fn run(&self, out: &mut Vec<ArchViolation>) {
        let read_openly = self.read_openly();
        let mut places: Vec<Place<'_>> = Vec::new();
        let mut doubts: Vec<Doubt> = Vec::new();
        for entry in &self.app.entries {
            if self.is_sign_in(entry) {
                continue;
            }
            let found = self.world.found(entry.func, 0);
            if found.is_empty() {
                continue;
            }
            let claim = self.claim(entry);
            let (sure, claim) = match claim {
                Some(c) => (true, c),
                None if self.cover(entry) == Some(Cover::Unclear) => (false, Claim::Proxy),
                None if self.cover(entry) == Some(Cover::No) => (true, Claim::LeftOut),
                None => continue,
            };
            let mut ops: Vec<(usize, DataOp)> = Vec::new();
            let mut why: Option<(usize, String)> = None;
            for f in &found {
                match self.judge(entry, &claim, f, &read_openly) {
                    Judged::Fine => {}
                    Judged::Fault(op) => ops.push((f.line, op)),
                    Judged::NotShown(reason) => {
                        why.get_or_insert((f.line, reason));
                    }
                }
            }
            // The link in a mail: what follows from the row belongs to whoever holds the token.
            let by_link = matches!(entry.kind, Kind::Page | Kind::Handler(_))
                && ops.first().is_some_and(|o| o.1.found_by_token);
            if by_link {
                let (line, op) = ops.remove(0);
                let table = op.table.as_deref().unwrap_or("data");
                why = Some((line, format!(
                    "it finds the row of `{table}` by a token that comes with the request, and the code does not show how hard that is to guess"
                )));
            } else if let Some(line) = ops.first().map(|o| o.0) {
                if sure {
                    places.push(Place {
                        entry,
                        claim,
                        line,
                        ops: ops.into_iter().map(|o| o.1).collect(),
                    });
                    continue;
                }
                let reason = self
                    .gate
                    .as_ref()
                    .and_then(|g| g.unread.clone())
                    .map_or_else(
                        || {
                            format!(
                                "the code does not show whether the {} runs for it",
                                self.gate_word()
                            )
                        },
                        |r| format!("the {} could not be followed, {r}", self.gate_word()),
                    );
                why = Some((line, reason));
            }
            if let Some((line, reason)) = why {
                doubts.push(Doubt {
                    what: self.name_of(entry),
                    file: entry.func.0,
                    line,
                    reason,
                });
            }
        }
        for u in &self.app.unread {
            doubts.push(Doubt {
                what: u.what.clone(),
                file: u.file,
                line: 1,
                reason: "its code could not be read".to_string(),
            });
        }
        if self.world.gave_up() {
            doubts.push(Doubt {
                what: "the rest of the app".to_string(),
                file: self.app.entries.first().map_or(0, |e| e.func.0),
                line: 1,
                reason: "there are more calls than one inspection follows".to_string(),
            });
        }
        self.report(&places, out);
        self.report_doubts(&doubts, out);
    }

    // ── what the app says about a place ─────────────────────────────────────────────────

    /// A sign in, a sign out or a password reset must work for somebody who is not signed in.
    fn is_sign_in(&self, entry: &Entry) -> bool {
        let by_address = !entry.addresses.is_empty()
            && entry.addresses.iter().all(|a| gate::is_sign_in_address(a));
        let by_name = matches!(&entry.kind, Kind::Action(n) if {
            let n = n.to_ascii_lowercase();
            ["login", "signin", "signup", "signout", "logout", "register", "resetpassword",
             "forgotpassword", "verifyemail", "verifypassword", "checkpassword", "submitpassword",
             "enterpassword", "verifyotp", "verifycode"].iter().any(|w| n.starts_with(w))
        });
        by_address || by_name
    }

    /// What the proxy does for a place; `None` when there is no proxy that looks at the person.
    fn cover(&self, entry: &Entry) -> Option<Cover> {
        let gate = self.gate.as_ref()?;
        if entry.addresses.is_empty() {
            return Some(Cover::Unclear);
        }
        let all: Vec<Cover> = entry
            .addresses
            .iter()
            .map(|a| gate.covers(&example_of(a)))
            .collect();
        Some(if all.iter().all(|c| *c == Cover::Yes) {
            Cover::Yes
        } else if all.contains(&Cover::No) {
            Cover::No
        } else {
            Cover::Unclear
        })
    }

    fn claim(&self, entry: &Entry) -> Option<Claim> {
        if self.cover(entry) == Some(Cover::Yes) {
            return Some(Claim::Proxy);
        }
        // A page that nobody has to sign in for uses it too: it is meant for everybody.
        if entry.used_by_name && entry.used_by.iter().any(|&p| !self.is_closed_page(p)) {
            return None;
        }
        if let Some(layout) = self.checking_layout(entry) {
            return Some(Claim::Layout(layout));
        }
        if let Some(folder) = entry.folders.iter().find(|f| says_protected(f)) {
            return Some(Claim::Folder(folder.clone()));
        }
        let page = entry.used_by.iter().copied();
        page.into_iter()
            .find(|&p| self.page_checks(p))
            .map(Claim::Page)
    }

    fn page_checks(&self, page: usize) -> bool {
        self.app.entries.iter().any(|e| {
            e.kind == Kind::Page && e.func.0 == page && self.world.guard(e.func, 0) == Who::Yes
        })
    }

    /// Whether the app keeps the signed out from a page, by any of its checks.
    fn is_closed_page(&self, page: usize) -> bool {
        let covered = || {
            self.gate.as_ref().is_some_and(|g| {
                app::addresses_of(self.world, self.app, &[page])
                    .iter()
                    .any(|a| g.covers(&example_of(a)) != Cover::No)
            })
        };
        self.page_checks(page)
            || self.layout_above(page, None).is_some()
            || self.world.path(page).split('/').any(says_protected)
            || covered()
    }

    /// The nearest layout above a place that turns the signed out away.
    fn checking_layout(&self, entry: &Entry) -> Option<usize> {
        let mut files = vec![entry.func.0];
        files.extend(&entry.used_by);
        let own = (entry.kind == Kind::Layout).then_some(entry.func.0);
        files.into_iter().find_map(|f| self.layout_above(f, own))
    }

    fn layout_above(&self, file: usize, own: Option<usize>) -> Option<usize> {
        let mut dir = crate::extract::resolver::directory_of(self.world.path(file)).to_string();
        loop {
            if let Some(&layout) = self.app.layouts.get(&dir) {
                if own != Some(layout) && self.layout_checks(layout) {
                    return Some(layout);
                }
            }
            if dir.is_empty() || dir == self.app.root {
                return None;
            }
            dir = crate::extract::resolver::directory_of(&dir).to_string();
        }
    }

    fn layout_checks(&self, layout: usize) -> bool {
        // It stands above the sign in page, so it cannot turn the signed out away.
        let dir = crate::extract::resolver::directory_of(self.world.path(layout));
        if (self.app.sign_in.iter()).any(|&p| names::holds(dir, self.world.path(p))) {
            return false;
        }
        let flow::Target::Func(id) = self.world.export(layout, "default") else {
            return false;
        };
        if self.world.guard(id, 0) == Who::Yes || self.world.shows_a_gate(id) {
            return true;
        }
        // A check that only runs in the browser: `<AuthGuard>` with `useSession` and a redirect.
        self.world.reaches(id, &|f, i| {
            let func = self.world.func(f);
            self.world.in_browser(f.0)
                && func.hooks.iter().any(|h| {
                    matches!(
                        h.as_str(),
                        "useSession" | "useUser" | "useAuth" | "useCurrentUser"
                    )
                })
                && matches!(func.calls[i].last(), "redirect" | "push" | "replace")
        })
    }

    /// The plain tables that a page or an address anybody can open reads with no check: the app
    /// itself says that these are not protected.
    fn read_openly(&self) -> HashSet<String> {
        self.app
            .entries
            .iter()
            .filter(|e| !matches!(e.kind, Kind::Action(_)))
            .filter(|e| self.cover(e) != Some(Cover::Yes) && self.cover(e) != Some(Cover::Unclear))
            .filter(|e| self.claim(e).is_none())
            .flat_map(|e| self.world.found(e.func, 0))
            .filter_map(|f| f.op)
            .filter(|op| op.op == Op::Read)
            .filter_map(|op| op.table)
            .filter(|t| words::stake_of(t) == Stake::Plain)
            .map(|t| words::table_key(&t))
            .collect()
    }

    // ── one thing a place reaches ───────────────────────────────────────────────────────

    fn judge(&self, entry: &Entry, claim: &Claim, f: &Found, open: &HashSet<String>) -> Judged {
        let Some(op) = &f.op else {
            return if *claim == Claim::LeftOut {
                Judged::Fine
            } else {
                Judged::NotShown(
                    f.maybe
                        .as_deref()
                        .unwrap_or("it could not be followed")
                        .into(),
                )
            };
        };
        let table = op.table.as_deref().unwrap_or("");
        let stake = words::stake_of(table);
        // A layout that looks something up to decide whether a part of the app is there. The pages
        // below it are places of their own.
        if entry.kind == Kind::Layout && !f.shown {
            return if op.op == Op::Read {
                Judged::Fine
            } else {
                Judged::NotShown(format!(
                    "it changes `{table}` on the way to what it shows, and the code does not show whether that needs a person"
                ))
            };
        }
        if *claim == Claim::LeftOut && stake == Stake::Plain && op.op != Op::Create {
            if let Source::Supabase {
                client: Client::Secret,
                thing: Thing::Table,
                schema,
            } = &op.source
            {
                if self
                    .database
                    .keeps_for_owner(table, schema.as_deref(), op.op)
                {
                    return Judged::NotShown(format!(
                        "the database gives the rows of `{table}` to their owner only, the secret key goes past that, the {} leaves the address out, and the code does not show whether everybody may have them",
                        self.gate_word()
                    ));
                }
            }
        }
        if stake == Stake::Plain
            && op.op == Op::Read
            && (open.contains(&words::table_key(table)) || words::is_the_same_for_everybody(table))
        {
            return Judged::Fine;
        }
        if *claim == Claim::LeftOut {
            // Not every open address is a mistake: a shop shows its goods and takes an order
            // from anybody. What is personal or about money and is handed out is one.
            if op.op == Op::Create || stake == Stake::Plain {
                let is_action = matches!(entry.kind, Kind::Action(_));
                return if is_action && op.overwrites && matches!(op.source, Source::Direct) {
                    Judged::NotShown(format!(
                        "the {} leaves it out and it changes `{table}`, and the code does not show whether everybody may do that",
                        self.gate_word()
                    ))
                } else {
                    Judged::Fine
                };
            }
            if op.by_token {
                return Judged::NotShown(format!(
                    "the {} leaves it out and it reads `{table}` by a token of its own, and the code does not show how hard that is to guess",
                    self.gate_word()
                ));
            }
            if matches!(op.source, Source::Service) {
                return self.judge_source(op, Stake::Plain);
            }
            if op.op == Op::Read && entry.addresses.iter().all(|a| asks_whether_free(a)) {
                return Judged::NotShown(format!(
                    "the {} leaves it out and its address says that it tells whether something is free, and the code does not show whether everybody may ask",
                    self.gate_word()
                ));
            }
            // "1200 people use this", and not whether one person is among them.
            if op.counts && !(op.has_filter && stake == Stake::Personal) {
                return Judged::Fine;
            }
            let is_page = matches!(entry.kind, Kind::Page | Kind::Layout);
            if stake == Stake::Personal && is_page {
                return Judged::NotShown(format!(
                    "the {} leaves it out and it reads `{table}`, and the code does not show whether everybody may see that",
                    self.gate_word()
                ));
            }
        }
        if let Some(reason) = &f.maybe {
            return Judged::NotShown(reason.to_string());
        }
        self.judge_source(op, stake)
    }

    fn judge_source(&self, op: &DataOp, stake: Stake) -> Judged {
        let fault = || Judged::Fault(op.clone());
        match &op.source {
            Source::Direct => fault(),
            Source::Service if stake > Stake::Plain => fault(),
            Source::Service => Judged::NotShown(
                "it asks another service with a secret of the app, and the code does not show whether the answer is meant for everybody".to_string(),
            ),
            Source::SecurityRules => Judged::NotShown(
                "the security rules of the Firebase project decide who gets this data, and they are read by rules of their own".to_string(),
            ),
            Source::Handed(_) => Judged::NotShown(
                "the database client is handed in and the code does not show whose rights it has".to_string(),
            ),
            Source::Supabase { client: Client::Secret, .. } => fault(),
            Source::Supabase { client: Client::Unclear(why), .. } => Judged::NotShown(why.clone()),
            Source::Supabase { client: Client::Visitor, thing, schema } => {
                let name = op.table.as_deref().unwrap_or("");
                match self.database.decide(name, schema.as_deref(), *thing, op.op) {
                    Verdict::Protected => Judged::Fine,
                    Verdict::Off => fault(),
                    Verdict::EverybodyByPolicy if stake == Stake::Plain && op.op == Op::Read => Judged::Fine,
                    Verdict::EverybodyByPolicy => fault(),
                    Verdict::SignedInOnly if stake == Stake::Plain => Judged::Fine,
                    Verdict::SignedInOnly => Judged::NotShown(format!(
                        "the database gives every row of `{name}` to anybody who is signed in, and the code does not show whether that is meant"
                    )),
                    Verdict::NotShown(why) => Judged::NotShown(why),
                }
            }
        }
    }

    // ── the report ──────────────────────────────────────────────────────────────────────

    fn gate_word(&self) -> &'static str {
        self.gate.as_ref().map_or("proxy", |g| g.word(self.world))
    }

    fn gate_named(&self) -> String {
        match &self.gate {
            Some(g) => format!("the {} (`{}`)", g.word(self.world), self.world.path(g.file)),
            None => "the proxy".to_string(),
        }
    }

    fn name_of(&self, entry: &Entry) -> String {
        let address = entry.addresses.first().map_or("", String::as_str);
        match &entry.kind {
            Kind::Page => format!("the page `{address}`"),
            Kind::Layout => format!("the layout of `{address}`"),
            Kind::Handler(m) if m == app::ANY_METHOD => format!("the address `{address}`"),
            Kind::Handler(m) => format!("`{m} {address}`"),
            Kind::Action(n) => format!("the server action `{n}`"),
        }
    }

    fn report(&self, places: &[Place<'_>], out: &mut Vec<ArchViolation>) {
        let high = places
            .iter()
            .flat_map(|p| &p.ops)
            .any(|o| o.by_id || words::stake_of(o.table.as_deref().unwrap_or("")) > Stake::Plain);
        let severity = if high { SEVERITY_HIGH } else { SEVERITY_MEDIUM };
        let all: Vec<String> = places.iter().map(|p| self.name_of(p.entry)).collect();
        for (i, p) in places.iter().enumerate() {
            let file = self.world.path(p.entry.func.0);
            let others: Vec<&String> = all
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, n)| n)
                .collect();
            let mut message = format!(
                "{}{}{} {} {}",
                FIRST_BEFORE,
                app_label(&self.app.root),
                FIRST_AFTER,
                self.sentence(p),
                self.why(&p.claim),
            );
            if !others.is_empty() {
                message.push_str(&format!(
                    " {} more {} in this app {} the same: {}.",
                    others.len(),
                    if others.len() == 1 { "place" } else { "places" },
                    if others.len() == 1 { "is" } else { "are" },
                    listed(&others),
                ));
            }
            out.push(ArchViolation {
                grade: ViolationGrade::Defect,
                rule_id: RULE_NEXT_ACCESS.to_string(),
                file: file.to_string(),
                line: p.line,
                object: line_text(self.world.source(p.entry.func.0), p.line),
                message,
                severity,
            });
        }
    }

    fn sentence(&self, p: &Place<'_>) -> String {
        let mut doing: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for op in &p.ops {
            let verb = match op.op {
                Op::Read => "reads",
                Op::Create | Op::Change => "changes",
            };
            let what = match &op.table {
                Some(t) => format!("`{t}`"),
                None => "the database".to_string(),
            };
            doing.entry(verb).or_default().insert(what);
        }
        let done: Vec<String> = doing
            .iter()
            .rev()
            .map(|(verb, what)| format!("{verb} {}", joined(what.iter().cloned().collect())))
            .collect();
        let how = p.ops.iter().find_map(|op| self.how(op));
        format!(
            "{} {}{}, and neither it nor anything it calls checks who is asking.",
            capital(&self.name_of(p.entry)),
            joined(done),
            how.unwrap_or_default()
        )
    }

    fn how(&self, op: &DataOp) -> Option<String> {
        let Source::Supabase { client, thing, .. } = &op.source else {
            return None;
        };
        Some(match client {
            Client::Secret => " with the secret key, which skips row level security".to_string(),
            _ if *thing == Thing::Table => {
                let table = op.table.as_deref().unwrap_or("");
                match self.database.decide(table, None, *thing, op.op) {
                    Verdict::Off => format!(
                        " with the visitor's own session while row level security is off for `{table}` in the migrations"
                    ),
                    _ => format!(
                        " with the visitor's own session while a policy of `{table}` lets everybody in"
                    ),
                }
            }
            _ => return None,
        })
    }

    fn why(&self, claim: &Claim) -> String {
        const NEXT: &str = "Next.js says that the proxy should not be the only line of defense and that most checks belong as close as possible to the data.";
        match claim {
            Claim::Proxy => format!("The only check in front of it is {}. {NEXT}", self.gate_named()),
            Claim::LeftOut => format!(
                "Not even {} looks at who is asking here, because it leaves this address out. {NEXT}",
                self.gate_named()
            ),
            Claim::Layout(l) => format!(
                "The only check near it is in the layout (`{}`). A layout does not run again on every navigation, and it never runs for a route handler or a server action.",
                self.world.path(*l)
            ),
            Claim::Folder(f) => format!(
                "Only the name of the folder `{f}` says that it is protected, and a folder checks nothing."
            ),
            Claim::Page(p) => format!(
                "The check is in the page that shows it (`{}`), and a server action can be called without its page.",
                self.world.path(*p)
            ),
        }
    }

    fn report_doubts(&self, doubts: &[Doubt], out: &mut Vec<ArchViolation>) {
        let Some(first) = doubts.first() else { return };
        let mut by_reason: Vec<(&str, Vec<&Doubt>)> = Vec::new();
        for d in doubts.iter().take(NAMED_PLACES) {
            match by_reason.iter_mut().find(|(r, _)| *r == d.reason) {
                Some((_, list)) => list.push(d),
                None => by_reason.push((&d.reason, vec![d])),
            }
        }
        let parts: Vec<String> = by_reason
            .iter()
            .map(|(reason, list)| {
                let named: Vec<String> = list
                    .iter()
                    .map(|d| {
                        format!(
                            "{} (`{}`, line {})",
                            d.what,
                            self.world.path(d.file),
                            d.line
                        )
                    })
                    .collect();
                format!("{}: {reason}.", capital(&joined(named)))
            })
            .collect();
        let rest = doubts.len().saturating_sub(NAMED_PLACES);
        let more = if rest > 0 {
            format!(" {rest} more are not named here.")
        } else {
            String::new()
        };
        out.push(ArchViolation {
            grade: ViolationGrade::NotAssessed,
            rule_id: RULE_NEXT_ACCESS.to_string(),
            file: self.world.path(first.file).to_string(),
            line: first.line,
            object: line_text(self.world.source(first.file), first.line),
            message: format!(
                "Not determined for {} {} of the Next.js app {}: the code does not show whether the data is protected where it is read. {}{more}",
                doubts.len(),
                if doubts.len() == 1 { "place" } else { "places" },
                app_label(&self.app.root),
                parts.join(" "),
            ),
            severity: SEVERITY_INFO,
        });
    }
}

enum Judged {
    Fine,
    Fault(DataOp),
    NotShown(String),
}

const FIRST_BEFORE: &str = "The Next.js app ";
const FIRST_AFTER: &str = " checks who is asking only on the way in, not where the data is read.";

fn app_label(root: &str) -> String {
    if root.is_empty() {
        "at the top of the repo".to_string()
    } else {
        format!("in `{root}`")
    }
}

/// The app a finding of this check is about, read back from its first sentence. The report puts
/// the rows that give the same answer under one fix, so one app is one finding with all its
/// places. `None` for any other text.
pub fn app_named_in(message: &str) -> Option<&str> {
    let rest = message.strip_prefix(FIRST_BEFORE)?;
    Some(&rest[..rest.find(FIRST_AFTER)?])
}

/// `/api/username/available`: the address says that it answers yes or no.
fn asks_whether_free(address: &str) -> bool {
    matches!(
        address.rsplit('/').next(),
        Some("available" | "availability" | "exists" | "taken")
    )
}

/// An address the way a visitor writes it: `/invoices/[id]` becomes `/invoices/x`.
fn example_of(address: &str) -> String {
    address
        .split('/')
        .map(|s| if s.starts_with('[') { "x" } else { s })
        .collect::<Vec<_>>()
        .join("/")
}

/// Whether the name of a folder says that only some people may see what is in it.
fn says_protected(folder: &str) -> bool {
    // `groups/[id]/members` is a list of people, `(members)` a part of the app.
    if folder == "members" {
        return false;
    }
    let name = folder
        .trim_matches(|c| c == '(' || c == ')')
        .to_ascii_lowercase()
        .replace(['-', '_'], "");
    matches!(
        name.as_str(),
        "authenticated"
            | "authed"
            | "protected"
            | "private"
            | "secure"
            | "secured"
            | "admin"
            | "members"
            | "membersonly"
            | "loggedin"
            | "signedin"
            | "authrequired"
            | "backoffice"
    )
}

/// A sentence that starts with `the` starts with `The`.
fn capital(text: &str) -> String {
    match text.strip_prefix("the ") {
        Some(rest) => format!("The {rest}"),
        None => text.to_string(),
    }
}

fn line_text(source: &str, line: usize) -> Option<String> {
    source
        .lines()
        .nth(line.saturating_sub(1))
        .map(|l| l.trim().chars().take(200).collect::<String>())
        .filter(|l| !l.is_empty())
}

/// `a`, `a and b`, `a, b and c`.
fn joined(mut items: Vec<String>) -> String {
    match items.len() {
        0 => String::new(),
        1 => items.remove(0),
        _ => {
            let last = items.pop().unwrap_or_default();
            format!("{} and {last}", items.join(", "))
        }
    }
}

/// The names of the other places; a long list is cut and says how many it leaves out (each of
/// them is a row of its own).
fn listed(items: &[&String]) -> String {
    let shown: Vec<String> = items
        .iter()
        .take(NAMED_PLACES)
        .map(|s| (*s).clone())
        .collect();
    let rest = items.len() - shown.len();
    if rest == 0 {
        joined(shown)
    } else {
        format!("{} and {rest} more", shown.join(", "))
    }
}
