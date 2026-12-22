//! The UI draws with the two bundled families and nothing else (#1105, story 1b): every monospace
//! rule in the UI's CSS names the bundled mono, the system-monospace list is gone, nothing asks
//! the network for a font, and the bundled files are the report's own, unmodified.

use super::*;
use std::path::{Path, PathBuf};

/// The text family's stack, as the page's body rule declares it.
const SANS_STACK_START: &str = "\"Inter\", system-ui";

/// The two files that name the removed fonts (to say why they are gone) and that build the
/// `@font-face` rules from a format string, so the source scan leaves them out.
const NOT_SCANNED: [&str; 2] = ["fonts/tests.rs", "src/fonts.rs"];

/// Every Rust source under `crates/ui/src`, except [`NOT_SCANNED`], as (path, text).
fn ui_sources() -> Vec<(PathBuf, String)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    walk(&root, &mut files);
    files
        .into_iter()
        .filter(|p| !NOT_SCANNED.iter().any(|n| p.ends_with(n)))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            (p, text)
        })
        .collect()
}

/// Every `font-family` (or xterm's `fontFamily`) declaration in `text`: the value up to the `;`
/// that ends it (or the closing quote or brace when the declaration has no `;`).
fn font_family_values(text: &str) -> Vec<String> {
    let mut values = Vec::new();
    for key in ["font-family:", "fontFamily:"] {
        let mut rest = text;
        while let Some(at) = rest.find(key) {
            rest = &rest[at + key.len()..];
            let end = rest.find([';', '}', '\n']).unwrap_or(rest.len());
            // A Rust string literal escapes its quotes: read the CSS the page gets.
            let value = rest[..end].replace("\\\"", "\"");
            let value = value.trim().trim_matches(['\'', ',']).trim();
            values.push(value.split_whitespace().collect::<Vec<_>>().join(" "));
        }
    }
    values
}

/// A declaration that sets a monospace face: it names a mono family or the generic.
fn is_mono(value: &str) -> bool {
    let v = value.to_lowercase();
    v.contains("mono") || v.contains("courier") || v.contains("menlo") || v.contains("consolas")
}

