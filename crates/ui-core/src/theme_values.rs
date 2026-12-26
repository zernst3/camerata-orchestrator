//! The looks of the app as data: one row per shared value, with what it means and what it is in
//! each look. Nothing in the app reads this yet (#208, #210, #1177).
//!
//! A value is named by what it is for (`text-soft`, `selected-edge`), never by its colour, so a
//! look can change the colour without the name becoming wrong. Every look has every name by the
//! shape of the table: a row holds the three looks side by side.
//!
//! * [`Look::Today`] is what the app looks like now. Each value says where `style.rs` has it, and
//!   a test reads `style.rs` and compares.
//! * [`Look::SciFi`] follows the owner's rules in #1177. Orange is only on the selection.
//! * [`Look::CantusWorks`] takes what `docs/design/2026-10-27_pdf-brand-guide.md` says about the
//!   brand ([`Light::Brand`]). Everything else is marked [`Light::Proposal`].
//!
//! `NEAR` holds the near duplicates: values of `style.rs` that are almost, but not exactly, one of
//! the named ones. They keep today's look exact. In the other looks a near colour, corner, shadow
//! or duration takes the named value it belongs to, and a near size or spacing stays as it is,
//! because a theme never moves anything (ruling Q11). The converter writes that file:
//! `python3 scripts/theme-convert.py names`.

mod color;
mod findings;
mod motion;
mod near;
mod states;
mod surfaces;
mod table;
mod type_and_space;

#[cfg(test)]
mod style_source_tests;
#[cfg(test)]
mod tests;

pub use color::{contrast, flatten, paint_stops, Color};
pub use near::NEAR;

/// A complete look of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    /// The look the app has now.
    Today,
    /// The original sci-fi console look (#1177).
    SciFi,
    /// The light look of the Cantus Works brand (#210).
    CantusWorks,
}

impl Look {
    /// Every look, in the order a selector would show them.
    pub const ALL: [Look; 3] = [Look::Today, Look::SciFi, Look::CantusWorks];

    /// The stable key a stylesheet and a saved setting use.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Look::Today => "today",
            Look::SciFi => "scifi",
            Look::CantusWorks => "cantus-works",
        }
    }

    /// Whether native controls and scrollbars are drawn light or dark. Today the app says nothing.
    #[must_use]
    pub fn color_scheme(self) -> &'static str {
        match self {
            Look::Today => "normal",
            Look::SciFi => "dark",
            Look::CantusWorks => "light",
        }
    }
}

/// What a value is, and so where it may be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// One colour. It works wherever a colour does.
    Color,
    /// A whole background, which may be a gradient. It works only as `background`.
    Paint,
    /// A text size. The same in every look.
    TextSize,
    /// A distance inside or between things. The same in every look.
    Space,
    /// How round a corner is.
    Corner,
    /// A whole `box-shadow` or `text-shadow`.
    Shadow,
    /// How long a change takes. Reduced motion sets it to zero.
    Time,
    /// How a change speeds up and slows down.
    Curve,
    /// How far something moves while it changes. Reduced motion sets it to zero.
    Shift,
    /// A plain number: an opacity or a scale.
    Number,
    /// A list of font families. Only fonts a machine already has.
    Font,
    /// Space between letters.
    Tracking,
    /// `uppercase` or `none`.
    Case,
    /// A `backdrop-filter`.
    Filter,
    /// A short sign drawn before a word, as a CSS string.
    Sign,
}

/// Where today's value is in the running app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The `:root` block of `style.rs` declares this variable.
    Root(&'static str),
    /// The last rule of `style.rs` with this selector declares this property with it.
    Rule(&'static str, &'static str),
    /// The table library's own dark style sets it (chorale-core 0.3.1). `style_says` is what the
    /// `:root` block of `style.rs` declares for it, which has no effect inside a table: the
    /// library declares the same variable on the table itself.
    TableLibrary { style_says: Option<&'static str> },
    /// Today's look has nothing like it. The value is the one that changes nothing.
    NotThereToday,
}

/// Where a value of the light look comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    /// The brand guide has this colour under this name.
    Brand(&'static str),
    /// The repository says nothing about it. The owner has not agreed to it yet.
    Proposal,
}

/// One shared value in all three looks.
#[derive(Clone, Copy, Debug)]
pub struct Value {
    /// What it is called, without the leading dashes.
    pub name: &'static str,
    pub kind: Kind,
    /// What it is for, in plain words.
    pub what: &'static str,
    pub today: &'static str,
    pub source: Source,
    pub scifi: &'static str,
    pub cantus_works: &'static str,
    pub light: Light,
}

impl Value {
    #[must_use]
    pub fn in_look(&self, look: Look) -> &'static str {
        match look {
            Look::Today => self.today,
            Look::SciFi => self.scifi,
            Look::CantusWorks => self.cantus_works,
        }
    }

    /// The CSS variable it is written as. The table library reads its own names, so those keep
    /// their `--chorale-` start.
    #[must_use]
    pub fn css_name(&self) -> String {
        css_name(self.name)
    }
}

/// A value of `style.rs` that is almost one of the named ones.
#[derive(Clone, Copy, Debug)]
pub struct Near {
    pub name: &'static str,
    /// The named value it belongs to.
    pub of: &'static str,
    /// What `style.rs` has, exactly.
    pub today: &'static str,
}

impl Near {
    /// Its value in a look: exact today, and the named value it belongs to in the others. Sizes
    /// and spacing are the same everywhere.
    #[must_use]
    pub fn in_look(&self, look: Look) -> String {
        let same_everywhere = matches!(
            find(self.of).map(|v| v.kind),
            Some(Kind::TextSize | Kind::Space)
        );
        if look == Look::Today || same_everywhere {
            self.today.to_string()
        } else {
            format!("var({})", css_name(self.of))
        }
    }
}

