//! The system map (#1674): what an app is made of, how the parts connect and what the code does
//! not show. Also the review that follows the app's main paths over that map (#1675).
//!
//! Data only. No text for a reader, no finding and no model call. The map is made in
//! `camerata_checks::system_map`, the review in the finder. The report (#1676) and the review
//! screen (#1677) read both.
//!
//! # A saved format
//!
//! The map is saved inside an inspection and read again by later builds, so the shape keeps to
//! these rules:
//!
//! - **No map is not an empty map.** An inspection holds `Option<SystemMap>` with
//!   `#[serde(default)]`. One saved before the map existed reads as `None`: "this inspection has no
//!   system map". A map with no part and nothing under [`SystemMap::not_determined`] means that the
//!   code was read and holds none of these parts.
//! - **Every kind and every reason is an open word.** [`PartKind`], [`LinkKind`], [`Certainty`],
//!   [`NotDeterminedReason`] and [`NotFollowedReason`] are one word each in JSON. A word this build
//!   does not know is kept as [`UnknownWord`] and written back unchanged.
//! - **A new kind needs no new version**, because a map says which kinds it looked for
//!   ([`LookedFor`]). A later build that knows a kind the map did not look for says so
//!   ([`NotDeterminedReason::NotLookedFor`]) and never reads it as "the app has none".
//! - **Every other change bumps [`SCHEMA_VERSION`]** or, in the review, [`REVIEW_SCHEMA_VERSION`]:
//!   a field that is added, renamed or removed and one that changes its meaning. A new field also
//!   gets `#[serde(default)]`. When its default would read as "everything was looked at" in an
//!   older review, move [`REVIEW_COMPLETE_SINCE`] too.
//! - **Whatever is saved, the inspection around it opens** (the module `saved`). A map or a review
//!   from a newer build is kept and written back as it was read, also when nothing in it can be
//!   read, and says that a newer build made it.
//! - **An id never changes because somebody else starts to use the part** (the table in the module
//!   `ids`).
//!
//! # Nothing is silent
//!
//! What the code does not show is a [`NotDetermined`] entry with a reason and a count, never a
//! guess and never just absent. [`SystemMap::not_determined_total`] is the number a report states.
//!
//! # Every connection starts at the part whose code makes it
//!
//! [`Link::from`] is always the part that acts: the screen that calls, the server address that
//! writes, the job that handles a message. So [`Link::at`] is always in the repository of `from`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

mod ids;
mod review;
mod saved;
mod words;

pub use ids::{PartId, PartKey, ServiceId, ID_VERSION};
pub use review::{ArchitectureReview, Flow, FlowId, FlowStep, NotFollowed, ProblemId};
pub use words::{
    Certainty, LinkKind, NotDeterminedReason, NotFollowedReason, PartKind, UnknownWord,
};

#[cfg(test)]
mod tests;

/// The version of the map's JSON shape (see the module for what bumps it).
pub const SCHEMA_VERSION: u32 = 1;

/// The version of the review's JSON shape.
pub const REVIEW_SCHEMA_VERSION: u32 = 1;

/// The oldest review that looked at everything this build's reviews look at. An older one gets a
/// [`NotFollowedReason::OlderVersion`] entry.
pub const REVIEW_COMPLETE_SINCE: u32 = 1;

/// A place in the code. The repository stands on what holds the place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CodeSpot {
    /// Relative to the root of the repository, with forward slashes.
    pub path: String,
    /// Counted from 1. A part that is a whole file (a page, a function's folder) has the line of
    /// the code that makes it one, or 1.
    pub line: u32,
}

impl CodeSpot {
    /// The place, its path in the one form that is saved: `./src//a.ts` is `src/a.ts`.
    pub fn new(path: impl Into<String>, line: u32) -> Self {
        let mut path: String = path.into();
        let is_plain = |s: &str| !s.is_empty() && s != ".";
        if !path.starts_with('/') && !path.split('/').all(is_plain) {
            let segments: Vec<&str> = path.split('/').filter(|s| is_plain(s)).collect();
            path = segments.join("/");
        }
        CodeSpot { path, line }
    }

    /// Whether the path stays inside the repository, so no folder of a machine is ever saved.
    pub fn is_inside(&self) -> bool {
        !self.path.is_empty() && stays_inside(&self.path)
    }
}

