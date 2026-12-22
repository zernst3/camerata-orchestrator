//! Plain HTTP calls (#723): the work the readers take is bounded whatever the file looks like. A
//! name written from itself, or read many times on the way to a request, multiplied the paths
//! from a host to its request with each write. These tests count steps, not seconds.

use super::*;
use crate::model_calls::http_names::{BASE_STEPS, STEPS_PER_NODE};
use crate::model_calls::{http_ecma, http_python};

/// A query string builder in Python: one URL name written `writes` times from itself.
fn python_builder(writes: usize) -> String {
    let mut source =
        String::from("import requests\ndef send(q, a):\n    url = \"https://api.openai.com/v1\"\n");
    for i in 0..writes {
        source.push_str(&format!(
            "    if a[{i}]:\n        url = url + \"&p{i}=\" + a[{i}]\n"
        ));
    }
    source.push_str("    return requests.post(url, json={\"model\": \"acme-1\"})\n");
    source
}

/// The same name as a parameter, with the host only its default.
fn python_default(writes: usize) -> String {
    python_builder(writes)
        .replace("def send(q, a):", "def send(url, a):")
        .replace("    url = \"https://api.openai.com/v1\"\n", "")
        .replace(
            "requests.post(url,",
            "requests.post(url or \"https://api.openai.com/v1\",",
        )
}

/// The builder in JavaScript, where `var` can be declared again and again.
fn ecma_builder(writes: usize) -> String {
    let mut source =
        String::from("export function send(a) {\n  var url = \"https://api.openai.com/v1\";\n");
    for i in 0..writes {
        source.push_str(&format!("  var url = url + \"&p{i}=\" + a[{i}];\n"));
    }
    source.push_str(
        "  return fetch(url, { method: \"POST\", body: JSON.stringify({ model: \"acme-1\" }) });\n}\n",
    );
    source
}

/// Constants that each read the one before `width` times: no name is written twice.
fn ecma_fan(width: usize) -> String {
    let mut source = String::from("const u0 = \"https://api.openai.com/v1\";\n");
    for i in 1..8 {
        let reads = vec![format!("${{u{}}}", i - 1); width].join("");
        source.push_str(&format!("const u{i} = `{reads}`;\n"));
    }
    source.push_str(
        "fetch(u7, { method: \"POST\", body: JSON.stringify({ model: \"acme-1\" }) });\n",
    );
    source
}

fn python_fan(width: usize) -> String {
    let mut source = String::from("import requests\nu0 = \"https://api.openai.com/v1\"\n");
    for i in 1..8 {
        let reads = vec![format!("{{u{}}}", i - 1); width].join("");
        source.push_str(&format!("u{i} = f\"{reads}\"\n"));
    }
    source.push_str("requests.post(u7, json={\"model\": \"acme-1\"})\n");
    source
}

/// An options object passed on through `width` names, each reading every one before it.
fn ecma_options(width: usize) -> String {
    let mut source = String::from(
        "function send(a) {\n  var o = { url: \"https://api.openai.com/v1\", data: { model: \"acme-1\" } };\n",
    );
    for _ in 0..width {
        source.push_str("  var o = a ? o : o;\n");
    }
    source.push_str("  return axios(o);\n}\n");
    source
}

/// `many` hosts written to one name that `many` calls read: every host reaches every call.
fn python_grid(many: usize) -> String {
    let mut source = String::from("import requests\n");
    for i in 0..many {
        source.push_str(&format!("url = \"https://api.openai.com/v1/{i}\"\n"));
    }
    for _ in 0..many {
        source.push_str("requests.post(url, json={\"model\": \"acme-1\"})\n");
    }
    source
}

fn ecma_grid(many: usize) -> String {
    let mut source = String::from("function send() {\n");
    for i in 0..many {
        source.push_str(&format!("  var url = \"https://api.openai.com/v1/{i}\";\n"));
    }
    for _ in 0..many {
        source.push_str("  fetch(url, { body: JSON.stringify({ model: \"acme-1\" }) });\n");
    }
    source.push_str("}\n");
    source
}

fn python_steps(source: &str) -> usize {
    http_python::counted_calls(source)
        .expect("the file is read")
        .1
}

fn ecma_steps(source: &str) -> usize {
    http_ecma::counted_calls("src/ai.js", source)
        .expect("the file is read")
        .1
}

