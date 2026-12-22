//! Collects the parts, the links and what is not determined of one repository. Everything that
//! enters the map comes through here, so this is the one place where a secret is kept out, a name
//! is cut to its limit and a second sighting of a part becomes the same part.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::system_map::{
    CodeSpot, Link, NotDetermined, NotDeterminedReason, Part, PartId, PartKey, PartKind, ServiceId,
};

use super::limits::{Work, MAX_GAPS, MAX_NAME_CHARS, MAX_PARTS};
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
    /// The service whose code this place is in.
    pub seen_in: Option<ServiceId>,
}

/// What tells two gaps apart: all but the place and the count.
type GapKey = (
    Option<ServiceId>,
    NotDeterminedReason,
    Option<PartKind>,
    Option<String>,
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

pub(super) struct Builder {
    repository: String,
    parts: BTreeMap<PartId, Kept>,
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
    pub parts: Vec<Part>,
    pub links: Vec<Link>,
    pub not_determined: Vec<NotDetermined>,
    pub work: Work,
}

impl Builder {
    pub(super) fn new(repository: &str) -> Self {
        Builder {
            repository: repository.to_string(),
            parts: BTreeMap::new(),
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
        let (whole_name, _) = clean_whole(found.name);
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
            if kept.seen_in.len() < 2 && !kept.seen_in.contains(&found.seen_in) {
                kept.seen_in.push(found.seen_in);
            }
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

    /// Count something the code does not show.
    pub(super) fn gap(&mut self, gap: Gap<'_>) {
        self.work.add(1);
        let subject = gap.subject.map(|s| clean(s).0);
        let key: GapKey = (
            gap.service.clone(),
            gap.reason.clone(),
            gap.part_kind.clone(),
            None,
            None,
            subject.clone(),
        );
        if let Some(entry) = self.gaps.get_mut(&key) {
            entry.count = entry.count.saturating_add(1);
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
            subject,
            at: gap.at,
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
    pub subject: Option<&'a str>,
    pub at: Option<CodeSpot>,
}

impl Gap<'_> {
    pub(super) fn new(reason: NotDeterminedReason) -> Self {
        Gap {
            reason,
            service: None,
            part_kind: None,
            subject: None,
            at: None,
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
