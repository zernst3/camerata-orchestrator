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
//!   does not know is kept as [`UnknownWord`] and written back unchanged, so a new kind never makes
//!   a saved inspection unreadable and never needs a new version.
//! - **A new field has a default** and is marked `#[serde(default)]`. Bump [`SCHEMA_VERSION`] when a
//!   field is added whose default would read as "everything was looked at", when a field changes its
//!   meaning and when one is renamed or removed. A map from a newer version is still read, because
//!   the inspection around it must open, and it then carries a
//!   [`NotDeterminedReason::NewerVersion`] entry, so it never reads as complete.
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
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::fingerprint::fnv1a;

mod review;
mod words;

pub use review::{ArchitectureReview, Flow, FlowId, FlowStep, NotFollowed, ProblemId};
pub use words::{
    Certainty, LinkKind, NotDeterminedReason, NotFollowedReason, PartKind, UnknownWord,
};

#[cfg(test)]
mod tests;

/// The version of the map's JSON shape (see the module for what bumps it).
pub const SCHEMA_VERSION: u32 = 1;

/// The version of the rule an id is made by ([`PartId::derive`], [`ServiceId::derive`]). Ids of two
/// maps can be compared only when this is the same in both.
pub const ID_VERSION: u32 = 1;

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            /// The id as it is saved.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}
use id_type;

id_type! {
    /// The stable id of a [`Service`]: `service-` and 16 hex digits.
    ServiceId
}

id_type! {
    /// The stable id of a [`Part`]: its kind, a dash and 16 hex digits.
    PartId
}

impl ServiceId {
    /// The id of the service in the folder `root` of `repository`. The folder and not the name: a
    /// name in a package file may be missing or used twice, a folder is there once.
    pub fn derive(repository: &str, root: &str) -> Self {
        ServiceId(derived("service", &[repository, root]))
    }
}

impl PartId {
    /// The id of a part. It is made of the kind, the repository, the service and `key`, what tells
    /// the part apart from others of its kind there. That is its name (`POST /api/checkout`, the
    /// table `public.orders`, `Stripe`) and, where the code does not show a whole name, the name
    /// and the file.
    ///
    /// No line and, for a part with a whole name, no file: a part that moves is the same part.
    pub fn derive(
        kind: &PartKind,
        repository: &str,
        service: Option<&ServiceId>,
        key: &str,
    ) -> Self {
        let service = service.map_or("", ServiceId::as_str);
        PartId(derived(kind.as_str(), &[repository, service, key]))
    }
}

/// `prefix-` and the hash of [`ID_VERSION`], the prefix and the fields. Each field is written with
/// its length, so `("ab", "c")` and `("a", "bc")` differ.
fn derived(prefix: &str, fields: &[&str]) -> String {
    let mut text = format!("{ID_VERSION}|{}:{prefix}", prefix.len());
    for field in fields {
        text.push_str(&format!("|{}:{field}", field.len()));
    }
    format!("{prefix}-{:016x}", fnv1a(&text))
}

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
    pub fn new(path: impl Into<String>, line: u32) -> Self {
        CodeSpot {
            path: path.into(),
            line,
        }
    }

    /// Whether the path stays inside the repository, so no folder of a machine is ever saved.
    pub fn is_inside(&self) -> bool {
        let p = &self.path;
        let drive = p.as_bytes().get(1) == Some(&b':');
        !(p.is_empty()
            || drive
            || p.starts_with(['/', '~'])
            || p.contains('\\')
            || p.split('/').any(|s| s == ".."))
    }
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
    /// service that several use, or code in a folder they share.
    #[serde(default)]
    pub service: Option<ServiceId>,
    /// What it lives in, where the code shows it: the database of a table (`Supabase`), the system
    /// behind a job or a message (`Inngest`), the storage of a bucket.
    #[serde(default)]
    pub system: Option<String>,
    /// Where it is made. For a part that no code makes (an outside service, a table with no
    /// migration), the first place that uses it.
    pub at: CodeSpot,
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

