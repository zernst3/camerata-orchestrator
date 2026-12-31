//! The common form of AI tools: what a model is told and what the code runs. It knows no library
//! and no language. A reader fills it, and the comparison sees nothing else.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::inside::Inside;
use super::names::Names;
use super::refused_texts::RefusedTexts;
use super::renames::rules::Renaming;
use super::together::Together;
use crate::client_server::Place;

/// The fields a description names, each with whether the model must give it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DescribedFields {
    pub needed: BTreeMap<String, bool>,
    /// What is said about their values, where the code shows it.
    pub about: BTreeMap<String, About>,
    /// False when the description may name more fields than the code shows.
    pub whole: bool,
    /// It says that the model may give fields it does not name: `additionalProperties: true`.
    pub takes_more: bool,
    /// Names in `required` that `properties` does not have. A model is hardly told about them.
    pub only_required: BTreeSet<String>,
}

impl DescribedFields {
    /// No field, and that is all.
    pub(crate) fn none() -> Self {
        DescribedFields {
            needed: BTreeMap::new(),
            about: BTreeMap::new(),
            whole: true,
            takes_more: false,
            only_required: BTreeSet::new(),
        }
    }

    /// Whether it says something about a field of this name.
    pub(crate) fn describes(&self, name: &str) -> bool {
        self.needed.contains_key(name) && !self.only_required.contains(name)
    }

    /// Note the names that must be there and have no words of their own.
    pub(crate) fn note_only_required(&mut self, described: &BTreeSet<String>) {
        if self.whole {
            let names = self.needed.keys();
            let names = names.filter(|name| !described.contains(*name));
            self.only_required = names.cloned().collect();
        }
    }

    /// Put the fields of another description in. Its own word about a field counts.
    pub(crate) fn add(&mut self, other: DescribedFields) {
        self.whole &= other.whole;
        self.takes_more |= other.takes_more;
        for key in other.needed.keys() {
            self.about.remove(key);
        }
        self.only_required
            .retain(|key| !other.needed.contains_key(key));
        let only = other.only_required.iter();
        let only = only.filter(|key| !self.needed.contains_key(*key));
        self.only_required.extend(only.cloned());
        self.needed.extend(other.needed);
        self.about.extend(other.about);
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(&str) -> bool) {
        self.needed.retain(|key, _| keep(key));
        self.about.retain(|key, _| keep(key));
        self.only_required.retain(|key| keep(key));
    }

    /// The code does not show the fields.
    pub(crate) fn not_shown() -> Self {
        DescribedFields::default()
    }
}

/// What a description says about the value of one field.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct About {
    /// The code may find nothing there: the model may leave it out, and no default stands in.
    pub may_miss: bool,
    /// `None`: not said, or not shown.
    pub kind: Option<ValueKind>,
    /// The only texts the model may give, when they are listed.
    pub values: Option<BTreeSet<String>>,
    /// Only one value is allowed, so that the model says yes to something: `confirm: true`.
    pub is_set: bool,
    /// It takes other kinds as well, and makes this one of them: `z.coerce.number()`.
    pub takes_all: bool,
    /// The fields inside it, when the description shows all of them.
    pub(super) inside: Option<Inside>,
}