#[test]
fn every_monospace_rule_resolves_to_the_bundled_mono() {
    let mut mono = 0;
    let mut wrong = Vec::new();
    for (path, text) in ui_sources() {
        for value in font_family_values(&text) {
            if is_mono(&value) {
                mono += 1;
                if value != MONO_STACK {
                    wrong.push(format!("{}: {value}", path.display()));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "monospace rules that do not use {MONO_STACK}:\n{}",
        wrong.join("\n")
    );
    assert!(
        mono > 120,
        "the scan must see the UI's ~125 monospace rules, saw {mono}"
    );
}

#[test]
fn no_rule_names_a_system_or_unbundled_font() {
    let mut wrong = Vec::new();
    for (path, text) in ui_sources() {
        for value in font_family_values(&text) {
            let allowed =
                value == "inherit" || value == MONO_STACK || value.starts_with(SANS_STACK_START);
            if !allowed {
                wrong.push(format!("{}: {value}", path.display()));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "font-family values that are neither inherit, the bundled mono nor the Inter stack:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_system_monospace_list_no_longer_appears_anywhere_in_the_ui() {
    let mut found = Vec::new();
    for (path, text) in ui_sources() {
        for needle in [
            "ui-monospace",
            "SFMono",
            "Menlo",
            "Consolas",
            "Courier Prime",
            "Courier+Prime",
        ] {
            if text.contains(needle) {
                found.push(format!("{}: {needle}", path.display()));
            }
        }
    }
    assert!(found.is_empty(), "left over:\n{}", found.join("\n"));
}

#[test]
fn no_font_is_loaded_from_the_network() {
    let mut found = Vec::new();
    for (path, text) in ui_sources() {
        for needle in [
            "fonts.googleapis.com",
            "fonts.gstatic.com",
            "GOOGLE_FONTS_LINK",
        ] {
            if text.contains(needle) {
                found.push(format!("{}: {needle}", path.display()));
            }
        }
    }
    assert!(
        found.is_empty(),
        "a network font load remains:\n{}",
        found.join("\n")
    );
    for css in [font_face_css("/x/"), font_face_css_inline()] {
        assert!(
            !css.contains("http"),
            "no @font-face url is a network address"
        );
    }
}

#[test]
fn the_bundled_files_are_the_reports_own() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/templates/fonts");
    for f in &FONTS {
        assert_eq!(
            std::fs::read(dir.join(f.file)).unwrap(),
            f.bytes,
            "{} must be the report's file, unmodified",
            f.file
        );
    }
    for (name, text) in &LICENSES {
        assert_eq!(&std::fs::read_to_string(dir.join(name)).unwrap(), text);
        assert!(
            text.contains("SIL OPEN FONT LICENSE Version 1.1"),
            "{name} is the OFL 1.1 text"
        );
    }
}

#[test]
fn the_report_embeds_the_same_font_files_as_the_ui() {
    // report_export::TEMPLATE_ASSETS lists the report's copies; the UI must not drift to others.
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/src/report_export.rs"),
    )
    .unwrap();
    for f in &FONTS {
        assert!(
            source.contains(&format!("templates/fonts/{}", f.file)),
            "{} is a report font",
            f.file
        );
    }
}

#[test]
fn font_face_rules_name_every_face_once_with_its_weight_and_style() {
    let css = font_face_css(LIVEVIEW_PREFIX);
    assert_eq!(css.matches("@font-face").count(), FONTS.len());
    for f in &FONTS {
        let rule = css
            .lines()
            .find(|l| l.contains(&format!("{}\")", f.file)))
            .unwrap_or_else(|| panic!("no rule for {}", f.file));
        assert!(
            rule.contains(&format!("font-family: \"{}\"", f.family)),
            "{rule}"
        );
        assert!(
            rule.contains(&format!("font-weight: {}", f.weight)),
            "{rule}"
        );
        assert!(
            rule.contains(if f.italic {
                "font-style: italic"
            } else {
                "font-style: normal"
            }),
            "{rule}"
        );
        assert!(
            rule.contains(&format!("url(\"{LIVEVIEW_PREFIX}{}\")", f.file)),
            "{rule}"
        );
        assert!(rule.contains("font-display: block"), "{rule}");
    }
}

#[test]
fn inline_css_carries_every_file_as_base64_that_decodes_back() {
    let css = font_face_css_inline();
    for f in &FONTS {
        let encoded = base64(f.bytes);
        assert!(
            css.contains(&format!("data:font/ttf;base64,{encoded}\"")),
            "{}",
            f.file
        );
    }
}

#[test]
fn base64_matches_the_rfc_4648_vectors() {
    for (plain, encoded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(plain.as_bytes()), encoded);
    }
    assert_eq!(base64(&[0xff, 0xfe, 0xfd, 0x00]), "//79AA==");
}

#[test]
fn asset_serves_the_fonts_and_licenses_and_nothing_else() {
    for f in &FONTS {
        assert_eq!(asset(f.file), Some(("font/ttf", f.bytes)));
    }
    for (name, text) in &LICENSES {
        assert_eq!(
            asset(name),
            Some(("text/plain; charset=utf-8", text.as_bytes()))
        );
    }
    for other in [
        "",
        "../Cargo.toml",
        "Inter-Regular.ttf/",
        "README.md",
        "fonts.css",
        "Courier-Prime.ttf",
    ] {
        assert!(asset(other).is_none(), "{other}");
    }
}

#[test]
fn write_font_files_writes_every_font_and_license() {
    let dir = std::env::temp_dir().join(format!("camerata-fonts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    write_font_files(&dir.join("fonts")).unwrap();
    for f in &FONTS {
        assert_eq!(
            std::fs::read(dir.join("fonts").join(f.file)).unwrap(),
            f.bytes
        );
    }
    for (name, _) in &LICENSES {
        assert!(dir.join("fonts").join(name).is_file());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
