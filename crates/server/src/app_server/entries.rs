//! Reading the lists the agents wrote (#1776): each entry against its shape, then against the
//! code it names.
//!
//! An entry whose shape is broken is asked for once more ([`PartLists::to_repair`]). One that
//! still does not fit is thrown out and counted by its reason. A thrown out address of the server
//! leaves a gap: whatever it was, a call may be meant for it.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};

use camerata_api_types::app_server::{
    Base, Entry, Fields, Gap, Place, RepoLists, Route, Shown, ThrownOut,
};

use super::address;
use super::fit::says_nothing;
use shown::{address_names, address_words, is_route_file, File, Lines};

mod imports;
mod names;
mod shown;
mod sides;

/// The most entries kept for one part. A part is a few hundred kilobytes of code, so one that
/// goes over it is no list of its calls any more.
pub const MAX_ENTRIES: usize = 2_000;

/// The most names one field list keeps.
const MAX_NAMES: usize = 300;

/// The longest reason, name of a setting or name of a field that is kept, in characters.
const MAX_WORDS_CHARS: usize = 200;

/// Why an entry is thrown out. The words follow "thrown out because".
pub const BROKEN: &str = "the entry is not complete";
pub const OTHER_PART: &str = "its file belongs to another part";
pub const NO_FILE: &str = "its file is not in the code";
pub const NO_LINE: &str = "its line is not in the file";
pub const LINE_SHOWS_NOTHING: &str = "its line does not show it";
pub const NOT_IN_CODE: &str = "its address is not in the code";
pub const NO_ROUTER_FILE: &str = "the file of its router is not in the code";

/// What one part of a repository gave.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartLists {
    pub entries: Vec<Entry>,
    pub thrown_out: Vec<ThrownOut>,
    /// What the agent is asked to write again: the file and what is wrong with it.
    pub to_repair: Vec<(String, String)>,
    /// How many list files the agent wrote, usable or not.
    pub files: usize,
    /// Why the part has no list, or not a whole one. Empty when it has.
    pub gaps: Vec<String>,
}

impl PartLists {
    /// Whether the agent is asked once more: a file or an entry could not be used, or it wrote no
    /// list at all.
    pub fn needs_repair(&self) -> bool {
        self.files == 0 || !self.to_repair.is_empty()
    }

    /// The entries of this part it wrote, usable or not.
    fn written(&self) -> usize {
        let refused = self.thrown_out.iter().filter(|t| t.reason != OTHER_PART);
        self.entries.len() + refused.map(|t| t.count).sum::<usize>()
    }
}

/// Whether a file the agent wrote is a list: `app-server-<n>.json`, or any other ending, since a
/// stray name is still a list.
pub fn is_list_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.starts_with("app-server") && name.ends_with(".json")
}

/// The code an entry is checked against.
pub struct Code<'a> {
    /// The repository's files as the agents see them: secret values replaced, lines unchanged.
    files: HashMap<&'a str, File<'a>>,
    /// The paths of the part the entries are for.
    part: HashSet<&'a str>,
    /// Every word of the repository, read when the first entry needs it.
    all_words: OnceCell<HashSet<&'a str>>,
    /// The names that stand for an address, read when the first entry needs them.
    names: OnceCell<HashMap<&'a str, HashSet<&'a str>>>,
    /// What the files lead to.
    reach: names::Reach<'a>,
}

impl<'a> Code<'a> {
    pub fn new(files: &'a [(String, String)], part: impl IntoIterator<Item = &'a str>) -> Self {
        Code {
            files: files
                .iter()
                .map(|(path, text)| (path.as_str(), File::new(path, text)))
                .collect(),
            part: part.into_iter().collect(),
            all_words: OnceCell::new(),
            names: OnceCell::new(),
            reach: names::Reach::default(),
        }
    }

    fn holds(&self, word: &str) -> bool {
        self.all_words
            .get_or_init(|| {
                self.files
                    .values()
                    .flat_map(|f| words_of(f.path).chain(words_of(f.text)))
                    .collect()
            })
            .contains(word)
    }