/// Whether a folder or a file is named from the top of its repository. The empty text is the top.
fn stays_inside(path: &str) -> bool {
    let is_drive = path.as_bytes().get(1) == Some(&b':');
    // `file:///srv/shop`
    let has_scheme = path.split_once(":/").is_some_and(|(scheme, _)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    });
    !(is_drive
        || has_scheme
        || path.trim_start().starts_with(['/', '~'])
        || path.contains('\\')
        || path.split('/').any(|s| s == ".."))
}

/// One program of the app that is built and run on its own: a web app, a server, a worker. A
/// repository with one program has one service whose folder is the repository itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Service {
    pub id: ServiceId,
    pub repository: String,
    /// The name in its package file, else its folder, else the repository.
    pub name: String,
    /// Its folder in the repository. Empty when it is the whole repository.
    #[serde(default)]
    pub root: String,
    /// The file that makes the folder a service. `None` when no file says so and the whole
    /// repository is read as one service.
    #[serde(default)]
    pub at: Option<CodeSpot>,
}

/// One thing the app is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    pub id: PartId,
    pub kind: PartKind,
    /// What the code calls it: `/checkout`, `POST /api/checkout`, `public.orders`, `Stripe` or, for
    /// a service the code does not name, its host.
    pub name: String,
    pub repository: String,
    /// The service it belongs to. `None` when it belongs to no single one: a table or an outside
    /// service that several use, or code in a folder they share. It may differ in the next
    /// inspection, so it is no part of the id.
    #[serde(default)]
    pub service: Option<ServiceId>,
    /// What it lives in, where the code shows it: the database of a table (`Supabase`), the system
    /// behind a job or a message (`Inngest`), the storage of a bucket.
    #[serde(default)]
    pub system: Option<String>,
    /// Where it is made. For a part that no code makes (an outside service, a table with no
    /// migration), the first place that uses it.
    pub at: CodeSpot,
    /// The other places that make the same part, in order: two servers of one package that both
    /// answer `GET /health`, two migrations that create one table.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_at: Vec<CodeSpot>,
}

/// One part uses another. There is one link for each pair of parts and kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The part whose code makes the connection.
    pub from: PartId,
    pub to: PartId,
    pub kind: LinkKind,
    /// Whether the code names both ends at the place, or the map followed code to get there.
    pub certainty: Certainty,
    /// The first place, in the repository of `from`. An exact place when there is one.
    pub at: CodeSpot,
    /// The other places of the same connection, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_at: Vec<CodeSpot>,
}

/// Something the code does not show, or that was not read, with the reason. Never a finding.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct NotDetermined {
    pub repository: String,
    #[serde(default)]
    pub service: Option<ServiceId>,
    pub reason: NotDeterminedReason,
    /// The kind of part that is missing or not whole, when the code shows at least that.
    #[serde(default)]
    pub part_kind: Option<PartKind>,
    /// The kind of connection that is missing, when the code shows at least that.
    #[serde(default)]
    pub link_kind: Option<LinkKind>,
    /// The part it is about: the known end of a connection whose other end is not shown, or the
    /// part that is not whole.
    #[serde(default)]
    pub part: Option<PartId>,
    /// The piece the code does show: the start of an address, the host left when a key was taken
    /// out, the language of files that are not read. Never a value that could be a secret.
    #[serde(default)]
    pub subject: Option<String>,
    /// The first place. `None` when it is about a whole repository.
    #[serde(default)]
    pub at: Option<CodeSpot>,
    /// How many places this entry stands for, such as all files of one language.
    #[serde(default = "one")]
    pub count: u32,
}

fn one() -> u32 {
    1
}

impl NotDetermined {
    /// An entry about `repository` that stands for one place. The other fields are set by name.
    pub fn new(repository: impl Into<String>, reason: NotDeterminedReason) -> Self {
        NotDetermined {
            repository: repository.into(),
            service: None,
            reason,
            part_kind: None,
            link_kind: None,
            part: None,
            subject: None,
            at: None,
            count: 1,
        }
    }
}

/// The kinds of parts and connections a map looked for. A kind that is not in these lists and has no
/// part is not known to be absent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookedFor {
    #[serde(default)]
    pub parts: Vec<PartKind>,
    #[serde(default)]
    pub links: Vec<LinkKind>,
}

impl LookedFor {
    /// Every kind this build knows.
    pub fn everything() -> Self {
        LookedFor {
            parts: PartKind::KNOWN.to_vec(),
            links: LinkKind::KNOWN.to_vec(),
        }
    }
}