/// The system map of one inspection, all its repositories together.
///
/// Make one with [`SystemMap::new`]: it puts everything in one order, so the same code gives the
/// same bytes on every run, and it refuses a map that does not hold together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SystemMapWire")]
pub struct SystemMap {
    /// [`SCHEMA_VERSION`] of the build that made the map.
    pub schema_version: u32,
    /// [`ID_VERSION`] of the build that made the map.
    pub id_version: u32,
    pub services: Vec<Service>,
    pub parts: Vec<Part>,
    pub links: Vec<Link>,
    /// What the code does not show. Empty only when nothing was left out.
    pub not_determined: Vec<NotDetermined>,
}

/// Why [`SystemMap::new`] refused a map. Each one is a defect in the code that made it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MapFault {
    #[error("two services have the id {0}")]
    ServiceTwice(ServiceId),
    #[error("two parts have the id {0}")]
    PartTwice(PartId),
    #[error("a service that is not in the map is named: {0}")]
    NoSuchService(ServiceId),
    #[error("a part that is not in the map is named: {0}")]
    NoSuchPart(PartId),
    #[error("a part, a service or a repository has no name")]
    NoName,
    #[error("a path does not stay inside its repository")]
    PathOutside,
    #[error("a line or a count is 0")]
    Zero,
}

impl SystemMap {
    /// The map of `parts` in one fixed order. Links between the same two parts with the same kind
    /// become one that names every place.
    pub fn new(
        mut services: Vec<Service>,
        mut parts: Vec<Part>,
        links: Vec<Link>,
        mut not_determined: Vec<NotDetermined>,
    ) -> Result<Self, MapFault> {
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
            services,
            parts,
            links,
            not_determined,
        };
        map.check()?;
        Ok(map)
    }

    fn check(&self) -> Result<(), MapFault> {
        let mut services = BTreeSet::new();
        for s in &self.services {
            if !services.insert(&s.id) {
                return Err(MapFault::ServiceTwice(s.id.clone()));
            }
            named(&s.repository)?;
            named(&s.name)?;
            s.at.iter().try_for_each(placed)?;
        }
        let in_map = |id: &Option<ServiceId>| match id {
            Some(id) if !services.contains(id) => Err(MapFault::NoSuchService(id.clone())),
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
            placed(&p.at)?;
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

/// The map as it is saved.
#[derive(Deserialize)]
struct SystemMapWire {
    schema_version: u32,
    #[serde(default)]
    id_version: u32,
    #[serde(default)]
    services: Vec<Service>,
    #[serde(default)]
    parts: Vec<Part>,
    #[serde(default)]
    links: Vec<Link>,
    #[serde(default)]
    not_determined: Vec<NotDetermined>,
}

impl From<SystemMapWire> for SystemMap {
    /// Read a saved map as it is. One from a newer build gets its
    /// [`NotDeterminedReason::NewerVersion`] entry, once, however often it is saved and read.
    fn from(wire: SystemMapWire) -> Self {
        let mut map = SystemMap {
            schema_version: wire.schema_version,
            id_version: wire.id_version,
            services: wire.services,
            parts: wire.parts,
            links: wire.links,
            not_determined: wire.not_determined,
        };
        let said = |n: &NotDetermined| n.reason == NotDeterminedReason::NewerVersion;
        if map.is_from_a_newer_build() && !map.not_determined.iter().any(said) {
            let repositories: BTreeSet<&str> = (map.services.iter().map(|s| s.repository.as_str()))
                .chain(map.parts.iter().map(|p| p.repository.as_str()))
                .collect();
            let repository = repositories
                .first()
                .copied()
                .unwrap_or_default()
                .to_string();
            map.not_determined.push(NotDetermined::new(
                repository,
                NotDeterminedReason::NewerVersion,
            ));
        }
        map
    }
}
