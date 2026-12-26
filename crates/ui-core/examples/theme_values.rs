//! Prints the looks for tools that are not Rust: the converter and the preview page.
//!
//!     cargo run -q -p camerata-ui-core --example theme_values -- json
//!     cargo run -q -p camerata-ui-core --example theme_values -- css scifi ':root'
//!     cargo run -q -p camerata-ui-core --example theme_values -- still ':root'

use camerata_ui_core::theme_values::{
    css_variables, groups, reduced_motion_css, Light, Look, Source, NEAR,
};
use serde_json::{json, Value as Json};

fn as_json() -> Json {
    let rows: Vec<Json> = groups()
        .into_iter()
        .flat_map(|(group, rows)| rows.iter().map(move |v| (group, v)))
        .map(|(group, v)| {
            let source = match v.source {
                Source::Root(variable) => json!({ "root": variable }),
                Source::Rule(selector, property) => json!({ "rule": [selector, property] }),
                Source::TableLibrary { style_says } => {
                    json!({ "library": true, "style_says": style_says })
                }
                Source::NotThereToday => json!({ "new": true }),
            };
            let brand = match v.light {
                Light::Brand(token) => Some(token),
                Light::Proposal => None,
            };
            json!({
                "name": v.name, "css": v.css_name(), "group": group,
                "kind": format!("{:?}", v.kind), "what": v.what, "source": source, "brand": brand,
                "today": v.today, "scifi": v.scifi, "cantus-works": v.cantus_works,
            })
        })
        .collect();
    let near: Vec<Json> = NEAR
        .iter()
        .map(|n| json!({ "name": n.name, "of": n.of, "today": n.today }))
        .collect();
    json!({ "values": rows, "near": near })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let look = |key: &str| Look::ALL.into_iter().find(|l| l.key() == key);
    match args.as_slice() {
        ["json"] => println!("{:#}", as_json()),
        ["still", selector] => print!("{}", reduced_motion_css(selector)),
        ["css", key, selector] if look(key).is_some() => {
            print!(
                "{}",
                look(key)
                    .map(|l| css_variables(l, selector))
                    .unwrap_or_default()
            );
        }
        _ => {
            eprintln!("usage: theme_values json | css <today|scifi|cantus-works> <selector> | still <selector>");
            std::process::exit(2);
        }
    }
}
