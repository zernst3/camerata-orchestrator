//! Edge cases of AI detection (#370, #723) found by the round 2 mutation run: each pins a
//! behavior a changed operator or a dropped branch would break, through [`crate::ai_signals`]
//! like every other detection test in this crate.

use super::signals;
use crate::{AiSignal, AiSignalKind};

use AiSignalKind::{DenoImport, Dependency, ProviderHost};

fn one(path: &str, library: &str, kind: AiSignalKind) -> Vec<AiSignal> {
    vec![AiSignal {
        file: path.to_string(),
        library: library.to_string(),
        kind,
    }]
}

const HOST: &str = "https://api.anthropic.com/v1/messages";

fn host_in(path: &str) -> Vec<AiSignal> {
    one(path, "api.anthropic.com", ProviderHost)
}

// ── The string lexer ────────────────────────────────────────────────────────────────────────

#[test]
fn an_escaped_quote_does_not_end_a_string() {
    let code = format!("const s = \"say \\\" then {HOST}\";\n");
    assert_eq!(signals(&[("src/a.ts", &code)]), host_in("src/a.ts"));
}

#[test]
fn a_template_literal_spans_lines_and_a_quoted_string_does_not() {
    let template = format!("const s = `first line\n{HOST}`;\n");
    assert_eq!(signals(&[("src/a.ts", &template)]), host_in("src/a.ts"));
    // An unterminated "..." string ends at its line, so the next line's string is still read.
    let unterminated = format!("const s = \"unterminated\nfetch(\"{HOST}\");\n");
    assert_eq!(signals(&[("src/a.ts", &unterminated)]), host_in("src/a.ts"));
}

#[test]
fn a_comment_after_a_string_is_still_a_comment() {
    for code in [
        format!("const a = \"x\"; // see \"{HOST}\"\n"),
        format!("const a = \"x\" /* see \"{HOST}\" */;\n"),
    ] {
        assert!(signals(&[("src/a.ts", &code)]).is_empty(), "{code}");
    }
}

#[test]
fn a_block_comment_ends_where_it_says_and_code_after_it_is_read() {
    let after = format!("/* note */ const u = \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.ts", &after)]), host_in("src/a.ts"));
    // `/*/` opens a comment; the `*/` inside the opener does not close it.
    let opener = format!("/*/ const u = \"{HOST}\"; */\nconst x = 1;\n");
    assert!(signals(&[("src/a.ts", &opener)]).is_empty());
}

#[test]
fn a_python_docstring_is_skipped_and_the_code_after_it_and_indented_code_are_read() {
    let after = format!("\"\"\"Module docs.\"\"\"\nURL = '{HOST}'\n");
    assert_eq!(signals(&[("app/ai.py", &after)]), host_in("app/ai.py"));
    let indented = format!("def call():\n    return requests.post('{HOST}')\n");
    assert_eq!(signals(&[("app/ai.py", &indented)]), host_in("app/ai.py"));
}

#[test]
fn a_kotlin_raw_string_is_read() {
    let code = format!("val url = \"\"\"{HOST}\"\"\"\n");
    assert_eq!(signals(&[("src/Ai.kt", &code)]), host_in("src/Ai.kt"));
}

#[test]
fn character_literals_and_lifetimes_do_not_open_strings() {
    // A quote character, plain and escaped, at the very start of the file and later on.
    for prefix in ["'\"'", "'\\\"'", "int n = 1; char q = '\\\"';"] {
        let code = format!("{prefix}; char *u = \"{HOST}\";\n");
        assert_eq!(signals(&[("src/a.c", &code)]), host_in("src/a.c"), "{code}");
        let commented = format!("{prefix}; // \"{HOST}\"\n");
        assert!(
            signals(&[("src/a.c", &commented)]).is_empty(),
            "{commented}"
        );
    }
    // A Rust lifetime is not a string: the comment after it stays a comment.
    let lifetime = format!("fn f<'a>(x: &'a str) {{}} // \"{HOST}\"\n");
    assert!(signals(&[("src/lib.rs", &lifetime)]).is_empty());
}

// ── Provider hosts ──────────────────────────────────────────────────────────────────────────

#[test]
fn a_host_with_a_trailing_dot_is_the_same_host() {
    let code = "fetch(\"https://api.openai.com./v1/chat\");\n";
    assert_eq!(
        signals(&[("src/a.ts", code)]),
        one("src/a.ts", "api.openai.com", ProviderHost)
    );
}

