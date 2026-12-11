//! Finding a repository's privacy notice and reading it for a mention of AI (#727).
//!
//! Both halves are deterministic and deliberately simple: a notice is found by its path, and a
//! mention is a word from a reviewed list. The check states that limit in every finding.

use crate::ai_app::patterns::skipped_path;
use crate::extract::paths::is_test_path;

/// Whether a notice is a privacy notice or a terms page. Recipients belong in the privacy
/// notice, so a terms page is read only where no privacy page is found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NoticeKind {
    Privacy,
    Terms,
}

/// A file found by its path as a privacy notice or terms page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Candidate<'a> {
    pub path: &'a str,
    pub kind: NoticeKind,
    /// The text, when it reads as notice text ([`NOTICE_TEXT_PHRASES`]). A page that only loads
    /// the notice from elsewhere (a CMS, a fetch) holds none, and cannot be read for a mention.
    pub text: Option<&'a str>,
}

/// File names (without extension, lower case, with `-`, `_`, `.` and spaces removed) that name
/// a privacy notice.
const PRIVACY_NAMES: &[&str] = &[
    "privacy",
    "privacypolicy",
    "privacynotice",
    "privacystatement",
];

/// The same for terms pages.
const TERMS_NAMES: &[&str] = &[
    "terms",
    "termsofservice",
    "termsofuse",
    "termsandconditions",
    "tos",
];

/// A page file named for its folder (`app/privacy/page.tsx`, `routes/privacy/+page.svelte`).
const PAGE_STEMS: &[&str] = &["page", "+page", "index", "content"];

/// Text and template formats a notice is written in, read wherever they sit.
const TEXT_EXTENSIONS: &[&str] = &[
    "md", "mdx", "markdown", "txt", "rst", "adoc", "html", "htm", "tsx", "jsx", "vue", "svelte",
    "astro", "hbs", "ejs", "erb", "njk", "liquid", "j2", "jinja", "pug",
];

/// Script formats that hold a notice only as a page: read only under a folder that holds pages,
/// so a code module named `privacy.ts` (a redaction helper) is not a notice.
const SCRIPT_EXTENSIONS: &[&str] = &["js", "ts", "mjs", "cjs"];
const PAGE_FOLDERS: &[&str] = &["pages", "app", "routes", "views", "templates", "content"];

/// Phrases a privacy notice or terms page holds when its text is in the file (lower case).
pub(crate) const NOTICE_TEXT_PHRASES: &[&str] = &[
    "personal data",
    "personal information",
    "we collect",
    "we process",
    "data controller",
];

/// The reviewed list of model provider and product names that count as a mention, compared in
/// lower case against whole words. Kept to names that are not everyday words (no "bedrock", no
/// "google" alone, which a notice names for analytics).
pub(crate) const PROVIDER_WORDS: &[&str] = &[
    "openai",
    "chatgpt",
    "gpt",
    "anthropic",
    "claude",
    "gemini",
    "deepmind",
    "mistral",
    "cohere",
    "groq",
    "replicate",
    "huggingface",
    "perplexity",
    "deepseek",
    "grok",
    "openrouter",
    "llama",
    "elevenlabs",
    "deepgram",
    "assemblyai",
];

/// Provider names and AI terms of two or more words, compared in lower case against whole
/// words in order.
pub(crate) const PHRASES: &[&[&str]] = &[
    &["artificial", "intelligence"],
    &["machine", "learning"],
    &["language", "model"],
    &["language", "models"],
    &["neural", "network"],
    &["neural", "networks"],
    &["model", "provider"],
    &["model", "providers"],
    &["hugging", "face"],
    &["vertex", "ai"],
    &["google", "ai"],
    &["together", "ai"],
    &["fireworks", "ai"],
    &["stability", "ai"],
    &["amazon", "bedrock"],
    &["aws", "bedrock"],
];

/// AI terms compared in lower case against whole words.
pub(crate) const AI_WORDS: &[&str] = &["generative", "chatbot", "chatbots", "llm", "llms"];

/// Abbreviations that count only as written in capitals, so "ai" inside a word or in lower case
/// is never a mention.
pub(crate) const CAPITAL_WORDS: &[&str] = &["AI", "xAI"];

/// Every privacy notice and terms page in the repository's files, in file order. Test code,
/// fixtures and vendored or built code are not the app's notice.
pub(crate) fn candidates(files: &[(String, String)]) -> Vec<Candidate<'_>> {
    let mut found: Vec<Candidate<'_>> = files
        .iter()
        .filter(|(path, _)| !is_test_path(path) && !skipped_path(path))
        .filter_map(|(path, text)| {
            let kind = kind_of(path)?;
            let lower = text.to_lowercase();
            let reads_as_notice = NOTICE_TEXT_PHRASES.iter().any(|p| lower.contains(p));
            Some(Candidate {
                path: path.as_str(),
                kind,
                text: reads_as_notice.then_some(text.as_str()),
            })
        })
        .collect();
    found.sort_by(|a, b| a.path.cmp(b.path));
    found
}

