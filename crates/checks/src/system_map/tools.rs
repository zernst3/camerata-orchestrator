//! The tools that bring a database up to date from a folder of files: how each writes the half that
//! takes a change back, and in which order it runs its files. Every row is taken from the pages or
//! the source of the tool itself.
//!
//! A file that fits no row is never read as if it did: its folder is said to be not determined.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::system_map::{CodeSpot, NotDeterminedReason, PartKind};

use super::build::{Builder, Gap};
use super::history::home;
use super::services::{folders_above, Services};
use crate::model_calls::skipped;

/// How a tool writes the half that takes a change back.
pub(super) enum Down {
    /// Below a comment in the same file. One word counts when it is the whole comment.
    Mark {
        up: &'static str,
        down: &'static str,
    },
    /// In a file of its own, or in none: `2_orders.down.sql`, `U2__orders.sql`.
    File,
    /// The change itself is code, so no table is read from it. The signs tell the tool.
    Code(&'static [&'static str]),
}

/// How a tool sorts its files. The two differ for `2_orders.sql` and `10_drop.sql`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Order {
    Number,
    Text,
    /// As text, without the dashes in the name.
    NoDashes,
}

/// What tells that a folder belongs to a tool, next to the comments of [`Down::Mark`].
pub(super) enum Sign {
    /// A part of the path.
    Path(&'static str),
    /// A package of npm or PyPI.
    Package(&'static str),
    /// A crate in a `Cargo.toml`.
    Crate(&'static str),
    /// A module that Go code imports.
    Module(&'static str),
}

pub(super) struct Tool {
    pub name: &'static str,
    pub down: Down,
    pub order: Order,
    signs: &'static [Sign],
}

const fn tool(name: &'static str, down: Down, order: Order, signs: &'static [Sign]) -> Tool {
    Tool {
        name,
        down,
        order,
        signs,
    }
}

const fn mark(up: &'static str, down: &'static str) -> Down {
    Down::Mark { up, down }
}

use Down::{Code, File};
use Order::{NoDashes, Number, Text};
use Sign::{Crate, Module, Package, Path};

#[rustfmt::skip]
pub(super) const TOOLS: &[Tool] = &[
    // JavaScript and TypeScript.
    tool("node-pg-migrate", mark("up migration", "down migration"), Number, &[Package("node-pg-migrate")]),
    tool("sqlite", mark("up", "down"), Number, &[Package("sqlite")]),
    tool("db-migrate", File, Text, &[Package("db-migrate")]),
    tool("postgrator", File, Number, &[Package("postgrator")]),
    tool("postgres-migrations", File, Number, &[Package("postgres-migrations")]),
    tool("Graphile Migrate", File, Number, &[Package("graphile-migrate")]),
    tool("Drizzle", File, Number, &[Package("drizzle-orm"), Package("drizzle-kit")]),
    tool("Cloudflare D1", File, Number, &[Package("wrangler")]),
    tool("Prisma", File, Text, &[Path("/prisma/migrations/")]),
    tool("Supabase", File, Text, &[Path("/supabase/migrations/")]),
    tool("Knex", Code(&["knex.schema", "import(\"knex\")", "import('knex')"]), Text, &[]),
    tool("Sequelize", Code(&["queryInterface"]), Text, &[]),
    tool("TypeORM", Code(&["MigrationInterface"]), Number, &[]),
    tool("MikroORM", Code(&["@mikro-orm/migrations"]), Text, &[]),
    tool("Kysely", Code(&["Kysely"]), Text, &[]),
    // Python.
    tool("yoyo", File, Text, &[Package("yoyo-migrations")]),
    tool("aerich", mark("upgrade", "downgrade"), Number, &[Package("aerich")]),
    tool("pyway", File, Number, &[Package("pyway")]),
    tool("Django", Code(&["migrations.Migration"]), Text, &[]),
    tool("Alembic", Code(&["down_revision"]), Text, &[]),
    // Ruby.
    tool("ActiveRecord", Code(&["ActiveRecord::Migration"]), Number, &[]),
    tool("Sequel", Code(&["Sequel.migration"]), Number, &[]),
    // Go.
    tool("goose", mark("+goose up", "+goose down"), Number, &[Module("github.com/pressly/goose")]),
    tool("sql-migrate", mark("+migrate up", "+migrate down"), Number, &[Module("github.com/rubenv/sql-migrate")]),
    tool("dbmate", mark("migrate:up", "migrate:down"), Text, &[Module("github.com/amacneil/dbmate"), Package("dbmate")]),
    tool("tern", mark("", "create above / drop below"), Number, &[Module("github.com/jackc/tern")]),
    tool("rambler", mark("rambler up", "rambler down"), Text, &[Module("github.com/elwinar/rambler")]),
    tool("golang-migrate", File, Number, &[Module("github.com/golang-migrate/migrate")]),
    tool("bun", File, Text, &[Module("github.com/uptrace/bun/migrate")]),
    tool("Atlas", File, Text, &[Module("ariga.io/atlas")]),
    // Rust.
    tool("sqlx", File, Number, &[Crate("sqlx")]),
    tool("Diesel", File, NoDashes, &[Crate("diesel_migrations"), Crate("diesel")]),
    tool("refinery", File, Number, &[Crate("refinery")]),
    tool("SeaORM", Code(&["MigrationTrait"]), Text, &[]),
    // Others that keep SQL beside such an app.
    tool("Flyway", File, Number, &[]),
    tool("Liquibase", File, Text, &[]),
    tool("MyBatis", mark("", "@undo"), Number, &[]),
    tool("Play", mark("!ups", "!downs"), Number, &[]),
];

/// The words of the half that takes back, in any tool.
const BACK: &[&str] = &[
    "backward",
    "backwards",
    "down",
    "downgrade",
    "downs",
    "revert",
    "rollback",
    "rollbacks",
    "undo",
];
const FORTH: &[&str] = &["forward", "up", "upgrade", "ups"];

/// What a comment says of the statements below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Half {
    Up,
    Down,
    /// It speaks of taking back in a way that no tool of [`TOOLS`] writes. The words around it.
    Unclear(String),
    /// It speaks of going forward in such a way. It only ends the half that the same words start,
    /// because `-- clean up` ends none.
    Forth(String),
}

/// The half that starts at this line, if it is a comment that starts one.
pub(super) fn half(line: &str) -> Option<Half> {
    let line = line.trim();
    let is_block = line.starts_with("/*");
    if !is_block && !line.starts_with("--") && !line.starts_with('#') {
        return None;
    }
    let edge = |c: char| c.is_whitespace() || "-#/*=:".contains(c);
    let start: String = line.chars().take(200).collect::<String>().to_lowercase();
    let words: Vec<&str> = start.trim_matches(edge).split_whitespace().collect();
    let said = words.join(" ");
    if !is_block {
        for tool in TOOLS {
            if let Down::Mark { up, down } = tool.down {
                if is_mark(&said, down) {
                    return Some(Half::Down);
                }
                if is_mark(&said, up) {
                    return Some(Half::Up);
                }
            }
        }
    }
    let said = said.replace("roll back", "rollback");
    let words: Vec<&str> = said
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let (first, last) = (words.first()?, words.last()?);
    // A longer comment that only ends in such a word is a sentence: "makes the pages slow down".
    let around = |list: &[&str]| {
        if list.contains(first) {
            Some(words[1..].join(" "))
        } else {
            let is_short = words.len() <= 4 && list.contains(last);
            is_short.then(|| words[..words.len() - 1].join(" "))
        }
    };
    let back = around(BACK).map(Half::Unclear);
    back.or_else(|| around(FORTH).map(Half::Forth))
}

fn is_mark(said: &str, mark: &str) -> bool {
    if mark.chars().all(char::is_alphabetic) {
        return !mark.is_empty() && said == mark;
    }
    said.starts_with(mark)
}

/// Whether a file of its own takes another one back: `0002_orders.down.sql`, `2.undo.orders.sql`,
/// `down.sql`, `rollback_orders.sql`, `down/2.sql`. Supabase has none, so there every file goes
/// forward. `U2__orders.sql` belongs to Flyway, but refinery runs it like any other.
pub(super) fn takes_back(path: &str, has_refinery: bool) -> bool {
    if is_supabase(path) {
        return false;
    }
    let lower = path.to_lowercase();
    let (folders, file) = lower.rsplit_once('/').unwrap_or(("", &lower));
    let stem = file.strip_suffix(".sql").unwrap_or(file);
    let back = |part: &str| BACK.contains(&part);
    if stem.split('.').skip(1).any(back) || (home(path).is_some() && folders.split('/').any(back)) {
        return true;
    }
    match versioned(stem) {
        Some(('u', _)) => return !has_refinery,
        Some(_) => return false,
        None => {}
    }
    let mut parts = stem.split(['.', '_', '-']);
    let first = parts.next().unwrap_or_default();
    back(first) || parts.next_back().is_some_and(back)
}

pub(super) fn is_supabase(path: &str) -> bool {
    format!("/{path}").contains("/supabase/migrations/")
}

/// `v` and `1.2` for `V1.2__orders`, in the way of Flyway, refinery and pyway: `U` takes back, `B`
/// is a new start and `R`, which has no version, runs after all others.
fn versioned(stem: &str) -> Option<(char, &str)> {
    let (version, _) = stem.split_once("__")?;
    let kind = version.chars().next()?.to_ascii_lowercase();
    let version = version.get(1..)?;
    let is_version = version.starts_with(|c: char| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_'));
    match kind {
        'v' | 'u' | 'b' if is_version => Some((kind, version)),
        'r' if version.is_empty() => Some((kind, version)),
        _ => None,
    }
}

/// Two texts with the numbers in them compared as numbers: `2_b` stands before `10_a`.
pub(super) fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let number = |text: &str| {
            let end = text.find(|c: char| !c.is_ascii_digit());
            end.unwrap_or(text.len())
        };
        let (of_a, of_b) = (number(a), number(b));
        if of_a > 0 && of_b > 0 {
            let order = by_value(&a[..of_a], &b[..of_b]).then(of_a.cmp(&of_b));
            if order != Ordering::Equal {
                return order;
            }
            (a, b) = (&a[of_a..], &b[of_b..]);
            continue;
        }
        let (mut in_a, mut in_b) = (a.chars(), b.chars());
        match (in_a.next(), in_b.next()) {
            (Some(x), Some(y)) if x == y => (a, b) = (in_a.as_str(), in_b.as_str()),
            (x, y) => return x.cmp(&y),
        }
    }
}

fn by_value(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.trim_start_matches('0'), b.trim_start_matches('0'));
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

/// The place of a file in the history. Files of one folder of migrations share `base`.
#[derive(PartialEq, Eq)]
struct Place<'f> {
    base: &'f str,
    order: Order,
    is_repeated: bool,
    version: Vec<&'f str>,
    rest: Cow<'f, str>,
}

impl<'f> Place<'f> {
    fn of(path: &'f str, order: Order) -> Self {
        let base = home(path).unwrap_or(path);
        let rest = &path[base.len()..];
        let file = rest.rsplit('/').next().unwrap_or(rest);
        let version = versioned(file).filter(|_| order == Number);
        Place {
            base,
            order,
            is_repeated: matches!(version, Some(('r', _))),
            version: version.map_or_else(Vec::new, |(_, v)| v.split(['.', '_']).collect()),
            rest: match order {
                NoDashes => Cow::Owned(rest.replace('-', "")),
                Number | Text => Cow::Borrowed(rest),
            },
        }
    }
}

impl Ord for Place<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        let versions = || {
            let mut pairs = self.version.iter().zip(&other.version);
            let first = pairs.find_map(|(a, b)| Some(by_value(a, b)).filter(|o| o.is_ne()));
            first.unwrap_or(self.version.len().cmp(&other.version.len()))
        };
        natural(self.base, other.base)
            .then(self.order.cmp(&other.order))
            .then(self.is_repeated.cmp(&other.is_repeated))
            .then_with(versions)
            .then_with(|| match self.order {
                Number => natural(&self.rest, &other.rest),
                Text | NoDashes => self.rest.cmp(&other.rest),
            })
    }
}

