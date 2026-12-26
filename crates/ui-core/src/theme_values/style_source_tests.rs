//! Today's look is what `style.rs` says. These tests read that file, so a changed colour there
//! fails here with the name of the value and what to write.
//!
//! Only named values are held. A value that is new in `style.rs`, or gone from it, fails nothing
//! here: `scripts/theme-convert.py` finds those on its next run.

use super::*;
use std::collections::BTreeMap;
use std::path::Path;

/// One rule: its selectors and its declarations in order.
struct Rule {
    selectors: Vec<String>,
    whole: String,
    declarations: Vec<(String, String)>,
}

struct Style {
    variables: BTreeMap<String, String>,
    rules: Vec<Rule>,
}

fn squeeze(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn without_comments(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("/*") {
        out.push_str(&rest[..at]);
        rest = rest[at..]
            .find("*/")
            .map_or("", |end| &rest[at + end + 2..]);
    }
    out + rest
}

/// Cuts at `;`, but not inside brackets or quotes.
fn declarations(body: &str) -> Vec<(String, String)> {
    let mut parts = vec![String::new()];
    let (mut depth, mut quoted) = (0_i32, false);
    for c in body.chars() {
        match c {
            '"' => quoted = !quoted,
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == ';' && depth == 0 && !quoted {
            parts.push(String::new());
        } else if let Some(last) = parts.last_mut() {
            last.push(c);
        }
    }
    parts
        .iter()
        .filter_map(|p| p.split_once(':'))
        .map(|(p, v)| (squeeze(p), squeeze(v)))
        .collect()
}

impl Style {
    fn read() -> Style {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src/style.rs");
        let file = std::fs::read_to_string(path).unwrap();
        let start = file.find("r#\"").unwrap() + 3;
        let end = start + file[start..].find("\"#").unwrap();
        Self::parse(&file[start..end])
    }

    fn parse(css: &str) -> Style {
        let css = without_comments(css);
        let mut rules = Vec::new();
        let mut from = 0;
        for (at, _) in css.match_indices('{') {
            let body = &css[at + 1..];
            let end = body.find(['{', '}']).unwrap_or(body.len());
            if body[end..].starts_with('}') {
                let head = css[from.min(at)..at].rsplit(['}', '{']).next().unwrap();
                rules.push(Rule {
                    selectors: head.split(',').map(squeeze).collect(),
                    whole: squeeze(head),
                    declarations: declarations(&body[..end]),
                });
                from = at + 1 + end;
            }
        }
        let variables = rules
            .iter()
            .filter(|r| r.whole == ":root")
            .flat_map(|r| r.declarations.iter().cloned())
            .collect();
        Style { variables, rules }
    }

    /// The value with every `var()` of the `:root` block written out.
    fn written_out(&self, value: &str) -> String {
        let mut value = value.to_string();
        while let Some(at) = value.find("var(--") {
            let end = at + value[at..].find(')').unwrap();
            let name = &value[at + 4..end];
            let Some(known) = self.variables.get(name) else {
                return value;
            };
            value = format!("{}{known}{}", &value[..at], &value[end + 1..]);
        }
        value
    }

    fn declared(&self, selector: &str, property: &str) -> Option<String> {
        self.rules
            .iter()
            .filter(|r| r.whole == selector || r.selectors.iter().any(|s| s == selector))
            .flat_map(|r| &r.declarations)
            .rfind(|(p, _)| p == property)
            .map(|(_, v)| self.written_out(v))
    }
}

/// One spelling for one value: `rgba(0, 0, 0, .50)` and `rgba(0,0,0,0.5)` are the same.
fn canonical(value: &str) -> String {
    let mut out = String::new();
    let mut number = String::new();
    let mut in_quotes = false;
    let flush = |number: &mut String, out: &mut String| {
        if number.is_empty() {
            return;
        }
        match number.parse::<f64>() {
            Ok(n) => out.push_str(&n.to_string()),
            Err(_) => out.push_str(number),
        }
        number.clear();
    };
    let mut before = ' ';
    for c in squeeze(value).chars() {
        in_quotes ^= c == '"';
        let starts = c == '.' || (c.is_ascii_digit() && !before.is_alphanumeric() && before != '#');
        if !in_quotes && (starts || (!number.is_empty() && c.is_ascii_digit())) {
            number.push(c);
        } else {
            flush(&mut number, &mut out);
            out.push(c.to_ascii_lowercase());
        }
        before = c;
    }
    flush(&mut number, &mut out);
    out.replace(", ", ",").replace(" !important", "")
}

#[test]
fn today_is_what_the_stylesheet_says() {
    let style = Style::read();
    let mut wrong = Vec::new();
    for v in values() {
        let (place, said) = match v.source {
            Source::Root(variable) => (
                format!(":root {variable}"),
                style.variables.get(variable).map(|s| style.written_out(s)),
            ),
            Source::Rule(selector, property) => (
                format!("{selector} {{ {property} }}"),
                style.declared(selector, property),
            ),
            Source::TableLibrary { style_says } => {
                let variable = v.css_name();
                let said = style.variables.get(&variable).map(|s| style.written_out(s));
                let agrees = said.as_deref().map(canonical) == style_says.map(canonical);
                if v.name.starts_with("chorale-") && !agrees {
                    wrong.push(format!("{}: style.rs says {said:?}", v.name));
                }
                continue;
            }
            Source::NotThereToday => continue,
        };
        let matches = said.as_deref().is_some_and(|said| match v.source {
            Source::Root(_) => canonical(said) == canonical(v.today),
            _ => holds(&canonical(said), &canonical(v.today)),
        });
        if !matches {
            wrong.push(format!(
                "{} is {} here, but style.rs has {said:?} at {place}",
                v.name, v.today
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "Today's look has to be what style.rs says. If style.rs is right, write its value in the \
         `today` place of these rows in crates/ui-core/src/theme_values/:\n{}",
        wrong.join("\n")
    );
}

/// Today every table has the dark style of the table library, so its values there are today's.
#[test]
fn todays_table_is_the_dark_style_of_the_library() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"));
    let [ours, the_apps] = ["Cargo.toml", "../ui/Cargo.toml"].map(|file| {
        let manifest = std::fs::read_to_string(path.join(file)).unwrap();
        let line = manifest.lines().find(|l| l.starts_with("chorale-core"));
        line.unwrap().to_string()
    });
    assert_eq!(ours, the_apps, "both have to name the same version");

    let library = Style::parse(chorale_core::theme_stylesheet());
    let mut compared = 0;
    for v in values().filter(|v| matches!(v.source, Source::TableLibrary { .. })) {
        let Some(said) = library.declared(DARK, &v.css_name()) else {
            // Three badge colours are not in that style: the library writes its light ones in
            // the component. The rest are no names of the library's.
            let light_one = ["orange", "blue", "purple"]
                .iter()
                .any(|c| v.name.contains(c));
            assert!(
                light_one || !v.name.starts_with("chorale-"),
                "the library has no {}",
                v.name
            );
            continue;
        };
        assert_eq!(canonical(&said), canonical(v.today), "{}", v.name);
        compared += 1;
    }
    assert!(compared > 20, "only {compared} compared");
}

const DARK: &str = ".chorale-root[data-chorale-theme=\"dark\"]";

/// Whether `value` stands in `said` as a whole word: `2px` is not in `12px`.
fn holds(said: &str, value: &str) -> bool {
    let part_of_word = |c: char| c.is_alphanumeric() || c == '.' || c == '#';
    said.match_indices(value).any(|(at, _)| {
        !said[..at].ends_with(part_of_word) && !said[at + value.len()..].starts_with(part_of_word)
    })
}

#[test]
fn every_variable_of_the_stylesheet_has_a_name_here() {
    let style = Style::read();
    // Two names for the same thing, and three opacities that are only used to build a colour.
    let only_parts = [
        "--ink-2",
        "--glass-bg",
        "--glass-border",
        "--shadow-pop",
        "--opacity-high",
        "--opacity-mid",
        "--opacity-low",
    ];
    // Once style.rs is converted, the old names stand beside the shared ones.
    let old = values().filter_map(|v| match v.source {
        Source::Root(variable) => Some(variable.to_string()),
        _ => None,
    });
    let shared = values().map(Value::css_name);
    let near = NEAR.iter().map(|n| format!("--cam-{}", n.name));
    let named: Vec<String> = old.chain(shared).chain(near).collect();
    let missing: Vec<_> = style
        .variables
        .keys()
        .filter(|k| !named.contains(k) && !only_parts.contains(&k.as_str()))
        .collect();
    assert!(missing.is_empty(), "no shared value for {missing:?}");
}

#[test]
fn the_reader_sees_rules_grouped_selectors_and_the_last_word() {
    let style = Style::parse(
        ":root { --a: #111; --b: var(--a); } .x, .y { color: var(--b); } /* .x { color: red; } */ \
         @media (max-width: 9px) { .z { margin: 0 12px } } .x { color: rgba(0, 0, 0, .50) }",
    );
    assert_eq!(style.declared(".y", "color").unwrap(), "#111");
    let last = style.declared(".x", "color").unwrap();
    assert_eq!(canonical(&last), canonical("rgba(0,0,0,0.5)"));
    assert!(holds(&style.declared(".z", "margin").unwrap(), "12px"));
    assert!(!holds(&style.declared(".z", "margin").unwrap(), "2px"));
    assert_eq!(style.declared(".none", "color"), None);
}