    /// Whether a file of the server beside `route` may put `word` in front of its addresses. NestJS
    /// makes `v1` out of a version `1`.
    fn puts_in_front(&self, word: &str, route: &str) -> bool {
        let sides = self.reach.sides(&self.files);
        let holds = |file: &File<'a>| {
            let words = file.words();
            words.contains(word) || (word.starts_with('v') && words.contains("enableVersioning"))
        };
        let mut files = self.files.values();
        files.any(|file| holds(file) && !sides.is_the_apps(file.path, route))
    }

    fn names(&self) -> &HashMap<&'a str, HashSet<&'a str>> {
        self.names
            .get_or_init(|| address_names(self.files.values()))
    }

    /// The lines a place names, when they are there and say something.
    fn lines(&self, place: &Place) -> Option<Lines<'a>> {
        let all = self.files.get(place.path.as_str())?.lines();
        Lines::of(all.get(place.line.checked_sub(1)?..place.end_line)?)
    }
}

/// The runs of letters, digits and `_` in `text`.
pub(super) fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
}

/// Whether `text` holds a name spelled exactly like this: `dueDate` is not `due_date`.
pub(crate) fn spells_name(text: &str, name: &str) -> bool {
    let name = name.rsplit('.').next().unwrap_or(name);
    words_of(name).all(|part| words_of(text).any(|word| word == part))
}

/// Whether `text` holds a name (`invoice.due_date`), in any spelling of its word parts.
pub(super) fn holds_name(text: &str, name: &str) -> bool {
    let name = names::parts_of(name.rsplit('.').next().unwrap_or(name));
    words_of(text).any(|word| names::parts_of(word) == name)
}

/// Read the list files among `outputs` (path to text), in the order of their names.
pub fn read(outputs: &BTreeMap<String, String>, code: &Code<'_>) -> PartLists {
    let mut out = PartLists::default();
    let mut counts: BTreeMap<(&'static str, &'static str), usize> = BTreeMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut broken_file = None;
    for (key, text) in outputs {
        if !is_list_file(key) {
            continue;
        }
        let name = key.rsplit('/').next().unwrap_or(key);
        out.files += 1;
        let items = match items_of(text) {
            Ok(items) => items,
            Err(why) => {
                broken_file = Some(format!("the list {name} {why}"));
                out.to_repair.push((key.clone(), why));
                continue;
            }
        };
        let mut problems = Vec::new();
        for (index, item) in items.iter().enumerate() {
            match one(item, code) {
                Ok(entry) => {
                    if out.entries.len() == MAX_ENTRIES {
                        broken_file = Some(format!("it wrote more than {MAX_ENTRIES} entries"));
                        break;
                    }
                    let written = serde_json::to_string(&entry).unwrap_or_default();
                    if seen.insert(written) {
                        out.entries.push(entry);
                    }
                }
                Err(refused) => {
                    *counts.entry((kind_of(item), refused.reason)).or_default() += 1;
                    if refused.reason != OTHER_PART {
                        problems.push(format!("entry {}: {}", index + 1, refused.words));
                    }
                }
            }
        }
        if !problems.is_empty() {
            out.to_repair.push((key.clone(), first_few(&problems)));
        }
    }
    if out.files == 0 {
        out.gaps.push("it gave no list".to_string());
    }
    out.gaps.extend(broken_file);
    out.thrown_out = counts
        .into_iter()
        .map(|((kind, reason), count)| ThrownOut {
            kind: kind.to_string(),
            reason: reason.to_string(),
            count,
        })
        .collect();
    out
}

/// Read the lists of a conversation, step by step. A later version of a file replaces the earlier
/// one, but a right entry it leaves out stays, and one that was wrong and is not there any more
/// leaves a gap: nobody can say whether it was mended or forgotten.
pub fn read_steps<'s>(
    steps: impl IntoIterator<Item = &'s BTreeMap<String, String>>,
    code: &Code<'_>,
) -> PartLists {
    let mut written = BTreeMap::new();
    let mut versions = Vec::new();
    for step in steps {
        let lists = || step.iter().filter(|(file, _)| is_list_file(file));
        if lists().next().is_some() {
            written.extend(lists().map(|(k, v)| (k.clone(), v.clone())));
            versions.push(read(&written, code));
        }
    }
    let Some(mut last) = versions.pop() else {
        return read(&written, code);
    };
    let most = versions.iter().map(PartLists::written).max().unwrap_or(0);
    for entry in versions.into_iter().flat_map(|v| v.entries) {
        let same = |e: &Entry| e.kind() == entry.kind() && e.place() == entry.place();
        if last.entries.len() < MAX_ENTRIES && !last.entries.iter().any(same) {
            last.entries.push(entry);
        }
    }
    if last.written() < most {
        last.gaps
            .push("it left out entries when it was asked again".to_string());
    }
    last
}