fn css_name(name: &str) -> String {
    if name.starts_with("chorale-") {
        format!("--{name}")
    } else {
        format!("--cam-{name}")
    }
}

/// Every named value, group by group.
pub fn values() -> impl Iterator<Item = &'static Value> {
    groups().into_iter().flat_map(|(_, rows)| rows.iter())
}

/// The named values with the title of their group.
#[must_use]
pub fn groups() -> [(&'static str, &'static [Value]); 6] {
    [
        ("Text, surfaces and lines", surfaces::ROWS),
        ("Actions, hover, focus, selected and messages", states::ROWS),
        ("Severity, decisions and markers", findings::ROWS),
        ("The table", table::ROWS),
        ("Type, spacing, corners and shadows", type_and_space::ROWS),
        ("Motion, screens, overlays and the machine", motion::ROWS),
    ]
}

/// The named value called `name`.
#[must_use]
pub fn find(name: &str) -> Option<&'static Value> {
    values().find(|v| v.name == name)
}

/// The value called `name` in `look`.
#[must_use]
pub fn value_in(look: Look, name: &str) -> Option<&'static str> {
    find(name).map(|v| v.in_look(look))
}

/// The look as CSS variables on `selector`, for example `:root` or `:root[data-look="scifi"]`.
///
/// `selector` has to mean the `<html>` element. A name that points at another name is worked out
/// on the element that declares it: the old names of `style.rs`, such as `--ink`, do so on `:root`,
/// and so do the `NEAR` ones in the new looks. With `data-look` on a `div` inside the page all of
/// those keep today's colours, about 1,250 uses, and dark words meet a dark ground.
#[must_use]
pub fn css_variables(look: Look, selector: &str) -> String {
    let mut out = format!("{selector} {{\n  color-scheme: {};\n", look.color_scheme());
    for (title, rows) in groups() {
        out.push_str(&format!("  /* {title} */\n"));
        for v in rows {
            out.push_str(&format!("  {}: {};\n", v.css_name(), v.in_look(look)));
        }
    }
    out.push_str("  /* Near duplicates */\n");
    for n in NEAR {
        out.push_str(&format!("  {}: {};\n", css_name(n.name), n.in_look(look)));
    }
    out.push_str("}\n");
    out
}

/// The three looks for `docs/design/theme-preview/index.html`, which shows the named values alone.
#[must_use]
pub fn preview_css() -> String {
    let mut out = String::new();
    for look in Look::ALL {
        let block = css_variables(look, &format!(":root[data-look=\"{}\"]", look.key()));
        out.push_str(&block);
    }
    out.push_str(&reduced_motion_css(":root[data-look]"));
    // The near duplicates only exist for style.rs; every one of them has "-near-" in its name.
    let mut named: Vec<&str> = out.lines().collect();
    named.retain(|l| !l.contains("-near-") && !l.contains("/* Near duplicates */"));
    named.join("\n") + "\n"
}

/// What reduced motion changes, for the same selector: nothing takes time, moves or shrinks.
///
/// Today's app has no such rule. Adding this for today's look is a visible change for people who
/// ask their system for less motion, so it is a step of its own in the build plan.
#[must_use]
pub fn reduced_motion_css(selector: &str) -> String {
    let mut out = format!("@media (prefers-reduced-motion: reduce) {{\n  {selector} {{\n");
    for v in values() {
        if let Some(still) = still_value(v) {
            out.push_str(&format!("    {}: {still};\n", v.css_name()));
        }
    }
    for n in NEAR {
        if let Some(still) = find(n.of).and_then(still_value) {
            out.push_str(&format!("    {}: {still};\n", css_name(n.name)));
        }
    }
    out.push_str("  }\n}\n");
    out
}

/// What a value is when nothing may move, or `None` when it has nothing to do with motion.
#[must_use]
pub fn still_value(v: &Value) -> Option<&'static str> {
    match v.kind {
        Kind::Time => Some("0s"),
        Kind::Shift => Some("0px"),
        Kind::Number if v.name == "recede-scale" => Some("1"),
        _ => None,
    }
}

// The short forms the tables are written with.

const fn row(
    name: &'static str,
    kind: Kind,
    what: &'static str,
    now: (&'static str, Source),
    scifi: &'static str,
    light: (&'static str, Light),
) -> Value {
    Value {
        name,
        kind,
        what,
        today: now.0,
        source: now.1,
        scifi,
        cantus_works: light.0,
        light: light.1,
    }
}

const fn root(variable: &'static str, value: &'static str) -> (&'static str, Source) {
    (value, Source::Root(variable))
}

const fn rule(
    selector: &'static str,
    property: &'static str,
    value: &'static str,
) -> (&'static str, Source) {
    (value, Source::Rule(selector, property))
}

const fn library(value: &'static str, style_says: &'static str) -> (&'static str, Source) {
    let style_says = Some(style_says);
    (value, Source::TableLibrary { style_says })
}

const fn library_only(value: &'static str) -> (&'static str, Source) {
    (value, Source::TableLibrary { style_says: None })
}

const fn new_here(value: &'static str) -> (&'static str, Source) {
    (value, Source::NotThereToday)
}

const fn brand(token: &'static str, value: &'static str) -> (&'static str, Light) {
    (value, Light::Brand(token))
}

const fn proposal(value: &'static str) -> (&'static str, Light) {
    (value, Light::Proposal)
}