/// The system map of one inspection, all its repositories together.
///
/// Make one with [`SystemMap::new`]: it puts everything in one order, so the same code gives the
/// same bytes on every run, and it refuses a map that does not hold together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct SystemMap {
    /// [`SCHEMA_VERSION`] of the build that made the map.
    pub schema_version: u32,
    /// [`ID_VERSION`] of the build that made the map.
    #[serde(default)]
    pub id_version: u32,
    #[serde(default)]
    pub looked_for: LookedFor,
    #[serde(default)]
    pub services: Vec<Service>,
    #[serde(default)]
    pub parts: Vec<Part>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// What the code does not show. Empty only when nothing was left out.
    #[serde(default)]
    pub not_determined: Vec<NotDetermined>,
    /// The map as it was saved, for one that this build cannot read whole.
    #[serde(skip)]
    kept: Option<serde_json::Value>,
}

/// Why [`SystemMap::new`] refused a map. Each one is a defect in the code that made it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapFault {
    #[error("two services have the id {0}")]
    ServiceTwice(ServiceId),
    #[error("two different parts have the id {0}")]
    PartTwice(PartId),
    #[error("a service that is not in the map is named: {0}")]
    NoSuchService(ServiceId),
    #[error("a part that is not in the map is named: {0}")]
    NoSuchPart(PartId),
    #[error("a part and its service are not in the same repository: {0}")]
    OtherRepository(PartId),
    #[error("a part, a service or a repository has no name")]
    NoName,
    #[error("a path does not stay inside its repository")]
    PathOutside,
    #[error("a line or a count is 0")]
    Zero,
}

impl SystemMap {
    /// The map of `parts` in one fixed order. One part that is given twice becomes one that names
    /// every place, and so do links between the same two parts with the same kind.
    pub fn new(
        mut services: Vec<Service>,
        parts: Vec<Part>,
        links: Vec<Link>,
        mut not_determined: Vec<NotDetermined>,
    ) -> Result<Self, MapFault> {
        let mut parts = joined(parts)?;
        services
            .sort_by(|a, b| (&a.repository, &a.root, &a.id).cmp(&(&b.repository, &b.root, &b.id)));
        parts.sort_by(|a, b| {
            (&a.repository, &a.kind, &a.name, &a.at, &a.id).cmp(&(
                &b.repository,
                &b.kind,
                &b.name,
                &b.at,
                &b.id,
            ))
        });
        let place: BTreeMap<&PartId, usize> =
            parts.iter().enumerate().map(|(i, p)| (&p.id, i)).collect();
        let mut links = merged(links);
        links.sort_by_cached_key(|l| {
            (
                place.get(&l.from).copied(),
                place.get(&l.to).copied(),
                l.kind.clone(),
            )
        });
        not_determined.sort();
        let map = SystemMap {
            schema_version: SCHEMA_VERSION,
            id_version: ID_VERSION,
            looked_for: LookedFor::everything(),
            services,
            parts,
            links,
            not_determined,
            kept: None,
        };
        map.check()?;
        Ok(map)
    }

    /// The same map from code that looked only for these kinds. The others get an entry.
    pub fn looking_only_for(mut self, kinds: LookedFor) -> Self {
        self.looked_for = kinds;
        self.say_not_looked_for();
        self
    }

    fn check(&self) -> Result<(), MapFault> {
        let mut services: BTreeMap<&ServiceId, &str> = BTreeMap::new();
        for s in &self.services {
            if services.insert(&s.id, &s.repository).is_some() {
                return Err(MapFault::ServiceTwice(s.id.clone()));
            }
            named(&s.repository)?;
            named(&s.name)?;
            if !stays_inside(&s.root) {
                return Err(MapFault::PathOutside);
            }
            s.at.iter().try_for_each(placed)?;
        }
        let in_map = |id: &Option<ServiceId>| match id {
            Some(id) if !services.contains_key(id) => Err(MapFault::NoSuchService(id.clone())),
            _ => Ok(()),
        };
        let mut parts = BTreeSet::new();
        for p in &self.parts {
            if !parts.insert(&p.id) {
                return Err(MapFault::PartTwice(p.id.clone()));
            }
            named(&p.repository)?;
            named(&p.name)?;
            in_map(&p.service)?;
            let home = p.service.as_ref().and_then(|id| services.get(id));
            if home.is_some_and(|repository| *repository != p.repository) {
                return Err(MapFault::OtherRepository(p.id.clone()));
            }
            placed(&p.at)?;
            p.also_at.iter().try_for_each(placed)?;
        }
        let known = |id: &PartId| match parts.contains(id) {
            true => Ok(()),
            false => Err(MapFault::NoSuchPart(id.clone())),
        };
        for l in &self.links {
            known(&l.from)?;
            known(&l.to)?;
            placed(&l.at)?;
            l.also_at.iter().try_for_each(placed)?;
        }
        for n in &self.not_determined {
            named(&n.repository)?;
            in_map(&n.service)?;
            n.part.iter().try_for_each(known)?;
            n.at.iter().try_for_each(placed)?;
            if n.count == 0 {
                return Err(MapFault::Zero);
            }
        }
        Ok(())
    }