/// The entries of one file: a list, or an object that holds `entries`.
fn items_of(text: &str) -> Result<Vec<serde_json::Value>, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("is not valid JSON: {e}"))?;
    let list = value.get("entries").unwrap_or(&value);
    list.as_array()
        .cloned()
        .ok_or_else(|| "must hold a JSON array of entries".to_string())
}

/// The first few problems of a file, and how many more there are.
fn first_few(problems: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut words = problems[..problems.len().min(SHOWN)].join("; ");
    if problems.len() > SHOWN {
        words.push_str(&format!("; and {} more", problems.len() - SHOWN));
    }
    words
}

fn kind_of(item: &serde_json::Value) -> &'static str {
    match item.get("kind").and_then(serde_json::Value::as_str) {
        Some("call") => "call",
        Some("route") => "route",
        Some("mount") => "mount",
        Some("rewrite") => "rewrite",
        _ => "entry",
    }
}

/// An entry that is thrown out: the reason it is counted under and the words for the agent.
struct Refused {
    reason: &'static str,
    words: String,
}

fn refused(reason: &'static str) -> Refused {
    Refused {
        reason,
        words: reason.to_string(),
    }
}

fn broken(words: impl Into<String>) -> Refused {
    Refused {
        reason: BROKEN,
        words: words.into(),
    }
}

/// Read one entry and check it against the code.
fn one(item: &serde_json::Value, code: &Code<'_>) -> Result<Entry, Refused> {
    let mut item = item.clone();
    // An entry on one line may leave its last line out.
    if let Some(map) = item.as_object_mut() {
        if map.get("end_line").is_none_or(serde_json::Value::is_null) {
            if let Some(line) = map.get("line").cloned() {
                map.insert("end_line".to_string(), line);
            }
        }
    }
    let mut entry: Entry = serde_json::from_value(item).map_err(|e| broken(e.to_string()))?;
    fit(&mut entry, code)?;
    Ok(entry)
}

/// An entry somebody else read, held against the code as [`read`] does for an agent's own. The
/// error is why it does not fit.
pub fn reread(mut entry: Entry, code: &Code<'_>) -> Result<Entry, String> {
    fit(&mut entry, code).map_err(|refused| refused.words)?;
    Ok(entry)
}

/// Bring an entry into the spelling of the lists and hold it against the code.
fn fit(entry: &mut Entry, code: &Code<'_>) -> Result<(), Refused> {
    if let Entry::Route(route) = entry {
        leave_out_path_parameters(route, code);
    }
    tidy(entry)?;
    check(entry, code)?;
    names::hold_against_code(entry, code);
    Ok(())
}

/// Bring every value of an entry into the one spelling the lists keep, with secret values
/// replaced.
fn tidy(entry: &mut Entry) -> Result<(), Refused> {
    match entry {
        Entry::Call(call) => {
            tidy_place(&mut call.place);
            tidy_method(&mut call.method)?;
            tidy_address(&mut call.address)?;
            tidy_base(&mut call.base, &mut call.address)?;
            tidy_fields(&mut call.sends)?;
            tidy_fields(&mut call.reads)
        }
        Entry::Route(route) => {
            tidy_place(&mut route.place);
            tidy_method(&mut route.method)?;
            tidy_address(&mut route.address)?;
            tidy_fields(&mut route.needs)?;
            tidy_fields(&mut route.gives)
        }
        Entry::Rewrite(rewrite) => {
            tidy_place(&mut rewrite.place);
            tidy_address(&mut rewrite.address)?;
            tidy_address(&mut rewrite.to)?;
            tidy_base(&mut rewrite.base, &mut rewrite.to)
        }
        Entry::Mount(mount) => {
            tidy_place(&mut mount.place);
            tidy_address(&mut mount.address)?;
            match &mut mount.file {
                Shown::Shown(file) => {
                    *file = plain_path(file);
                    Ok(())
                }
                Shown::NotShown { not_shown } => tidy_reason(not_shown),
            }
        }
    }
}

