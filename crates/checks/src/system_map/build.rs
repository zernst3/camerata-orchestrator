//! Collects the parts, the links and what is not determined of one repository. Everything that
//! enters the map comes through here, so this is the one place where a secret is kept out, a name
//! is cut to its limit and a second sighting of a part becomes the same part.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::system_map::{
    Certainty, CodeSpot, Link, LinkKind, NotDetermined, NotDeterminedReason, Part, PartId, PartKey,
    PartKind, Service, ServiceId,
};

use super::limits::{Work, MAX_GAPS, MAX_LINKS, MAX_NAME_CHARS, MAX_PARTS};
use super::links::Miss;
use super::services::{folders_above, Services};

/// A part as a reader of the code found it.
pub(super) struct Found<'a> {
    pub kind: PartKind,
    pub name: &'a str,
    /// The folder of the package that makes it ([`super::services::Services::folder_of`]). It is
    /// part of the id, so it never comes from code that only uses the part.
    pub home: &'a str,
    /// What the map shows beside the name.
    pub system: Option<&'a str>,
    /// The system as it goes into the id: only when it tells the part apart from another one of
    /// this name in the same folder. What another file says must not change it.
    pub apart: Option<&'a str>,
    pub at: CodeSpot,
    /// Whether the part is made here. A place that only uses it is not kept beside the first.
    pub made: bool,
    /// The file, for parts whose name alone does not tell two of them apart.
    pub told_apart: Option<&'a str>,
    /// The service whose code this place is in.
    pub seen_in: Option<ServiceId>,
}

/// What tells two gaps apart: all but the place and the count.
type GapKey = (
    Option<ServiceId>,
    NotDeterminedReason,
    Option<PartKind>,
    Option<LinkKind>,
    Option<PartId>,
    Option<String>,
);

struct Kept {
    part: Part,
    /// The places that make it.
    made_at: BTreeSet<CodeSpot>,
    /// The services whose code was seen to use it, at most two: more than one is all that counts.
    seen_in: Vec<Option<ServiceId>>,
}

/// What a schedule runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Does {
    /// It calls this path of the app.
    Address(String),
    Sql(String),
    /// The steps of a workflow, which are not read.
    Steps,
    /// It runs the `scheduled` function of this file.
    Worker(Option<String>),
}

/// A job from a settings file or a migration, with what it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Schedule {
    pub job: PartId,
    pub at: CodeSpot,
    pub does: Does,
}

pub(super) struct Builder {
    repository: String,
    parts: BTreeMap<PartId, Kept>,
    /// By kind and name, then by the folder it is made in.
    by_name: BTreeMap<(PartKind, String), BTreeMap<String, Vec<PartId>>>,
    pub(super) schedules: Vec<Schedule>,
    /// The outside services that JavaScript and TypeScript import, at the first place.
    pub(super) imported: BTreeMap<&'static str, CodeSpot>,
    /// The hosts that a request in JavaScript or TypeScript names, for the places that `links/` does
    /// not take for a call.
    pub(super) hosts: Vec<(String, CodeSpot)>,
    /// The places that it does, by the name of the service.
    called: BTreeSet<(String, String, u32)>,
    /// Libraries that `links/` follows. Each is said when no part of its kind came out of it.
    pub(super) followed: Vec<(&'static str, PartKind, CodeSpot)>,
    links: Vec<Link>,
    gaps: BTreeMap<GapKey, NotDetermined>,
    /// Parts and gaps past their limits.
    over: u32,
    /// The folders with a schema or SQL that makes tables, and whose code that is.
    tables_of: (BTreeSet<String>, BTreeSet<Option<ServiceId>>),
    pub(super) work: Work,
}

/// What one repository gives to the map.
pub(super) struct Collected {
    pub services: Vec<Service>,
    pub parts: Vec<Part>,
    pub links: Vec<Link>,
    pub not_determined: Vec<NotDetermined>,
    pub work: Work,
}

impl Kept {
    fn see(&mut self, service: Option<ServiceId>) {
        if self.seen_in.len() < 2 && !self.seen_in.contains(&service) {
            self.seen_in.push(service);
        }
    }
}

impl Builder {
    pub(super) fn new(repository: &str) -> Self {
        Builder {
            repository: repository.to_string(),
            parts: BTreeMap::new(),
            by_name: BTreeMap::new(),
            schedules: Vec::new(),
            imported: BTreeMap::new(),
            hosts: Vec::new(),
            called: BTreeSet::new(),
            followed: Vec::new(),
            links: Vec::new(),
            gaps: BTreeMap::new(),
            over: 0,
            work: Work::default(),
            tables_of: Default::default(),
        }
    }

    /// Whether some file names the tables that code at `path` may use: one of the same folder or of
    /// a folder above, of the same service or of a shared package.
    pub(super) fn has_tables_for(&self, path: &str, services: &Services) -> bool {
        let (folders, of) = &self.tables_of;
        of.contains(&None)
            || of.contains(&services.of(path))
            || folders_above(path).any(|folder| folders.contains(folder))
    }