    /// How many places are not determined, the number a report states.
    pub fn not_determined_total(&self) -> u64 {
        self.not_determined.iter().map(|n| u64::from(n.count)).sum()
    }

    /// The parts by id, to look up the ends of many links at once.
    pub fn parts_by_id(&self) -> BTreeMap<&PartId, &Part> {
        self.parts.iter().map(|p| (&p.id, p)).collect()
    }

    /// Whether a newer build made this map, so this build may not know all it says.
    pub fn is_from_a_newer_build(&self) -> bool {
        self.schema_version > SCHEMA_VERSION
    }
}

fn named(text: &str) -> Result<(), MapFault> {
    match text.trim().is_empty() {
        true => Err(MapFault::NoName),
        false => Ok(()),
    }
}

fn placed(spot: &CodeSpot) -> Result<(), MapFault> {
    if !spot.is_inside() {
        return Err(MapFault::PathOutside);
    }
    match spot.line {
        0 => Err(MapFault::Zero),
        _ => Ok(()),
    }
}

/// One part for each id. Its first place is the one that is shown, and it belongs to a service only
/// when all of them do.
fn joined(parts: Vec<Part>) -> Result<Vec<Part>, MapFault> {
    let mut by_id: BTreeMap<PartId, (Part, BTreeSet<CodeSpot>)> = BTreeMap::new();
    for mut part in parts {
        let mut spots: BTreeSet<CodeSpot> = std::mem::take(&mut part.also_at).into_iter().collect();
        spots.insert(part.at.clone());
        let Some((kept, all)) = by_id.get_mut(&part.id) else {
            by_id.insert(part.id.clone(), (part, spots));
            continue;
        };
        let what = |p: &Part| {
            (
                p.kind.clone(),
                p.name.clone(),
                p.repository.clone(),
                p.system.clone(),
            )
        };
        if what(kept) != what(&part) {
            return Err(MapFault::PartTwice(part.id));
        }
        if kept.service != part.service {
            kept.service = None;
        }
        all.append(&mut spots);
    }
    let whole = |(mut part, mut spots): (Part, BTreeSet<CodeSpot>)| {
        part.at = spots.pop_first().unwrap_or(part.at);
        part.also_at = spots.into_iter().collect();
        part
    };
    Ok(by_id.into_values().map(whole).collect())
}

/// One link for each (from, to, kind). It is exact when one of its places is, and that place then
/// comes first.
fn merged(links: Vec<Link>) -> Vec<Link> {
    type Ends = (PartId, PartId, LinkKind);
    let mut spots: BTreeMap<Ends, BTreeSet<(Certainty, CodeSpot)>> = BTreeMap::new();
    for l in links {
        let of = spots.entry((l.from, l.to, l.kind)).or_default();
        let certainty = l.certainty;
        // The other places of a link that was merged before: only its first is known to be exact.
        of.extend(l.also_at.into_iter().map(|s| (Certainty::Derived, s)));
        of.insert((certainty, l.at));
    }
    spots
        .into_iter()
        .filter_map(|((from, to, kind), spots)| {
            // `Exact` sorts before `Derived`, so the first is an exact place when there is one.
            let (certainty, at) = spots.first().cloned()?;
            let others: BTreeSet<CodeSpot> = spots
                .into_iter()
                .map(|(_, spot)| spot)
                .filter(|spot| *spot != at)
                .collect();
            Some(Link {
                from,
                to,
                kind,
                certainty,
                at,
                also_at: others.into_iter().collect(),
            })
        })
        .collect()
}
