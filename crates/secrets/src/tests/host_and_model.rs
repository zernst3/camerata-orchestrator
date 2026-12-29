//! The parts of the proof that a text belongs to another name: how a line is cut into fields, and
//! what reads like a host, a model or a key. Every value is made up; none has the length of a key
//! that a vendor gives out.

use crate::own_name::language::Language;
use crate::own_name::{belongs_to_another_name, has_long_random_run, looks_like_a_key};

const HOST: &str = "tides.harbour.eu";

/// Whether the text at `HOST` in `code`, of the file `path`, is left out.
fn is_left_out(path: &str, code: &str) -> bool {
    let text = code.replace("HOST", HOST);
    let at = text.find(HOST).unwrap();
    let mut language = Language::of(&text, Some(path));
    belongs_to_another_name(&text, at..at + HOST.len(), &mut language)
}

fn all(path: &str, wanted: bool, lines: &[&str]) {
    let wrong: Vec<&&str> = lines
        .iter()
        .filter(|l| is_left_out(path, l) != wanted)
        .collect();
    assert!(wrong.is_empty(), "not {wanted}: {wrong:#?}");
}

#[test]
fn a_line_is_cut_into_the_fields_that_stand_in_it() {
    all(
        "a.ts",
        true,
        &[
            "{ apiKey: KEY, host: 'HOST' }",
            "f(a) + g({ apiKey: KEY, host: 'HOST' })",
            // Brackets of an earlier line are closed first.
            "f({\n a: 1 }); g({ apiKey: KEY, host: 'HOST' });",
            "f({\n apiKey: KEY }, { host: 'HOST' })",
            "{ ok: a == b, apiKey: KEY, host: 'HOST' }",
            "{ ok: a === b, apiKey: KEY, host: 'HOST' }",
            "{ ok: a >= b, apiKey: KEY, host: 'HOST' }",
            "f(a !== b, { apiKey: KEY, host: 'HOST' })",
            "{ apiKey: KEY, host?: 'HOST' }",
            "{ apiKey: KEY, retries: 1_0, host: 'HOST' }",
            "{ apiKey: KEY, port: 443, host: 'HOST' }",
            "f(a99, { apiKey: KEY, host: 'HOST' })",
            "{ apiKey: $key, host: 'HOST' }",
            "{ apiKey: _key, host: 'HOST' }",
            "{ apiKey: k12, host: 'HOST' }",
        ],
    );
    all(
        "a.ts",
        false,
        &[
            // The brackets don't pair.
            "f({ apiKey: KEY, host: 'HOST' ))\n(",
            // A comparison, a scope or a second sign gives the name nothing.
            "f(host == 'HOST', apiKey)",
            "f(host >= 'HOST', apiKey)",
            "{ apiKey: KEY, host: name = 'HOST' }",
            // The place of a value that is not the whole one.
            "{ apiKey: KEY, host: 'HOST' + tail }",
            "{ apiKey: KEY, *: 'HOST' }",
            "{ apiKey: KEY, 12: 'HOST' }",
            "{ apiKey: KEY, new host: 'HOST' }",
            // Digits as a password has them.
            "f(a999, { apiKey: KEY, host: 'HOST' })",
            "f(4815, { apiKey: KEY, host: 'HOST' })",
            "{ apiKey: k123, host: 'HOST' }",
        ],
    );
    // The dash of a list, and a word that only starts like one.
    let yaml = "{api_key: '${API_KEY}', host: 'HOST'}";
    all(
        "a.yaml",
        true,
        &[&format!("- {yaml}"), &format!("  - {yaml}")],
    );
    all(
        "a.yaml",
        false,
        &[&format!("-{yaml}"), &format!("hunter {yaml}")],
    );
    // The operators of other languages.
    all("a.go", true, &["apiKey := key; host := \"HOST\";"]);
    all(
        "a.php",
        true,
        &["['api_key' => env('KEY'), 'host' => 'HOST']"],
    );
    all(
        "a.php",
        false,
        &["f(Host::'HOST', ['api_key' => env('KEY')])"],
    );
}

/// The longest line that is read has 4,096 bytes.
#[test]
fn a_very_long_line_keeps_its_row() {
    let line = |len: usize| {
        let line = format!("{{ apiKey: KEY, host: '{HOST}' }}");
        let blanks = " ".repeat(len - line.len());
        format!("a;\n{line}{blanks}\nb;")
    };
    assert!(is_left_out("a.ts", &line(4096)));
    assert!(!is_left_out("a.ts", &line(4097)));
}

fn model_is_left_out(value: &str) -> bool {
    let text = format!("{{ apiKey: KEY, model: '{value}' }}");
    let at = text.find(value).unwrap();
    let mut language = Language::of(&text, Some("a.ts"));
    belongs_to_another_name(&text, at..at + value.len(), &mut language)
}

/// Lowercase words and short numbers, three parts or more.
#[test]
fn a_model_is_known_by_its_parts() {
    for model in [
        "forecast-3-large",
        "forecast-3.5-large-20241022",
        "forecast-v2-mini-1",
        "forecast-4o12-mini-1",
        "forecaster12-3-x".replace("12", "ab").as_str(),
    ] {
        assert!(model_is_left_out(model), "{model}");
    }
    for other in [
        // Two parts, no number, a number first, a capital, an empty part.
        "forecast-3",
        "forecast-large-mini",
        "3-forecast-large",
        "Forecast-3-large",
        "forecast--3-large",
        // A part that is too long, or longer than four and mixed.
        "forecast-3-abcdefghijklm",
        "forecast-3-ab1c2",
        "forecast-3-l@ge",
        "forecast-3-la/ge",
    ] {
        assert!(!model_is_left_out(other), "{other}");
    }
}

#[test]
fn a_key_is_known_by_the_digits_between_its_letters() {
    for key in [
        // Hexadecimal, with dashes or without.
        "ab-12",
        "ABCDEF01",
        // Eight characters with both cases.
        "aB3dEfGh",
        "x.aB3dEfGh.y",
        // Sixteen with three digits.
        "a1b2c3ghijklmnop",
    ] {
        assert!(looks_like_a_key(key), "{key}");
    }
    for name in [
        "abcdef",
        "2026-10-29",
        "tides_12",
        "aB3dEfG",
        "ab3defgh",
        "AB3DEFGH",
        "aBcdefgh",
        "aBcdefg3",
        "a1b2c3ghijklmno",
        "a1b2cghijklmnopq",
        "WeatherReport2024",
    ] {
        assert!(!looks_like_a_key(name), "{name}");
    }
    assert!(has_long_random_run("a1b2c3ghijklmnop"));
    assert!(!has_long_random_run("a1b2c3ghijklmno"));
    assert!(!has_long_random_run("abcdefghijklmnop123"));
}

/// Without a known ending, two digits beside letters and six in all are the most a host has.
#[test]
fn a_host_with_a_free_ending_has_few_digits() {
    let is_left_out = |value: &str| {
        let text = format!("{{ apiKey: KEY, host: '{value}' }}");
        let at = text.find(value).unwrap();
        let mut language = Language::of(&text, Some("a.ts"));
        belongs_to_another_name(&text, at..at + value.len(), &mut language)
    };
    for host in ["eu1.tides2.agency", "tides-2024-10.agency", "a.agency"] {
        assert!(is_left_out(host), "{host}");
    }
    for other in ["eu1.tides23.agency", "tides-2024-102.agency"] {
        assert!(!is_left_out(other), "{other}");
    }
}
