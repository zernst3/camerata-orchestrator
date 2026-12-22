//! The open words of the system map: a closed list this build knows and room for every word a
//! later build adds.

use std::fmt;

use serde::{Deserialize, Serialize};

/// A word this build does not know, kept as it was read. Only reading a saved word makes one, so it
/// is never a second spelling of a known word.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnknownWord(String);

impl UnknownWord {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

macro_rules! open_words {
    (
        $(#[$doc:meta])*
        $name:ident { $( $(#[$vdoc:meta])* $variant:ident = $word:literal, )+ }
    ) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(from = "String", into = "String")]
        pub enum $name {
            $( $(#[$vdoc])* $variant, )+
            /// A word from a later build. Show it as it is, never leave it out.
            Unknown(UnknownWord),
        }

        impl $name {
            /// Every word this build knows, in order.
            pub const KNOWN: &'static [$name] = &[ $( $name::$variant, )+ ];

            /// The word as it is saved.
            pub fn as_str(&self) -> &str {
                match self {
                    $( $name::$variant => $word, )+
                    $name::Unknown(word) => word.as_str(),
                }
            }
        }

        impl From<String> for $name {
            fn from(word: String) -> Self {
                match word.as_str() {
                    $( $word => $name::$variant, )+
                    _ => $name::Unknown(UnknownWord(word)),
                }
            }
        }

        impl From<$name> for String {
            fn from(word: $name) -> Self {
                word.as_str().to_string()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

open_words! {
    /// What kind of thing a part is.
    PartKind {
        /// A page or a view a person opens.
        Screen = "screen",
        /// An address the server answers, a server function included.
        Endpoint = "endpoint",
        /// Code that runs with no person waiting: on a schedule or from a queue.
        Job = "job",
        /// A named message or queue between parts.
        Message = "message",
        /// Where records are kept: a table or a collection.
        Store = "store",
        /// Where files are kept.
        Bucket = "bucket",
        /// A service of another company that the app uses.
        OutsideService = "outside_service",
    }
}

open_words! {
    /// What one part does with another. The part that does it is always [`super::Link::from`].
    LinkKind {
        /// A screen or a server address calls a server address or an outside service.
        Calls = "calls",
        /// It reads records or files.
        Reads = "reads",
        /// It adds, changes or deletes records or files.
        Writes = "writes",
        /// It puts a message on its way.
        Sends = "sends",
        /// It is run by a message, or by what an outside service sends to the app.
        Handles = "handles",
    }
}

open_words! {
    /// How a connection was read.
    Certainty {
        /// The code names both ends at the place.
        Exact = "exact",
        /// The map followed the code to get there: an import, a function or a constant.
        Derived = "derived",
    }
}

open_words! {
    /// Why something is not determined.
    NotDeterminedReason {
        /// An address is put together while the app runs.
        AddressBuiltAtRunTime = "address_built_at_run_time",
        /// The name of a table, a bucket, a queue or a message is chosen while the app runs.
        NameBuiltAtRunTime = "name_built_at_run_time",
        /// The address is shown but not the server it goes to.
        BaseAddressNotShown = "base_address_not_shown",
        /// The code shows the use but not whether it reads or writes, or by which method.
        ActionNotShown = "action_not_shown",
        /// The app calls an address and no code in the inspection answers it.
        NoCodeForTarget = "no_code_for_target",
        /// More than one part fits and the code does not show which one.
        MoreThanOneFits = "more_than_one_fits",
        /// Code uses a part and no screen, address or job was seen to reach that code.
        CallerNotShown = "caller_not_shown",
        /// The file is in a language that is not read for the map.
        LanguageNotRead = "language_not_read",
        /// The code uses a framework or a form of routes that is not read for the map.
        FrameworkNotRead = "framework_not_read",
        /// The file could not be read.
        FileNotRead = "file_not_read",
        /// The address held a key or a password. It was left out of the map.
        SecretLeftOut = "secret_left_out",
        /// The work limit of the map was reached.
        LimitReached = "limit_reached",
        /// A newer version of the app made this map, and this one may not know all it says.
        NewerVersion = "newer_version",
        /// The build that made this map did not look for parts or connections of this kind.
        NotLookedFor = "not_looked_for",
        /// The saved map is damaged and could not be read.
        MapNotRead = "map_not_read",
    }
}

open_words! {
    /// Why a main path was not followed.
    NotFollowedReason {
        /// The review is turned off for the project.
        TurnedOff = "turned_off",
        /// The spend limit was reached first.
        SpendLimit = "spend_limit",
        /// The inspection was stopped first.
        Stopped = "stopped",
        /// The review did not finish.
        Failed = "failed",
        /// The code of the path is not in the inspection, or its start is not determined.
        NotShown = "not_shown",
        /// A newer version of the app made this review, and this one may not know all it says.
        NewerVersion = "newer_version",
        /// An older version of the app made this review, and it did not look at all that this one
        /// does.
        OlderVersion = "older_version",
        /// The saved review is damaged and could not be read.
        ReviewNotRead = "review_not_read",
    }
}