impl About {
    /// Whether both say the same of the value itself, whatever is inside.
    pub(super) fn is_like(&self, other: &About) -> bool {
        let plain = |about: &About| {
            (
                about.may_miss,
                about.kind.clone(),
                about.values.clone(),
                about.takes_all,
            )
        };
        plain(self) == plain(other)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueKind {
    Text,
    Number,
    YesOrNo,
    List,
    /// With its fields, when those are all.
    Object(Option<BTreeSet<String>>),
}

/// What the code does with a field at one place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldUse {
    pub how: How,
    /// Whether the code gets there whatever other fields hold.
    pub always: bool,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// It takes something from the value, which fails when there is none.
    Takes {
        /// The name of the member. `None`: `value[0]`.
        name: Option<String>,
        is_call: bool,
        /// `value?.name`: it copes when there is none.
        guarded: bool,
    },
    /// It uses the value in some other way that a missing one does not allow.
    Wants,
    /// It holds the value against this text.
    Is(String),
    /// One of several texts it leaves out: `kind !== "a" && kind !== "b"`.
    LeavesOut(String),
    /// It asks what kind of value it is.
    AsksKind,
    /// It reads the field of this name inside the value, or inside each item of it.
    Inside {
        name: String,
        of_items: bool,
        need: Need,
    },
    /// It gives up at some values.
    Insists(Insists),
    /// It gives up at some texts, whatever the other fields hold.
    Refuses(RefusedTexts),
    /// A schema of the code checks it, and refuses what it does not allow.
    Checked {
        kind: Option<ValueKind>,
        values: Option<BTreeSet<String>>,
        needed: bool,
        /// Whether it turns a text into a number and the like where it can.
        converts: bool,
        /// Whether the code may go on with the arguments once they are refused.
        goes_on: Option<&'static str>,
    },
}

/// The values at which the code gives up: `if (typeof args.body !== "string") throw ..`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Insists {
    /// Every value of another kind than this one. `None`: it asks for no kind.
    pub kind: Option<ValueKind>,
    /// No value at all.
    pub missing: bool,
    /// `false`, `0` and an empty text, as in `if (!args.sure) throw ..`.
    pub no: bool,
    /// It is only asked where something beside the arguments holds:
    /// `if (path.isFolder) { if (!args.sure) throw .. }`.
    pub at_times: bool,
}

/// How a schema of the code checks a field, beside what it says about the value.
#[derive(Clone, Copy)]
pub(super) struct Checks {
    pub(super) needed: bool,
    pub(super) converts: bool,
    pub(super) goes_on: Option<&'static str>,
}

impl FieldUse {
    /// Whether the code always gives up here when the field is missing.
    pub(super) fn is_refused_without(&self) -> bool {
        self.always && matches!(&self.how, How::Insists(at) if at.missing && !at.at_times)
    }

    /// What a schema says that the arguments are checked with.
    pub(super) fn checked(about: &About, checks: Checks, place: Place) -> Self {
        FieldUse {
            how: How::Checked {
                kind: about.kind.clone().filter(|_| !about.takes_all),
                values: about.values.clone().filter(|_| !about.takes_all),
                needed: checks.needed,
                converts: checks.converts,
                goes_on: checks.goes_on,
            },
            always: true,
            place,
        }
    }
}

/// Who runs a described tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunBy {
    /// Code elsewhere, found by the tool's name.
    Code,
    /// The object that describes it holds its code too, so the name cannot differ. With the
    /// fields that code reads, unless a library derives both from one declaration.
    Itself(Option<Box<Run>>),
    /// The object may hold its code or not: it is not shown. With what one of its functions reads
    /// that may be this code.
    NotShown(Option<Box<Held>>),
    /// Code elsewhere, for a tool whose name and fields the provider sets. Only whether code runs
    /// it can be compared.
    CodeForProvider,
    /// The same with the code in the class that describes it, so the name cannot differ.
    CodeBeside,
    /// Not the product: the provider.
    Elsewhere,
    /// It holds no code, so whoever gets the call answers it: a page, as a rule.
    Page(Answer),
}

/// A function in the object of a tool, under a key that does not say that it runs the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub run: Run,
    /// Code calls it on the tool, with the arguments of a call.
    pub is_called: bool,
}

/// Who answers the call of a tool that no code runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The code asks for its name there.
    ByName(Place),
    /// The code there takes every call, whatever its name.
    ForAll(Place),
    /// The code waits there for a name that no model gets, and for this tool nowhere.
    OtherName {
        name: String,
        place: Place,
    },
    NotSeen,
}

/// A name the code asks for among the tools it gives a model beside it, which none of them has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub name: String,
    pub place: Place,
    /// Where the tools are given to the model, and what they are called.
    pub tools: Place,
    pub names: BTreeSet<String>,
    /// False when the code does not show all of them.
    pub whole: bool,
}

/// One tool as the model is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Described {
    pub name: String,
    pub fields: DescribedFields,
    pub by: RunBy,
    pub place: Place,
    /// Where the text of its name stands, when that is a name of its own that more than one place
    /// may use: `name: SEARCH`.
    pub(super) named_at: Option<Place>,
    /// The first place that changes the description after it was written, or that does something
    /// with it that was not understood.
    pub changed: Option<Change>,
    /// Fields that code adds after it was written, as a rule to every tool of a list.
    pub(super) added: BTreeSet<String>,
    /// Whether some code changes it by itself, and not with every tool of its list.
    pub(super) changed_alone: bool,
}