/// The one entry of a file whose URL name is written again: its model id is read and its
/// provider is not determined, with `why` in the reason.
#[track_caller]
fn unsettled(path: &str, source: &str, why: &str) {
    let site = one(path, source);
    assert_eq!(site.model.value(), Some("acme-1"), "{path}");
    let reason = site.provider.reason().expect("not determined").as_str();
    assert!(reason.contains(why), "{reason}");
}

#[test]
fn a_python_url_name_written_ten_times_from_itself_is_one_entry() {
    unsettled(
        "app/ai.py",
        &python_builder(10),
        "`url`, which is assigned more than once",
    );
}

#[test]
fn a_python_default_for_a_name_written_ten_times_is_one_entry() {
    unsettled("app/ai.py", &python_default(10), "only the default");
}

/// A `var` declared again is written again, like an assignment.
#[test]
fn an_ecma_url_name_declared_ten_times_from_itself_is_one_entry() {
    unsettled(
        "src/ai.js",
        &ecma_builder(10),
        "`url`, which is assigned more than once",
    );
    // The options object is rewritten too, so its body is not read either.
    let site = one("src/ai.js", &ecma_options(10));
    assert!(site.model.value().is_none(), "{site:#?}");
    let reason = site.provider.reason().expect("not determined").as_str();
    assert!(
        reason.contains("`o`, which is assigned more than once"),
        "{reason}"
    );
}

/// Constants that each read the one before many times keep the host's provider.
#[test]
fn constants_that_read_each_other_many_times_are_one_entry() {
    for (path, source) in [("src/ai.js", ecma_fan(10)), ("app/ai.py", python_fan(10))] {
        let site = one(path, &source);
        assert_eq!(site.model.value(), Some("acme-1"), "{path}");
        assert_eq!(provider(&site), Some("openai"), "{path}: {site:#?}");
    }
}

/// A shape's name, its code for the number of times it repeats and the steps of the reader.
type Shape = (&'static str, fn(usize) -> String, fn(&str) -> usize);

/// Eight times the code takes about eight times the steps, not eight times to a power.
#[test]
fn the_steps_grow_with_the_file_and_not_with_its_paths() {
    let shapes: [Shape; 7] = [
        ("python builder", python_builder, python_steps),
        ("python default", python_default, python_steps),
        ("python fan", python_fan, python_steps),
        ("ecma builder", ecma_builder, ecma_steps),
        ("ecma fan", ecma_fan, ecma_steps),
        ("ecma options", ecma_options, ecma_steps),
        (
            "ecma let",
            |n| ecma_builder(n).replacen("var", "let", 1),
            ecma_steps,
        ),
    ];
    for (shape, source, steps) in shapes {
        let (small, large) = (steps(&source(10)), steps(&source(80)));
        assert!(small > 0, "{shape}: the steps are counted");
        assert!(
            large < small * 16,
            "{shape}: {small} steps for 10 and {large} for 80"
        );
    }
}

/// Many hosts that each reach many calls are the one shape that still multiplies: the reader
/// stops at the file's budget and lists each host it did not follow, not determined.
#[test]
fn a_file_over_its_steps_lists_every_host_as_not_followed() {
    let many = 450;
    for (path, source, steps) in [
        (
            "app/ai.py",
            python_grid(many),
            python_steps as fn(&str) -> usize,
        ),
        ("src/ai.js", ecma_grid(many), ecma_steps),
    ] {
        // A node is at least one byte of the file, so this is above any budget it can have.
        let most = BASE_STEPS + STEPS_PER_NODE * source.len();
        let taken = steps(&source);
        assert!(taken < most, "{path}: {taken} steps");

        let found = sites(&[(path, source.as_str())]);
        let not_followed: Vec<&CallSite> = found
            .iter()
            .filter(|s| {
                s.provider.reason().is_some_and(|r| {
                    r.as_str()
                        .contains("more places than this extractor follows")
                })
            })
            .collect();
        assert!(!not_followed.is_empty(), "{path}: the budget is reached");
        for site in &not_followed {
            assert_eq!(site.library, PLAIN_HTTP, "{path}");
            assert!(site.model.value().is_none(), "{path}: {site:#?}");
        }
        // Nothing is dropped: a host is followed to the calls or listed where it is.
        let calls = found.len() - not_followed.len();
        assert!(
            not_followed.len() == many || calls == many,
            "{path}: {} hosts listed and {calls} calls",
            not_followed.len()
        );
    }
}
