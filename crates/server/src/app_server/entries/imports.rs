//! The files that a JavaScript or TypeScript file names by their path: `require("../orders")`,
//! `import { show } from "./orders.js"`. What such a file gives out needs no name that stands in
//! both: `exports.show = ...` and a method of a class are reached by the path alone.

use std::sync::LazyLock;

use regex::Regex;

static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r#"\b(?:from|import|require)\s*\(?\s*["'`](\.{1,2}(?:/[^"'`]*)?)["'`]"#;
    Regex::new(pattern).expect("a pattern of this file")
});

const ENDS: &[&str] = &["js", "ts", "mjs", "cjs", "jsx", "tsx", "mts", "cts"];

/// The paths as the text writes them, for a file of these languages.
pub fn named<'a>(path: &str, text: &'a str) -> Vec<&'a str> {
    let end = path.rsplit('.').next().unwrap_or_default();
    if !ENDS.contains(&end) {
        return Vec::new();
    }
    let all = NAMED.captures_iter(text).filter_map(|c| c.get(1));
    all.map(|found| found.as_str()).collect()
}

/// Every path of the repository that `named` in the file `from` may mean, the likeliest first.
pub fn paths(from: &str, named: &str) -> Vec<String> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for part in named.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                // A path above the repository names none of its files.
                if parts.pop().is_none() {
                    return Vec::new();
                }
            }
            part => parts.push(part),
        }
    }
    let whole = parts.join("/");
    // `./orders.js` in TypeScript is the file `orders.ts`.
    let bare = whole
        .rsplit_once('.')
        .filter(|(_, end)| ENDS.contains(end))
        .map_or(whole.as_str(), |(bare, _)| bare);
    let with_end = ENDS.iter().map(|end| format!("{bare}.{end}"));
    let folder = ENDS.iter().map(|end| match whole.as_str() {
        "" => format!("index.{end}"),
        whole => format!("{whole}/index.{end}"),
    });
    let other = with_end.chain(folder).filter(|path| *path != whole);
    std::iter::once(whole.clone()).chain(other).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_leads_to_the_file_it_means() {
        let text = "const a = require('../controllers/orders');\nimport { b } from \"./b.js\";
            import c from 'express'; const text = 'from ./nothing'; export * from '.';";
        let found = named("src/routes/orders.js", text);
        assert_eq!(found, ["../controllers/orders", "./b.js", "."]);
        assert!(named("src/a.py", "from './b'").is_empty());
        let of = |named: &str, wanted: &str| {
            let paths = paths("src/routes/orders.js", named);
            assert!(paths.iter().any(|p| p == wanted), "{paths:?}");
        };
        of("../controllers/orders", "src/controllers/orders.js");
        of("../controllers", "src/controllers/index.ts");
        of("./b.js", "src/routes/b.ts");
        of(".", "src/routes/index.js");
        assert!(paths("a.js", "../../b").is_empty());
    }
}