impl PartialOrd for Place<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Bring the files of one database in the order in which they ran. `all` is the whole repository. A
/// folder whose order is not known is said.
pub(super) fn sort(
    files: &mut Vec<(String, String)>,
    all: &[(String, String)],
    services: &Services,
    map: &mut Builder,
) {
    let mut folders: BTreeMap<&str, Vec<&(String, String)>> = BTreeMap::new();
    for file in files.iter() {
        if let Some(home) = home(&file.0) {
            folders.entry(home).or_default().push(file);
        }
    }
    let mut orders: BTreeMap<String, Order> = BTreeMap::new();
    for (folder, mut of) in folders {
        map.work.add(of.len());
        let mut in_order = |order| {
            of.sort_by_cached_key(|file| Place::of(&file.0, order));
            of.iter().map(|file| file.0.as_str()).collect::<Vec<_>>()
        };
        let as_text = in_order(Text);
        let (without_dashes, by_number) = (in_order(NoDashes), in_order(Number));
        let is_alike = as_text == by_number && without_dashes == by_number;
        let known = if is_alike {
            Some(Number)
        } else {
            order_of(folder, &of, all, services)
        };
        let ran = match known {
            Some(Text) => &as_text,
            Some(NoDashes) => &without_dashes,
            Some(Number) | None => &by_number,
        };
        let known = known.filter(|_| !waits_for_later(ran, &of));
        orders.insert(folder.to_string(), known.unwrap_or(Number));
        let unknown: Vec<&str> = by_number
            .iter()
            .copied()
            .filter(|path| known.is_none() || !has_place(folder, path))
            .collect();
        if let [first, ..] = unknown[..] {
            not_known(folder, first, services, map);
        }
    }
    let order = |path: &str| {
        home(path)
            .and_then(|h| orders.get(h))
            .map_or(Number, |o| *o)
    };
    let mut sorted = std::mem::take(files);
    sorted.sort_by(|a, b| Place::of(&a.0, order(&a.0)).cmp(&Place::of(&b.0, order(&b.0))));
    *files = sorted;
}