/// A part of the address is no field: the call gives it by its address. The ones a prefix brings
/// are known by where the lines read them.
///
/// The body may need a field with the same name. A name is left out without a word only when the
/// lines read it from the path and read nothing from a body; otherwise the list is not whole.
fn leave_out_path_parameters(route: &mut Route, code: &Code<'_>) {
    let Shown::Shown(needs) = &mut route.needs else {
        return;
    };
    let own = route
        .address
        .get()
        .map_or_else(Vec::new, |a| address::parameters(a));
    let place = Place {
        path: plain_path(&route.place.path),
        ..route.place.clone()
    };
    let lines = code.lines(&place);
    let reads_a_body = lines.as_ref().is_none_or(shown::Lines::name_a_body);
    let (path, body) = lines.map_or_else(Default::default, |l| l.read_from_path_and_body());
    let mut in_doubt = false;
    needs.names.retain(|name| {
        let name = name.trim().trim_end_matches('?');
        let keeps = body.contains(name) || !(own.contains(&name) || path.contains(name));
        in_doubt |= !keeps && (reads_a_body || !path.contains(name));
        keeps
    });
    needs.all &= !in_doubt;
}

fn plain_path(path: &str) -> String {
    path.trim().trim_start_matches("./").to_string()
}

fn tidy_place(place: &mut Place) {
    place.path = plain_path(&place.path);
}

/// Text of the agent's own, on one line, cut to a length and with secret values replaced.
fn own_words(text: &str) -> String {
    let mut words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    crate::onboard::redact::redact_string(&mut words);
    words.chars().take(MAX_WORDS_CHARS).collect()
}

fn tidy_reason(reason: &mut String) -> Result<(), Refused> {
    *reason = own_words(reason);
    if reason.is_empty() {
        return Err(broken("`not_shown` needs its reason"));
    }
    Ok(())
}

fn tidy_method(method: &mut Shown<String>) -> Result<(), Refused> {
    let word = match method {
        Shown::Shown(word) => word,
        Shown::NotShown { not_shown } => return tidy_reason(not_shown),
    };
    let upper = word.trim().to_ascii_uppercase();
    *word = match upper.as_str() {
        "*" | "ALL" | "ANY" => "*".to_string(),
        w if !w.is_empty() && w.len() <= 20 && w.bytes().all(|b| b.is_ascii_uppercase()) => upper,
        _ => return Err(broken("`method` is no HTTP method")),
    };
    Ok(())
}

fn tidy_address(address: &mut Shown<String>) -> Result<(), Refused> {
    match address {
        Shown::Shown(text) => {
            let mut one =
                address::normal(text).map_err(|why| broken(format!("the address {why}")))?;
            crate::onboard::redact::redact_string(&mut one);
            *text = one;
            Ok(())
        }
        Shown::NotShown { not_shown } => tidy_reason(not_shown),
    }
}

/// A host keeps its scheme, name and port. A path behind it goes in front of the address.
fn tidy_base(base: &mut Base, address: &mut Shown<String>) -> Result<(), Refused> {
    match base {
        Base::SameOrigin => Ok(()),
        Base::NotShown(reason) => tidy_reason(reason),
        Base::Setting(name) => {
            *name = own_words(name);
            if name.is_empty() {
                return Err(broken("`setting` needs the name of the setting"));
            }
            Ok(())
        }
        Base::Host(written) => {
            let (scheme, rest) = written
                .trim()
                .split_once("://")
                .ok_or_else(|| broken("`host` needs its scheme, such as https://"))?;
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let (host, path) = rest.split_at(end);
            // `user:password@host`: only the host is kept.
            let host = host.rsplit('@').next().unwrap_or(host);
            if host.is_empty() || scheme.is_empty() {
                return Err(broken("`host` names no host"));
            }
            if let Shown::Shown(text) = address {
                let whole = format!("{path}{text}");
                *text =
                    address::normal(&whole).map_err(|why| broken(format!("the address {why}")))?;
            }
            *written = own_words(&format!("{scheme}://{host}").to_ascii_lowercase());
            Ok(())
        }
    }
}

fn tidy_fields(fields: &mut Shown<Fields>) -> Result<(), Refused> {
    let fields = match fields {
        Shown::Shown(fields) => fields,
        Shown::NotShown { not_shown } => return tidy_reason(not_shown),
    };
    let mut names: Vec<String> = Vec::new();
    for name in &fields.names {
        // `items[].id` and `items.id` are one name; so are `note?` and `note`.
        let name = own_words(&name.replace("[]", "").replace('?', ""));
        let name = name.trim_matches('.').to_string();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
        if names.len() == MAX_NAMES {
            fields.all = false;
            break;
        }
    }
    fields.names = names;
    Ok(())
}

/// What Supabase puts in front of every function's name. No code writes it.
const PLATFORM_BEGINNING: &str = "/functions/v1/";

