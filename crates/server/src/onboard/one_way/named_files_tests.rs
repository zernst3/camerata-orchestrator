use super::all_are_there;

const THERE: [&str; 3] = ["1.ts", "src/2.ts", "app/(shop)/[id]/page.tsx"];

fn stays(text: &str) -> bool {
    all_are_there(text, |path| THERE.contains(&path))
}

#[test]
fn a_text_goes_with_any_file_it_names() {
    for text in [
        "src/gone.ts",
        "src/gone.ts:4",
        "./src/gone.ts:4",
        "src/gone.ts:4-9: mocks the mailer",
        "src/gone.ts:4 (a note)",
        "src/gone.ts:4, 9",
        "`src/gone.ts`",
        "`src/gone.ts:4`: mocks the mailer",
        "**src/gone.ts**:4",
        "(src/gone.ts:4)",
        "[src/gone.ts](src/gone.ts#L4)",
        "src/gone.ts(4): a note",
        "src/gone.ts#L4",
        "src/gone.ts\u{2014}mocks the mailer",
        "1.ts:4, gone.ts:9",
        "1.ts:4,gone.ts:9",
        "1.ts:4 and src/gone.ts.",
        "1.ts:4: calls the helper in gone.ts",
        "1.ts:4-gone.ts:9",
        "\u{201c}src/gone.ts\u{201d}",
        "1.ts:4: the helper in \u{2018}gone.ts\u{2019}",
        "The mocks are in gone.ts",
        "app/(gone)/[id]/page.tsx:4",
        "docs/old notes/gone.md:4",
        "assets/gone.svg",
        "bin/run:4",
        "Dockerfile:3",
        "Dockerfile",
        "credentials:3",
        ".env.local",
    ] {
        assert!(!stays(text), "{text}");
    }
}

#[test]
fn a_text_stays_when_its_files_are_there_or_it_names_none() {
    for text in [
        "1.ts",
        "1.ts:4",
        "./1.ts:4-9: mocks the mailer",
        "`1.ts:4`, `src/2.ts`:9 (a note).",
        "[1.ts](1.ts#L4)",
        "1.ts(4)",
        "app/(shop)/[id]/page.tsx:4: a note",
        "1.ts:4: calls res.json(body) and items.filter(isOpen) with process.env",
        "1.ts:4: order.total, e.g. read/write and/or at 10:30...",
        "package manifest",
        "The license, the notice and the credentials are read in one place.",
        "The project runs on Node.js",
        "",
    ] {
        assert!(stays(text), "{text}");
    }
}
