//! How a map and a review are read from a saved inspection. The rule: whatever is saved there, the
//! inspection around it opens, and nothing that this build does not know is lost.
//!
//! - One from a newer build is kept as it was read and is written back like that. What this build
//!   can read of it is shown, with an entry that says a newer build made it. When nothing of it
//!   can be read, it is that entry alone.
//! - One that is damaged opens with an entry that says so and is written back as it was as well.
//! - One from an older build that looked for less gets an entry for what it did not look for.
//!
//! A map or a review that is written back as it was read is not for changing: a change to its
//! fields is not saved. Make a new one instead.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use super::review::{ArchitectureReview, NotFollowed};
use super::{
    LinkKind, NotDetermined, NotDeterminedReason, NotFollowedReason, PartKind, SystemMap,
    REVIEW_COMPLETE_SINCE, REVIEW_SCHEMA_VERSION, SCHEMA_VERSION,
};

/// How what was read stands to this build.
enum Read<T> {
    Known(T),
    /// From a newer build, as far as it can be read.
    Newer(u32, Option<T>),
    Damaged,
}

/// `version` is the version this build writes, `read` the plain reader of the fields.
fn read<T>(
    raw: &Value,
    version: u32,
    read: impl Fn(&Value) -> Result<T, serde_json::Error>,
) -> Read<T> {
    let saved = raw.get("schema_version").and_then(Value::as_u64);
    match saved.map(|v| u32::try_from(v).unwrap_or(u32::MAX)) {
        Some(newer) if newer > version => Read::Newer(newer, read(raw).ok()),
        Some(_) => read(raw).map_or(Read::Damaged, Read::Known),
        None => Read::Damaged,
    }
}

impl Serialize for SystemMap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.kept {
            Some(raw) => raw.serialize(serializer),
            // The writer `#[serde(remote = "Self")]` makes for the fields.
            None => SystemMap::serialize(self, serializer),
        }
    }
}

impl<'de> Deserialize<'de> for SystemMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(deserializer)?;
        // The reader `#[serde(remote = "Self")]` makes for the fields.
        let fields = |raw: &Value| SystemMap::deserialize(raw);
        let (mut map, reason) = match read(&raw, SCHEMA_VERSION, fields) {
            Read::Known(mut map) => {
                map.say_not_looked_for();
                return Ok(map);
            }
            Read::Newer(version, map) => {
                let mut map = map.unwrap_or_else(SystemMap::blank);
                map.schema_version = version;
                (map, NotDeterminedReason::NewerVersion)
            }
            Read::Damaged => (SystemMap::blank(), NotDeterminedReason::MapNotRead),
        };
        map.kept = Some(raw);
        map.say(NotDetermined::new(map.a_repository(), reason));
        Ok(map)
    }
}

impl SystemMap {
    fn blank() -> Self {
        SystemMap {
            schema_version: SCHEMA_VERSION,
            id_version: 0,
            looked_for: super::LookedFor::everything(),
            services: Vec::new(),
            parts: Vec::new(),
            links: Vec::new(),
            not_determined: Vec::new(),
            kept: None,
        }
    }

    /// The repository of an entry that is about the whole map, empty when the map names none.
    fn a_repository(&self) -> String {
        let services = self.services.iter().map(|s| &s.repository);
        let parts = self.parts.iter().map(|p| &p.repository);
        services.chain(parts).min().cloned().unwrap_or_default()
    }

    /// Add an entry about the whole map, once however often the map is saved and read.
    fn say(&mut self, entry: NotDetermined) {
        let said = |n: &NotDetermined| {
            n.reason == entry.reason
                && n.part_kind == entry.part_kind
                && n.link_kind == entry.link_kind
        };
        if !self.not_determined.iter().any(said) {
            self.not_determined.push(entry);
        }
    }

    /// Say which kinds this build knows and the one that made the map did not look for. Without
    /// it, "no cache in the map" would read as "the app has no cache".
    pub(super) fn say_not_looked_for(&mut self) {
        let new =
            |map: &Self| NotDetermined::new(map.a_repository(), NotDeterminedReason::NotLookedFor);
        for kind in PartKind::KNOWN {
            if !self.looked_for.parts.contains(kind) {
                let entry = NotDetermined {
                    part_kind: Some(kind.clone()),
                    ..new(self)
                };
                self.say(entry);
            }
        }
        for kind in LinkKind::KNOWN {
            if !self.looked_for.links.contains(kind) {
                let entry = NotDetermined {
                    link_kind: Some(kind.clone()),
                    ..new(self)
                };
                self.say(entry);
            }
        }
        self.not_determined.sort();
    }
}

impl Serialize for ArchitectureReview {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match &self.kept {
            Some(raw) => raw.serialize(serializer),
            None => ArchitectureReview::serialize(self, serializer),
        }
    }
}

impl<'de> Deserialize<'de> for ArchitectureReview {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(deserializer)?;
        let fields = |raw: &Value| ArchitectureReview::deserialize(raw);
        let (mut review, reason) = match read(&raw, REVIEW_SCHEMA_VERSION, fields) {
            Read::Known(mut review) => {
                if review.schema_version < REVIEW_COMPLETE_SINCE {
                    review.say(NotFollowedReason::OlderVersion);
                }
                return Ok(review);
            }
            Read::Newer(version, review) => {
                let mut review = review.unwrap_or_default();
                review.schema_version = version;
                (review, NotFollowedReason::NewerVersion)
            }
            Read::Damaged => (
                ArchitectureReview::default(),
                NotFollowedReason::ReviewNotRead,
            ),
        };
        review.kept = Some(raw);
        review.say(reason);
        Ok(review)
    }
}

impl ArchitectureReview {
    /// Add an entry about the whole review, once.
    fn say(&mut self, reason: NotFollowedReason) {
        if self.not_followed.iter().any(|n| n.reason == reason) {
            return;
        }
        let repository = self.flows.iter().map(|f| &f.repository).min().cloned();
        self.not_followed.push(NotFollowed {
            name: None,
            repository: repository.unwrap_or_default(),
            service: None,
            reason,
        });
    }
}