/// Whether `path` names a privacy notice or a terms page, and which.
fn kind_of(path: &str) -> Option<NoticeKind> {
    let segments: Vec<&str> = path.split('/').collect();
    let (file, folders) = segments.split_last()?;
    let lower = file.to_lowercase();
    let (stem, extension) = match lower.find('.') {
        Some(dot) => (&lower[..dot], lower.rsplit('.').next().unwrap_or_default()),
        None => return None,
    };
    let in_page_folder = folders
        .iter()
        .any(|f| PAGE_FOLDERS.contains(&f.to_lowercase().as_str()));
    let readable = TEXT_EXTENSIONS.contains(&extension)
        || (SCRIPT_EXTENSIONS.contains(&extension) && in_page_folder);
    if !readable {
        return None;
    }
    let named = if PAGE_STEMS.contains(&stem) {
        folders.last().map(|f| f.to_lowercase())?
    } else {
        stem.to_string()
    };
    let squashed: String = named
        .chars()
        .filter(|c| !matches!(c, '-' | '_' | '.' | ' '))
        .collect();
    if PRIVACY_NAMES.contains(&squashed.as_str()) {
        Some(NoticeKind::Privacy)
    } else if TERMS_NAMES.contains(&squashed.as_str()) {
        Some(NoticeKind::Terms)
    } else {
        None
    }
}

/// The candidates that hold for a call in `call_file`: those under the nearest folder above the
/// call that holds any, so in a repository of several apps each call is held to its own app's
/// notice. Privacy pages first: terms pages only where that folder holds no privacy page.
pub(crate) fn nearest<'a, 'b>(
    all: &'b [Candidate<'a>],
    call_file: &str,
) -> Vec<&'b Candidate<'a>> {
    let mut folder = call_file.rsplit_once('/').map(|(f, _)| f).unwrap_or("");
    loop {
        let under: Vec<&Candidate<'a>> = all
            .iter()
            .filter(|c| folder.is_empty() || c.path.starts_with(&format!("{folder}/")))
            .collect();
        if !under.is_empty() {
            let privacy: Vec<&Candidate<'a>> = under
                .iter()
                .copied()
                .filter(|c| c.kind == NoticeKind::Privacy)
                .collect();
            return if privacy.is_empty() { under } else { privacy };
        }
        if folder.is_empty() {
            return Vec::new();
        }
        folder = folder.rsplit_once('/').map(|(f, _)| f).unwrap_or("");
    }
}

/// The first word or phrase of the reviewed list `text` holds, or one of `providers` (the
/// providers the map shows for the calls), compared as whole words.
pub(crate) fn mention(text: &str, providers: &[String]) -> Option<String> {
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    for (i, word) in words.iter().enumerate() {
        if CAPITAL_WORDS.contains(word) {
            return Some((*word).to_string());
        }
        let low = lower[i].as_str();
        if PROVIDER_WORDS.contains(&low)
            || AI_WORDS.contains(&low)
            || providers.iter().any(|p| p == low)
        {
            return Some(low.to_string());
        }
        for phrase in PHRASES {
            let end = i + phrase.len();
            if end <= lower.len() && lower[i..end].iter().zip(*phrase).all(|(a, b)| a == b) {
                return Some(phrase.join(" "));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_is_found_by_its_name_or_its_page_folder() {
        for path in [
            "PRIVACY.md",
            "web/legal/privacy-policy.md",
            "web/app/privacy/page.tsx",
            "site/src/routes/privacy-notice/+page.svelte",
            "web/pages/privacy.js",
            "templates/privacy_statement.html",
            "docs/Privacy Policy.txt",
        ] {
            assert_eq!(kind_of(path), Some(NoticeKind::Privacy), "{path}");
        }
        for path in ["web/legal/terms-of-service.md", "web/app/tos/page.mdx"] {
            assert_eq!(kind_of(path), Some(NoticeKind::Terms), "{path}");
        }
        for path in [
            "web/src/lib/privacy.ts",
            "server/privacy.py",
            "web/app/privacy/redact.tsx",
            "web/legal/cookies.md",
            "PRIVACY",
            "web/app/page.tsx",
        ] {
            assert_eq!(kind_of(path), None, "{path}");
        }
    }

    #[test]
    fn mentions_are_whole_words_and_the_abbreviation_only_in_capitals() {
        assert_eq!(mention("We use OpenAI.", &[]).as_deref(), Some("openai"));
        assert_eq!(mention("our AI feature", &[]).as_deref(), Some("AI"));
        assert_eq!(
            mention("a Large Language Model", &[]).as_deref(),
            Some("language model")
        );
        assert_eq!(mention("Vertex AI", &[]).as_deref(), Some("vertex ai"));
        assert_eq!(
            mention("we use acmemodels", &["acmemodels".to_string()]).as_deref(),
            Some("acmemodels")
        );
        for quiet in [
            "We maintain your email and said so.",
            "ai in lower case is a word part",
            "Google Analytics measures visits.",
            "a learning machine",
            "generated reports",
        ] {
            assert_eq!(mention(quiet, &[]), None, "{quiet}");
        }
    }
}