/// Whether a file names one that stands after it, in the way of yoyo: `-- depends: 0003_orders`.
fn waits_for_later(ran: &[&str], of: &[&(String, String)]) -> bool {
    let stem = |path: &str| {
        let file = path.rsplit('/').next().unwrap_or(path);
        file.strip_suffix(".sql").unwrap_or(file).to_string()
    };
    let places: BTreeMap<String, usize> = ran.iter().map(|p| stem(p)).zip(0..).collect();
    of.iter().any(|(path, text)| {
        let own = places.get(&stem(path));
        let comments = text.lines().filter_map(|l| l.trim().strip_prefix("--"));
        comments
            .filter_map(|c| c.trim().strip_prefix("depends:"))
            .flat_map(str::split_whitespace)
            .any(|other| places.get(other) > own)
    })
}

/// Whether the name tells when the file ran. A folder of schemas describes the end and has no order.
fn has_place(folder: &str, path: &str) -> bool {
    if !is_of_migrations(folder) || is_supabase(path) {
        return true;
    }
    let rest = &path[folder.len()..];
    let has_number = |part: &str| part.starts_with(|c: char| c.is_ascii_digit());
    let is_known = |part: &str| has_number(part) || versioned(part).is_some();
    rest.split('/').any(is_known)
}

/// `db/migrations/`, and not `db/schema/`.
fn is_of_migrations(folder: &str) -> bool {
    let name = folder.trim_end_matches('/').rsplit('/').next();
    let name = name.unwrap_or_default().to_lowercase();
    matches!(
        name.as_str(),
        "changelog" | "changelogs" | "migrate" | "migration" | "migrations"
    )
}