#[test]
fn a_label_in_front_of_a_whole_host_is_another_host() {
    for url in [
        "https://eu.api.openai.com/v1",
        "https://my-api.openai.com/v1",
        "https://x.bedrock-runtime.us-east-1.amazonaws.com/model",
        "https://a.generativelanguage.googleapis.com/v1",
    ] {
        let code = format!("fetch(\"{url}\");\n");
        assert!(signals(&[("src/a.ts", &code)]).is_empty(), "{url}");
    }
    // For a suffix row the labels in front are the client's own resource name.
    let code = "fetch(\"https://eu.acme.openai.azure.com/openai\");\n";
    assert_eq!(
        signals(&[("src/a.ts", code)]),
        one("src/a.ts", "eu.acme.openai.azure.com", ProviderHost)
    );
}

#[test]
fn a_bedrock_region_is_one_label() {
    for url in [
        "https://bedrock-runtime.example.org/proxy/x.amazonaws.com",
        "https://bedrock-runtime..amazonaws.com/x",
    ] {
        let code = format!("fetch(\"{url}\");\n");
        let got = signals(&[("src/a.ts", &code)]);
        assert!(
            got.iter()
                .all(|s| !s.library.starts_with("bedrock-runtime.e")),
            "{url}: {got:?}"
        );
    }
    let code = "fetch(\"https://bedrock-runtime.example.org/proxy/x.amazonaws.com\");\n";
    assert!(signals(&[("src/a.ts", code)]).is_empty());
}

// ── Import specifiers ───────────────────────────────────────────────────────────────────────

#[test]
fn esm_sh_build_pins_are_skipped_and_other_first_segments_are_the_package() {
    for (url, shown) in [
        ("https://esm.sh/stable/openai@4.52.0", Some("esm.sh/openai")),
        (
            "https://esm.sh/openai@4.52.0/resources/chat",
            Some("esm.sh/openai"),
        ),
        ("https://esm.sh/v/openai", None),
        ("https://esm.sh/123/openai", None),
        ("https://esm.sh/stable2/openai", None),
    ] {
        let code = format!("import x from \"{url}\";\n");
        let got = signals(&[("supabase/functions/x/index.ts", &code)]);
        match shown {
            Some(shown) => assert_eq!(
                got,
                one("supabase/functions/x/index.ts", shown, DenoImport),
                "{url}"
            ),
            None => assert!(got.is_empty(), "{url}: {got:?}"),
        }
    }
}

#[test]
fn deno_land_x_never_counts_the_ambiguous_ai_name_or_an_unrelated_module() {
    for url in [
        "https://deno.land/x/ai@v1.0.0/mod.ts",
        "https://deno.land/x/express@v1/mod.ts",
    ] {
        let code = format!("import x from \"{url}\";\n");
        assert!(
            signals(&[("supabase/functions/x/index.ts", &code)]).is_empty(),
            "{url}"
        );
    }
}

// ── Dependency files ────────────────────────────────────────────────────────────────────────

#[test]
fn only_requirements_files_are_read_as_requirements() {
    for path in ["notes.txt", "requirements.in", "docs/requirements.md"] {
        assert!(signals(&[(path, "openai==1.30.0\n")]).is_empty(), "{path}");
    }
    assert_eq!(
        signals(&[("requirements-dev.txt", "openai==1.30.0\n")]),
        one("requirements-dev.txt", "openai", Dependency)
    );
}

#[test]
fn a_block_comment_in_a_gradle_file_hides_what_it_holds_and_code_after_it_is_read() {
    let commented = "/* implementation 'com.openai:openai-java:1.0' */\nrepositories {}\n";
    assert!(signals(&[("build.gradle", commented)]).is_empty());
    let after = "/* c */\nimplementation(\"com.openai:openai-java:1.0\")\n";
    assert_eq!(
        signals(&[("build.gradle", after)]),
        one("build.gradle", "com.openai", Dependency)
    );
}

#[test]
fn an_sbt_group_alone_does_not_arm_a_row_that_names_an_artifact() {
    let sbt = "libraryDependencies += \"com.google.cloud\" % \"google-cloud-storage\" % \"2\"\n";
    assert!(signals(&[("build.sbt", sbt)]).is_empty());
}

#[test]
fn a_dotnet_attribute_is_read_only_inside_its_own_package_element() {
    let content = "<Project><ItemGroup>\
                   <PackageReference Update=\"Serilog\" />\
                   <Reference Include=\"OpenAI\" />\
                   </ItemGroup></Project>";
    assert!(signals(&[("src/App.csproj", content)]).is_empty());
}

#[test]
fn a_commented_go_require_and_an_option_line_in_requirements_do_not_arm() {
    let go_mod = "module x\n\nrequire (\n\t//github.com/openai/openai-go v1.0.0\n)\n";
    assert!(signals(&[("go.mod", go_mod)]).is_empty());
    let reqs = "-r openai.txt\n--extra-index-url https://example.org/openai\n-e .\n";
    assert!(signals(&[("requirements.txt", reqs)]).is_empty());
}