    /// Add a part, or one more sighting of it. `None` when it is past the limit.
    pub(super) fn part(&mut self, found: Found<'_>) -> Option<PartId> {
        self.work.add(1);
        if found.kind == PartKind::Store && found.made {
            let (folders, of) = &mut self.tables_of;
            if !folders.contains(found.home) {
                folders.insert(found.home.to_string());
            }
            of.insert(found.seen_in.clone());
        }
        let (name, secret) = clean(found.name);
        // The whole name is only hashed, but a secret in it would still tell two maps apart.
        let (mut whole_name, _) = clean_whole(found.name);
        if let Some(file) = found.told_apart {
            whole_name.push('\n');
            whole_name.push_str(file);
        }
        let id = PartId::derive(&PartKey {
            kind: &found.kind,
            repository: &self.repository,
            home: found.home,
            system: found.apart,
            name: &whole_name,
        });
        if secret {
            self.gap(Gap {
                part_kind: Some(found.kind.clone()),
                service: found.seen_in.clone(),
                at: Some(found.at.clone()),
                ..Gap::new(NotDeterminedReason::SecretLeftOut)
            });
        }
        if let Some(kept) = self.parts.get_mut(&id) {
            if found.made {
                kept.made_at.insert(found.at.clone());
            }
            if found.at < kept.part.at {
                kept.part.at = found.at;
            }
            kept.see(found.seen_in);
            return Some(id);
        }
        if self.parts.len() >= MAX_PARTS {
            self.over = self.over.saturating_add(1);
            return None;
        }
        let part = Part {
            id: id.clone(),
            kind: found.kind,
            name,
            repository: self.repository.clone(),
            service: None,
            system: found.system.map(str::to_string),
            at: found.at.clone(),
            also_at: Vec::new(),
        };
        let by_name = (part.kind.clone(), part.name.clone());
        let of_name = self.by_name.entry(by_name).or_default();
        let of_folder = of_name.entry(found.home.to_string()).or_default();
        of_folder.push(id.clone());
        self.parts.insert(
            id.clone(),
            Kept {
                part,
                made_at: found.made.then_some(found.at).into_iter().collect(),
                seen_in: vec![found.seen_in],
            },
        );
        Some(id)
    }

    /// One more use of a part that is there, by code of `service`.
    pub(super) fn seen(&mut self, part: &PartId, service: Option<ServiceId>) {
        if let Some(kept) = self.parts.get_mut(part) {
            kept.see(service);
        }
    }

    /// The parts of one kind and name that `fits` takes by their system: the ones made in `folder`,
    /// or without any the first two of the others.
    pub(super) fn of_name(
        &self,
        kind: &PartKind,
        name: &str,
        folder: &str,
        fits: impl Fn(Option<&str>) -> bool,
    ) -> Vec<PartId> {
        let key = (kind.clone(), clean(name).0);
        let Some(folders) = self.by_name.get(&key) else {
            return Vec::new();
        };
        let system = |id: &PartId| self.parts.get(id).and_then(|k| k.part.system.as_deref());
        let fit = |id: &&PartId| fits(system(id));
        let near: Vec<PartId> = folders
            .get(folder)
            .into_iter()
            .flatten()
            .filter(fit)
            .take(2)
            .cloned()
            .collect();
        if !near.is_empty() {
            return near;
        }
        let all = folders.values().flatten();
        all.filter(fit).take(2).cloned().collect()
    }

    /// `links/` takes `at` for a call of the outside service `name`.
    pub(super) fn call_of(&mut self, name: &str, at: &CodeSpot) {
        let place = (name.to_string(), at.path.clone(), at.line);
        self.called.insert(place);
    }

    /// Whether the request at `at` is one of them. A call that is written on several lines is known
    /// by the first one.
    pub(super) fn is_call_of(&self, name: &str, at: &CodeSpot) -> bool {
        const LINES: u32 = 5;
        let on = |line| (name.to_string(), at.path.clone(), line);
        let near = on(at.line.saturating_sub(LINES))..=on(at.line);
        self.called.range(near).next().is_some()
    }

    /// The kinds of the parts, each with the services whose code uses one.
    pub(super) fn kinds(&self) -> BTreeSet<(PartKind, Option<ServiceId>)> {
        let of = |kept: &Kept| {
            let kind = kept.part.kind.clone();
            let seen_in = kept.seen_in.clone().into_iter();
            seen_in.map(move |service| (kind.clone(), service))
        };
        self.parts.values().flat_map(of).collect()
    }

    /// Whether a framework of this name is said to be not read already.
    pub(super) fn names_framework(&self, name: &str, kind: &PartKind) -> bool {
        self.gaps.values().any(|n| {
            n.reason == NotDeterminedReason::FrameworkNotRead
                && n.part_kind.as_ref() == Some(kind)
                && (n.subject.as_deref()).is_some_and(|s| s.eq_ignore_ascii_case(name))
        })
    }