/// Check an entry against the file and the lines it names.
fn check(entry: &Entry, code: &Code<'_>) -> Result<(), Refused> {
    let place = entry.place();
    let Some(file) = code.files.get(place.path.as_str()) else {
        return Err(refused(NO_FILE));
    };
    if !code.part.contains(place.path.as_str()) {
        return Err(refused(OTHER_PART));
    }
    if place.line == 0 || place.end_line < place.line || place.end_line > file.lines().len() {
        return Err(refused(NO_LINE));
    }
    let Some(lines) = code.lines(place) else {
        // `export { GET, POST } from "./auth"`: the file's own path is the address.
        if matches!(entry, Entry::Route(_)) && is_route_file(file.path) {
            return Ok(());
        }
        return Err(refused(LINE_SHOWS_NOTHING));
    };
    let address = match entry {
        Entry::Call(call) => &call.address,
        Entry::Route(route) => &route.address,
        Entry::Mount(mount) => &mount.address,
        Entry::Rewrite(rewrite) => &rewrite.address,
    }
    .get();
    let mut words = address_words(address);
    if address.is_some_and(|a| a.starts_with(PLATFORM_BEGINNING)) {
        words.retain(|w| !words_of(PLATFORM_BEGINNING).any(|own| own == *w));
    }
    let in_file = |w: &&str| file.words().contains(*w);
    // An address the app calls may be put together from a constant of another file. A server
    // writes its address where it answers, or its file's own path is the address.
    let may_be_elsewhere = matches!(entry, Entry::Call(_));
    // `/api` and `/v1` may be put in front of every address by a setting of the framework.
    let is_put_in_front = |w: &str| {
        matches!(entry, Entry::Route(_)) && says_nothing(w) && code.puts_in_front(w, file.path)
    };
    if !words
        .iter()
        .all(|w| in_file(w) || (may_be_elsewhere && code.holds(w)) || is_put_in_front(w))
    {
        return Err(refused(NOT_IN_CODE));
    }
    let in_path = || words.iter().any(|w| file.path_words().contains(w));
    let shown = match (entry, address) {
        // What the code does not show cannot be looked for.
        (Entry::Call(_) | Entry::Mount(_) | Entry::Rewrite(_), _) if words.is_empty() => true,
        (Entry::Call(_), _) => {
            lines.show_one_of(&words) || lines.lead_to(&words, file, code.names())
        }
        (Entry::Mount(_), _) => lines.show_one_of(&words) || in_path(),
        (Entry::Rewrite(_), _) => lines.show_one_of(&words),
        (Entry::Route(route), address) => {
            lines.show_one_of(&words)
                || (!words.is_empty() && in_path())
                || route.method.get().is_some_and(|m| lines.show_method(m))
                || address.is_none_or(|a| {
                    lines.quote(a) || (words.is_empty() && is_route_file(file.path))
                })
        }
    };
    if !shown {
        return Err(refused(LINE_SHOWS_NOTHING));
    }
    if let Entry::Mount(mount) = entry {
        if mount
            .file
            .get()
            .is_some_and(|f| !code.files.contains_key(f.as_str()))
        {
            return Err(refused(NO_ROUTER_FILE));
        }
    }
    Ok(())
}

/// Put the lists of every part together to the repository's. `parts` are the part's name and what
/// it gave; `None` for a part that was not reviewed.
pub fn join(parts: impl IntoIterator<Item = (String, Option<PartLists>)>) -> RepoLists {
    let mut out = RepoLists::default();
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (part, lists) in parts {
        let gap = |reason: String| Gap {
            part: part.clone(),
            reason,
            only_calls: false,
        };
        let Some(lists) = lists else {
            out.gaps.push(gap("it was not reviewed".to_string()));
            continue;
        };
        for t in lists.thrown_out {
            *counts.entry((t.kind, t.reason)).or_default() += t.count;
        }
        out.gaps.extend(lists.gaps.into_iter().map(gap));
        out.entries.extend(lists.entries);
    }
    out.entries
        .sort_by(|a, b| (a.place(), a.kind()).cmp(&(b.place(), b.kind())));
    out.thrown_out = counts
        .into_iter()
        .map(|((kind, reason), count)| ThrownOut {
            kind,
            reason,
            count,
        })
        .collect();
    out
}

#[cfg(test)]
mod framework_tests;
#[cfg(test)]
mod tests;