// ── The round 3 mutation run (the crate's own run, 2026-12-04) ──────────────────────────────

#[test]
fn an_xml_comment_is_removed_exactly_from_its_opener_to_its_closer() {
    // The text on both sides of the comment is joined with nothing of the comment left between.
    let pom = "<dependency><groupId>dev.lang<!-- split -->chain4j</groupId></dependency>";
    assert_eq!(
        signals(&[("pom.xml", pom)]),
        one("pom.xml", "dev.langchain4j", Dependency)
    );
}

#[test]
fn a_gradle_block_comment_is_removed_exactly_from_its_opener_to_its_closer() {
    let gradle = "implementation(\"com.open/* x */ai:openai-java:1.0\")\n";
    assert_eq!(
        signals(&[("build.gradle", gradle)]),
        one("build.gradle", "com.openai", Dependency)
    );
}

#[test]
fn code_right_after_a_block_comment_is_read_from_the_first_byte_after_it() {
    // A quote just before the closer stays inside the comment.
    let quote_inside = format!("/* a\" */ const u = \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.ts", &quote_inside)]), host_in("src/a.ts"));
    // A string starting a few bytes after the closer is read whole.
    let string_after = format!("x; /* c */ f(\"{HOST}\");\n");
    assert_eq!(signals(&[("src/a.ts", &string_after)]), host_in("src/a.ts"));
}

#[test]
fn a_lone_lifetime_does_not_open_a_string_that_swallows_a_comment() {
    let code = format!("fn f(x: &'static str) {{}} // see \"{HOST}\"\n");
    assert!(signals(&[("src/lib.rs", &code)]).is_empty());
}

#[test]
fn scanning_resumes_right_after_an_escaped_character_literal() {
    let code = format!("char a[] = {{'\\n','\"'}}; char *u = \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.c", &code)]), host_in("src/a.c"));
}

#[test]
fn an_escaped_quote_literal_closes_on_its_real_closing_quote() {
    // `'\''`: the escaped quote is the character itself, not the close.
    for (path, code) in [
        (
            "src/a.rs",
            format!("let c = ['\\'','\"']; let u = \"{HOST}\";\n"),
        ),
        (
            "src/a.c",
            format!("char c[] = {{'\\'','\"'}}; char *u = \"{HOST}\";\n"),
        ),
    ] {
        assert_eq!(signals(&[(path, &code)]), host_in(path), "{path}");
    }
}

#[test]
fn scanning_resumes_right_after_a_five_digit_unicode_escape_literal() {
    let code = format!("let c = ['\\u{{FFFFF}}','\"']; let u = \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.rs", &code)]), host_in("src/a.rs"));
}

#[test]
fn scanning_resumes_right_after_a_six_digit_unicode_escape_literal() {
    let code = format!("let c = ['\\u{{10FFFF}}','\"']; let u = \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.rs", &code)]), host_in("src/a.rs"));
}

#[test]
fn scanning_resumes_right_after_an_eight_digit_c_unicode_escape_literal() {
    // C's longest character escape: `\U` and eight hex digits, its closing quote 11 bytes on.
    let code = format!("char32_t c[] = {{U'\\U0001F600','\"'}}; char *u = \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.c", &code)]), host_in("src/a.c"));
}

#[test]
fn an_escape_skips_exactly_one_character_even_at_the_start_of_the_file() {
    let code = format!("\"\\\"\" + \"{HOST}\";\n");
    assert_eq!(signals(&[("src/a.ts", &code)]), host_in("src/a.ts"));
}

#[test]
fn a_file_that_ends_inside_a_string_or_a_character_literal_is_still_read() {
    // A file cut off mid-edit: an unterminated template string, or a character escape with no
    // closing quote. The host before it is still found, and the scan ends.
    for tail in ["const t = `open", "char c = '\\"] {
        let code = format!("const u = \"{HOST}\";\n{tail}");
        let path = if tail.starts_with("char") {
            "src/a.c"
        } else {
            "src/a.ts"
        };
        assert_eq!(signals(&[(path, &code)]), host_in(path), "{tail}");
    }
}

// ── The shared host accessor (#371) ─────────────────────────────────────────────────────────

#[test]
fn provider_host_in_reads_the_same_table_as_detection() {
    use crate::provider_host_in;
    assert_eq!(
        provider_host_in("https://API.OpenAI.com/v1/chat/completions").as_deref(),
        Some("api.openai.com")
    );
    assert_eq!(
        provider_host_in("https://acme.openai.azure.com/openai").as_deref(),
        Some("acme.openai.azure.com")
    );
    assert_eq!(provider_host_in("https://api.openai.com.acme.dev/x"), None);
    assert_eq!(provider_host_in("/api/chat"), None);
    assert_eq!(provider_host_in("openai"), None);
}
