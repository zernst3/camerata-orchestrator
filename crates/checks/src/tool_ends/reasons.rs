//! What is said about a use that was not understood. The place is named beside it.

/// What stands at a place of the code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    /// A tool call, or its arguments as a whole.
    Whole,
    /// Several tool calls.
    Calls,
    /// One field of the arguments.
    Field,
    Name,
    /// A text or an answer made from the name.
    OfName,
    /// A text with the arguments in it. Nothing reads a field out of it any more.
    Said,
}

impl What {
    fn is(self) -> &'static str {
        match self {
            What::Whole | What::Said => "the arguments go",
            What::Calls => "the tool calls go",
            What::Field => "a field goes",
            What::Name | What::OfName => "the name goes",
        }
    }

    /// It goes to code that is not read.
    pub(super) fn goes_to(self, callee: &str) -> String {
        goes_to(self.is(), callee)
    }

    /// Something is done with it that no rule knows.
    pub(super) fn is_used(self) -> String {
        format!("{} on in a way that is not followed", self.is())
    }
}

/// Whether all arguments go to code that is not read, and nothing else is unclear.
pub(super) fn is_handed_out(reason: &str) -> bool {
    let to = What::Whole.goes_to("");
    let (before, after) = to.split_once("``").unwrap_or_default();
    (reason.starts_with(before) && reason.ends_with(after))
        || reason == format!("{} to code that is not read", What::Whole.is())
}

fn goes_to(what: &str, callee: &str) -> String {
    let is_short = callee.len() <= 60 && !callee.contains('\n');
    if is_short {
        format!("{what} to `{callee}`, which is not read,")
    } else {
        format!("{what} to code that is not read")
    }
}

/// What a model is told about a tool goes to code that is not read.
pub(super) fn description_goes_to(callee: &str) -> String {
    goes_to("the description goes", callee)
}

pub(super) const DESCRIPTION_USED: &str = "the description goes on in a way that is not followed";
pub(super) const DAMAGED_DESCRIPTION: &str =
    "a part of the file that describes it could not be read";
pub(super) const ONLY_REQUIRED: &str =
    "the description says that a field must be given and does not say what it is";
pub(super) const MAY_HAVE_MORE: &str = "the description may have more fields than the code shows";
pub(super) const MAY_GIVE_MORE: &str =
    "the description lets the model give fields that it does not name";
pub(super) const MAY_HOLD_CODE: &str =
    "its object may hold the code that runs it, and the code does not show it";
pub(super) const NOTHING_SEEN: &str = "no code is seen that runs it";
pub(super) const HANDED_ON: &str =
    "the code hands a field on that the description does not have, and may do without it";
pub(super) const MAY_BE_ONE: &str =
    "one field is described and not read, another is read and not described";
pub(super) const OF_OTHERS: &str =
    "the code gets other objects than the arguments as well, and the description does not have a field it reads";
pub(super) const SET_AT_TIMES: &str =
    "the code may set a field itself, and the description does not have it";
/// The code of the repository gives a tool of a library a field that the model did not.
pub(super) fn set_on_call(field: &str) -> String {
    format!("the code sets `{field}` itself in the call before the tool runs")
}
pub(super) const TWO_DESCRIPTIONS: &str = "two descriptions with one name have different fields";
pub(super) const CHANGED: &str = "the description is changed after it was written";
pub(super) const RENAMED: &str = "code gives every field a name that is made while the app runs";
pub(super) const NAME_LOOKED_UP: &str = "code looks up another name for a tool";
pub(super) const REQUIRED_SET: &str =
    "the code says anew which fields the model must give, for descriptions that are not followed,";
pub(super) const EVERY_OTHER: &str = "code runs for every name that is not asked for";
pub(super) const TESTED: &str = "the name decides what runs in a way that is not followed";
pub(super) const LOOKED_UP: &str = "what runs is looked up by the name and is not shown";
pub(super) const COMPARED: &str = "the name is compared with one the code does not show";
pub(super) const LOADED: &str = "the code of a tool is loaded by its name";
pub(super) const KEYS_READ: &str = "keys of the arguments are read that the code does not show";
pub(super) const CODE_NOT_SHOWN: &str = "the code that runs it is not shown";
pub(super) const NO_CALL: &str = "no call shows which parameter gets the arguments";
pub(super) const CHECKED: &str = "what checks the arguments is not shown in full";
pub(super) const GOES_ON: &str =
    "the check there may refuse what the description allows, and the code may go on without it,";
pub(super) const AT_TIMES: &str = "the code checks the arguments only where a field has some value";
pub(super) const TOO_DEEP: &str = "the arguments go through more functions than are followed";
pub(super) const DAMAGED: &str = "a part of the file could not be read";
pub(super) const PICKED: &str = "the call is picked out of a list by this name";
pub(super) const DECORATED: &str = "a decorator may change what the function gets";

/// Tools of a library that no reader takes.
pub(super) fn tools_of(library: &str) -> String {
    format!("tools given to a model through `{library}`")
}

/// A tool without code of its own.
pub(super) const ANSWERS_ALL: &str =
    "it holds no code, and the code takes the calls of every tool without asking for its name";
pub(super) const NO_ANSWER: &str = "it holds no code, and no code is seen that answers its call";

pub(super) const NAME_IS_MADE: &str = "the name of a tool is made while the app runs";
/// `toolName || "web_fetch"`.
pub(super) const NAME_MAY_CHANGE: &str = "another name that a tool may get while the app runs";
pub(super) const TOOLS_NOT_SHOWN: &str = "a list of tools that the code does not show";
pub(super) const RUNS_NOT_SHOWN: &str = "the code a server runs its tools with";
pub(super) const TOOL_NOT_SHOWN: &str = "a tool that the code does not show";

/// Whether a function that gets a value is one others hand in to be told: `on_tool_call`,
/// `options.onToolCall`, `output_callback`.
pub(super) fn is_callback(callee: &str) -> bool {
    let last = callee.trim_end_matches("?.").rsplit('.').next();
    let words = crate::tool_ends::compare::words(last.unwrap_or_default());
    let is = |word: Option<&String>, known: &str| word.is_some_and(|word| word == known);
    (is(words.first(), "on") && words.len() > 1) || is(words.last(), "callback")
}

/// Whether what stands under `key` only says what happened: `metadata: args`.
pub(super) fn is_record(key: &str) -> bool {
    matches!(key, "metadata" | "meta" | "extra" | "attributes")
}