fn not_known(folder: &str, first: &str, services: &Services, map: &mut Builder) {
    map.gap(Gap {
        service: services.of(first),
        part_kind: Some(PartKind::Store),
        subject: Some(folder.trim_end_matches('/').into()),
        at: Some(CodeSpot::new(first, 1)),
        ..Gap::new(NotDeterminedReason::FileNotRead)
    });
}

/// The order of the tool that a folder belongs to. `None` when nothing tells the tool, or when the
/// signs of two tools do not agree.
fn order_of(
    folder: &str,
    of: &[&(String, String)],
    all: &[(String, String)],
    services: &Services,
) -> Option<Order> {
    let mut marks = BTreeSet::new();
    for line in of.iter().flat_map(|file| file.1.lines()) {
        let line = line.trim();
        if line.starts_with("--") || line.starts_with('#') {
            let edge = |c: char| c.is_whitespace() || "-#/".contains(c);
            let start: String = line.chars().take(80).collect();
            marks.insert(start.trim_matches(edge).to_lowercase());
        }
    }
    let above: BTreeSet<&str> = folders_above(folder).collect();
    let is_above = |path: &str| above.contains(path.rsplit_once('/').map_or("", |(f, _)| f));
    let has = |sign: &Sign| match sign {
        Path(part) => format!("/{folder}").contains(part),
        Package(name) => services
            .manifests()
            .any(|m| is_above(&m.path) && m.depends_on.contains_key(*name)),
        Crate(name) => uses_crate(all, name),
        Module(name) => {
            let mut code = all.iter().filter(|(path, _)| path.ends_with(".go"));
            code.any(|(_, text)| text.contains(name))
        }
    };
    let is_of = |tool: &&Tool| {
        let marked = |mark: &str| marks.iter().any(|said| is_mark(said, mark));
        let by_mark = match tool.down {
            Down::Mark { up, down } => (!up.is_empty() && marked(up)) || marked(down),
            File | Code(_) => tool.name == "Liquibase" && marked("liquibase formatted"),
        };
        by_mark || tool.signs.iter().any(has)
    };
    let mut orders: BTreeSet<Order> = TOOLS.iter().filter(is_of).map(|t| t.order).collect();
    let all_versioned = of.iter().all(|(path, _)| {
        let file = path.rsplit('/').next().unwrap_or(path);
        versioned(file).is_some()
    });
    if all_versioned {
        orders.insert(Number);
    }
    orders.pop_first().filter(|_| orders.is_empty())
}