/// A description that is not told as it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub unsure: Unsure,
    /// Whether the name may be another one as well. Otherwise only the fields are open.
    pub renames: bool,
}

/// A list of tools: indexes into [`ToolEnds::described`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolList {
    pub tools: Vec<usize>,
    pub place: Place,
}

/// The names of the fields each tool is described with, by the name of the tool.
pub(super) type FieldsOf = HashMap<String, BTreeSet<String>>;

/// The fields of all of them; two descriptions of one name count as one with the fields of both.
pub(super) fn fields_of(described: &[Described]) -> FieldsOf {
    let mut all = FieldsOf::new();
    for one in described {
        let fields = all.entry(one.name.clone()).or_default();
        fields.extend(one.fields.needed.keys().cloned());
    }
    all
}

/// Whether the code can do without a field it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Need {
    /// It checks the field, or has a value for when it is missing.
    Copes,
    /// It only asks whether the field is larger or smaller than something, which a missing one is
    /// not.
    Compared,
    /// The code that reads it gets other objects as well, and it may be a field of one of those.
    OfOthers,
    /// It sets the field itself before it reads it, but only on some ways.
    SetAtTimes,
    /// It gives the field to code that is not read, which may do without it.
    HandedOn,
    /// It works on the field as if it were there, but in code that is not read, or in a text.
    Taken,
    /// It uses the field as if it were there.
    Needed,
}

/// A field the code reads from the arguments of a tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub need: Need,
    pub place: Place,
    /// It is read only where the field of this name is missing: `args.id ?? args.code`.
    pub instead_of: Option<String>,
    /// The code tries these names one after the other, this field among them.
    pub any_of: Vec<String>,
    /// The code can do without it and goes on with nothing in its place: `args.get("id")`.
    pub leaves_nothing: bool,
    /// Some code asks whether it is there.
    pub is_asked: bool,
    /// A parameter that a call names, so that it fails with any other name: `run(**args)`.
    pub is_parameter: bool,
}

impl Read {
    pub fn new(need: Need, place: Place) -> Self {
        Read {
            need,
            place,
            instead_of: None,
            any_of: Vec::new(),
            leaves_nothing: false,
            is_asked: false,
            is_parameter: false,
        }
    }
}

/// A place where the code does something that was not understood.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsure {
    pub place: Place,
    pub reason: String,
}

/// A use of the name or the arguments of a tool call that was not understood, or code that runs
/// for every name not asked for. A tool may run there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loose {
    pub unsure: Unsure,
    /// The names that can get there.
    pub names: Names,
    /// It goes on, name and arguments as the model gave them, to a server that runs tools.
    pub passed_on: bool,
}

/// What code does with the arguments of one tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum With {
    Arguments,
    Nothing,
    /// It gives them on to code that asks for other tools and does nothing for this one.
    Others,
}

/// The code that runs one tool, and the fields it reads. A field the code gives itself is not
/// listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub name: String,
    pub reads: BTreeMap<String, Read>,
    /// What the tool's own code does with their values.
    pub uses: BTreeMap<String, Vec<FieldUse>>,
    /// The first use of the arguments that was not understood: the code may read other fields, or
    /// get them from elsewhere.
    pub lost: Option<Unsure>,
    /// The lines of its code up to the first place that hands all arguments to code that is not
    /// read, when nothing else is lost. There they are what the model gave.
    pub(super) handed: Option<Place>,
    /// The same in an arm that never runs together with the code found here:
    /// `tool.uri ? remote(args) : local(args)`. It may read a field that is not read here.
    pub other_way: Option<Unsure>,
    /// The code hands all arguments back in its answer: `return { plan: { ...args } }`.
    pub answers_all: bool,
    /// Fields that the code sets in the call before a library runs the tool.
    pub set_on_call: BTreeSet<String>,
    pub place: Place,
}

/// One piece of code that picks what to run by the name of the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dispatch {
    pub runs: Vec<Run>,
    /// Whether it does something with the arguments. Code that only shows a tool call on a page
    /// picks by the name as well and runs nothing.
    pub uses_arguments: bool,
    /// Where it gives up at a name it does not know.
    pub(super) gives_up: Option<GivesUp>,
    pub place: Place,
}

