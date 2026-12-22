//! What an id is made of. This is the part of the format that can never be repaired later: two
//! inspections of one app are compared by these ids.
//!
//! | What changes in the app | The id |
//! |---|---|
//! | the code moves to another line or file of the same service | stays |
//! | a second service starts to use a table, a bucket, a message or an outside service | stays |
//! | a second place answers an address or makes a table that is there already | stays |
//! | the files are read in another order | stays |
//! | a service is added or a service gets another name | stays |
//! | the part gets another name, kind, system or repository | changes |
//! | a service, or the package that makes a table, moves to another folder | changes |
//!
//! There is a test for each line.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::PartKind;
use crate::fingerprint::fnv1a;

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
pub(super) use id_type;

id_type! {
    /// The stable id of a [`super::Service`]: `service-` and 16 hex digits.
    ServiceId
}

id_type! {
    /// The stable id of a [`super::Part`]: its kind, a dash and 16 hex digits.
    PartId
}

impl ServiceId {
    /// The id of the service in the folder `root` of `repository`. The folder and not the name: a
    /// name in a package file may be missing or used twice, a folder is there once.
    pub fn derive(repository: &str, root: &str) -> Self {
        ServiceId(derived("service", &[repository, root]))
    }
}

/// What tells a part apart from every other part. Never who uses it, and never its file or line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartKey<'a> {
    pub kind: &'a PartKind,
    pub repository: &'a str,
    /// The folder the part is made in:
    ///
    /// - a screen, an endpoint or a job: the folder of the service whose code it is,
    /// - a store or a bucket: the folder of the package whose migrations or schema make it, so the
    ///   `orders` of two databases are two tables. Empty when no code makes it. The folder of code
    ///   that only uses it never belongs here.
    ///
    /// A message and an outside service are made in no folder, so it is not read for them.
    pub home: &'a str,
    /// [`super::Part::system`], when the code shows it: a table `events` in Supabase and one in
    /// ClickHouse are two.
    pub system: Option<&'a str>,
    /// What tells it apart there: `POST /api/checkout`, `public.orders`, `Stripe`. Where the code
    /// does not show a whole name, the name and the file.
    pub name: &'a str,
}

impl PartId {
    pub fn derive(key: &PartKey<'_>) -> Self {
        let home = match key.kind {
            PartKind::Message | PartKind::OutsideService => "",
            _ => key.home,
        };
        let system = key.system.unwrap_or_default();
        PartId(derived(
            key.kind.as_str(),
            &[key.repository, home, system, key.name],
        ))
    }
}

/// `prefix-` and the hash of [`ID_VERSION`], the prefix and the fields. Each field is written with
/// its length, so `("ab", "c")` and `("a", "bc")` differ.
pub(super) fn derived(prefix: &str, fields: &[&str]) -> String {
    let mut text = format!("{ID_VERSION}|{}:{prefix}", prefix.len());
    for field in fields {
        text.push_str(&format!("|{}:{field}", field.len()));
    }
    format!("{prefix}-{:016x}", fnv1a(&text))
}