/// Whether a `Cargo.toml` names the crate: `refinery = "0.8"`, `[dependencies.refinery]`.
pub(super) fn uses_crate(files: &[(String, String)], name: &str) -> bool {
    let is_it = |line: &str| {
        let line = line.trim().trim_start_matches('"');
        let key = line.strip_prefix(name);
        key.is_some_and(|rest| rest.trim_start_matches('"').starts_with([' ', '=', '.']))
            || (line.starts_with('[') && line.ends_with(&format!("dependencies.{name}]")))
    };
    let is_cargo = |path: &str| path == "Cargo.toml" || path.ends_with("/Cargo.toml");
    files
        .iter()
        .any(|(path, text)| is_cargo(path) && text.lines().any(is_it))
}

/// Say the folders whose changes are written in code, with the tool when the code shows it.
pub(super) fn code(files: &[(String, String)], services: &Services, map: &mut Builder) {
    const ENDINGS: &[&str] = &[
        "cjs", "cs", "cts", "ex", "exs", "go", "java", "js", "kt", "mjs", "mts", "php", "py", "rb",
        "rs", "scala", "ts",
    ];
    let mut said = BTreeSet::new();
    for (path, text) in files {
        map.work.add(1);
        let Some(folder) = home(path) else {
            continue;
        };
        let ending = path.rsplit_once('.').map_or("", |(_, e)| e);
        if !ENDINGS.contains(&ending) || path.ends_with(".d.ts") || skipped(path) {
            continue;
        }
        let tool = TOOLS.iter().find(|tool| match tool.down {
            Code(signs) => signs.iter().any(|sign| text.contains(sign)),
            Down::Mark { .. } | File => false,
        });
        // db-migrate writes a file of code that only runs the SQL beside it.
        let runs_sql = text.contains("-up.sql");
        if let Some(tool) = tool {
            if said.insert((folder, tool.name)) {
                map.gap(Gap {
                    service: services.of(path),
                    part_kind: Some(PartKind::Store),
                    subject: Some(tool.name.into()),
                    at: Some(CodeSpot::new(path, 1)),
                    ..Gap::new(NotDeterminedReason::FrameworkNotRead)
                });
            }
        } else if is_of_migrations(folder)
            && has_number(path)
            && !runs_sql
            && said.insert((folder, ""))
        {
            not_known(folder, path, services, map);
        }
    }
}

/// `2024_orders.rb`, `V1__orders.rs`, `m2024_orders.rs`, `Migration2024.ts`.
fn has_number(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path).to_lowercase();
    let start = ["migration", "version", "m", "v"]
        .iter()
        .find_map(|word| file.strip_prefix(word))
        .unwrap_or(&file);
    start.starts_with(|c: char| c.is_ascii_digit())
}