/// Code that picks a tool by its name always gives up at these names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GivesUp {
    pub(super) names: Names,
    /// Other uses of the call, as [`Loose`] has them, on the way there and below. They run no tool
    /// of such a name.
    pub(super) spared: BTreeSet<(Place, String)>,
    /// The list of the one server whose calls come here. Whatever else runs a tool of it, a model
    /// that takes it from this list gets no answer.
    pub(super) serves: Option<Place>,
    /// The files of this code and of all that leads to it.
    pub(super) on_the_way: BTreeSet<String>,
    /// Uses of a call that no way joins with this code. They matter for a tool of no such list.
    pub(super) apart: BTreeSet<(Place, String)>,
}

/// Code or a description that was not read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotRead {
    pub place: Place,
    pub reason: String,
    /// Whether code that runs a tool may stand there. Otherwise only a description does.
    pub hides_code: bool,
}

/// A place where code may put the name of a field into a description, or take it out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Written {
    pub(super) place: Place,
    /// It stands there with a type.
    pub(super) is_field: bool,
    /// It is one of many names in a list.
    pub(super) is_of_many: bool,
}

/// Both ends of the AI tools of one repository.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ToolEnds {
    pub described: Vec<Described>,
    pub lists: Vec<ToolList>,
    pub dispatches: Vec<Dispatch>,
    /// Where else the name of a described tool stands as a text or a key, the first place of each
    /// file: code that is not recognised may run it there.
    pub mentions: BTreeMap<String, Vec<Place>>,
    /// Where code asks for a name and then does nothing for it, by the names.
    pub(super) no_use: Vec<(String, Place)>,
    pub loose: Vec<Loose>,
    /// Files of the repository of which the first takes something from the second.
    pub links: BTreeSet<(String, String)>,
    /// Files that give tools to a model.
    pub asks: BTreeSet<String>,
    pub unread: Vec<NotRead>,
    pub asked: Vec<Asked>,
    /// Names on which the two ends of a tool differ, and where the code may put them into a
    /// description or take them out ([`super::written`]).
    pub(super) written: BTreeMap<String, Vec<Written>>,
    /// Steps that give every field another name, whatever it is called ([`super::renames`]).
    pub(super) renamed: Vec<Renaming>,
    /// Steps that look the name of a tool up in a list and give it the one found there.
    pub(super) names_looked_up: Vec<Renaming>,
    /// Names in question that stand side by side somewhere. Looked for where there is such a step.
    pub(super) together: Together,
    /// The first place where the code says anew which fields a model must give.
    pub(super) required_set: Option<Place>,
    /// What is worth a word about a tool and no difference, by its name.
    pub(super) notes: Vec<(String, Unsure)>,
}

impl ToolEnds {
    /// Add what another reader found in the same repository.
    pub(crate) fn add(&mut self, other: ToolEnds) {
        let before = self.described.len();
        self.described.extend(other.described);
        self.lists.extend(other.lists.into_iter().map(|mut list| {
            for tool in &mut list.tools {
                *tool += before;
            }
            list
        }));
        self.dispatches.extend(other.dispatches);
        self.mentions.extend(other.mentions);
        self.no_use.extend(other.no_use);
        self.loose.extend(other.loose);
        self.links.extend(other.links);
        self.asks.extend(other.asks);
        self.unread.extend(other.unread);
        self.asked.extend(other.asked);
        self.written.extend(other.written);
        self.renamed.extend(other.renamed);
        self.names_looked_up.extend(other.names_looked_up);
        self.together.extend(other.together);
        self.required_set = self.required_set.take().or(other.required_set);
        self.notes.extend(other.notes);
    }

    /// Whether some list has both names side by side ([`super::together`]).
    pub(super) fn stand_together(&self, one: &str, other: &str) -> bool {
        let has = |one: &str, other: &str| {
            let pair = (one.to_string(), other.to_string());
            self.together.contains_key(&pair)
        };
        has(one, other) || has(other, one)
    }

    /// The code that picks by name and does something with the arguments, so it runs tools.
    pub(crate) fn confirmed(&self) -> impl Iterator<Item = &Dispatch> {
        self.dispatches.iter().filter(|d| d.uses_arguments)
    }
}