    pub(super) fn kind_of(&self, part: &PartId) -> Option<PartKind> {
        self.parts.get(part).map(|k| k.part.kind.clone())
    }

    pub(super) fn name_of(&self, part: &PartId) -> Option<String> {
        self.parts.get(part).map(|k| k.part.name.clone())
    }

    /// Connect two parts of the map.
    pub(super) fn link(
        &mut self,
        from: &PartId,
        to: &PartId,
        kind: LinkKind,
        at: CodeSpot,
        certainty: Certainty,
    ) {
        self.work.add(1);
        if self.links.len() >= MAX_LINKS {
            self.over = self.over.saturating_add(1);
            return;
        }
        self.links.push(Link {
            from: from.clone(),
            to: to.clone(),
            kind,
            certainty,
            at,
            also_at: Vec::new(),
        });
    }

    /// Count something the code does not show.
    pub(super) fn gap(&mut self, gap: Gap<'_>) {
        self.work.add(1);
        let subject = gap.subject.map(|s| clean(&s).0);
        let key: GapKey = (
            gap.service.clone(),
            gap.reason.clone(),
            gap.part_kind.clone(),
            gap.link_kind.clone(),
            gap.part.clone(),
            subject.clone(),
        );
        if let Some(entry) = self.gaps.get_mut(&key) {
            entry.count = entry.count.saturating_add(gap.count);
            if gap.at.is_some() && (entry.at.is_none() || gap.at < entry.at) {
                entry.at = gap.at;
            }
            return;
        }
        if self.gaps.len() >= MAX_GAPS {
            self.over = self.over.saturating_add(1);
            return;
        }
        let entry = NotDetermined {
            service: gap.service,
            part_kind: gap.part_kind,
            link_kind: gap.link_kind,
            part: gap.part,
            subject,
            at: gap.at,
            count: gap.count,
            ..NotDetermined::new(&self.repository, gap.reason)
        };
        self.gaps.insert(key, entry);
    }

    pub(super) fn finish(self) -> Collected {
        let mut not_determined: Vec<NotDetermined> = self.gaps.into_values().collect();
        if self.over > 0 {
            not_determined.push(NotDetermined {
                count: self.over,
                ..NotDetermined::new(&self.repository, NotDeterminedReason::LimitReached)
            });
        }
        let parts = self
            .parts
            .into_values()
            .map(|mut kept| {
                if let [only] = kept.seen_in.as_slice() {
                    kept.part.service = only.clone();
                }
                // The first place that makes it, and not one that uses it, is the one to show.
                if let Some(first) = kept.made_at.pop_first() {
                    kept.part.at = first;
                    kept.part.also_at = kept.made_at.into_iter().collect();
                }
                kept.part
            })
            .collect();
        Collected {
            services: Vec::new(),
            parts,
            links: self.links,
            not_determined,
            work: self.work,
        }
    }
}

/// Something the code does not show, as a reader found it.
pub(super) struct Gap<'a> {
    pub reason: NotDeterminedReason,
    pub service: Option<ServiceId>,
    pub part_kind: Option<PartKind>,
    pub link_kind: Option<LinkKind>,
    /// The end that is known.
    pub part: Option<PartId>,
    pub subject: Option<Cow<'a, str>>,
    pub at: Option<CodeSpot>,
    pub count: u32,
}

impl Gap<'_> {
    pub(super) fn new(reason: NotDeterminedReason) -> Self {
        Gap {
            reason,
            service: None,
            part_kind: None,
            link_kind: None,
            part: None,
            subject: None,
            at: None,
            count: 1,
        }
    }

    /// The gap of an end that is not shown.
    pub(super) fn of(miss: Miss) -> Self {
        Gap {
            part_kind: miss.kind,
            subject: miss.subject.map(Cow::Owned),
            ..Gap::new(miss.reason)
        }
    }
}

/// A name as the map may hold it, and whether a secret was taken out of it.
fn clean(text: &str) -> (String, bool) {
    let (mut text, secret) = clean_whole(text);
    if text.chars().count() > MAX_NAME_CHARS {
        text = text.chars().take(MAX_NAME_CHARS - 3).collect();
        text.push_str("...");
    }
    (text, secret)
}

fn clean_whole(text: &str) -> (String, bool) {
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if camerata_secrets::detect_client_secrets(&one_line).is_empty() {
        let blank = one_line.is_empty();
        return (if blank { UNNAMED.into() } else { one_line }, false);
    }
    // Not the redacted form: it keeps the first and last characters of the value.
    (SECRET_NAME.to_string(), true)
}

/// The name of a part whose code gives it an empty one.
const UNNAMED: &str = "(no name)";
/// The name of a part whose own name holds a secret.
const SECRET_NAME: &str = "(name left out)";
