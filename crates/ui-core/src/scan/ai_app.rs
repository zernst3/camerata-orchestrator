//! The AI app chip and its "Found in" line on the inspection setup's detected stack list (#370,
//! #723). The server's stack detection returns the evidence with each repo's stack
//! (`RepoStack::ai_signals`); this module is the wire mirror and the words the line shows.

use serde::{Deserialize, Serialize};

/// The framework label stack detection sets for a repo that builds on a model API. The stack list
/// shows it as a chip instead of in the plain framework text.
pub const AI_APP: &str = "AI app";

/// The chip's hover text. It says only what was detected: the `ai-app` rules arrive with #371,
/// which adds the sentence about them.
pub const AI_APP_TITLE: &str =
    "Detected as an AI app: this repo uses an AI library or calls a model API.";

/// How many signals the line names before it says "and N more".
pub const SIGNALS_SHOWN: usize = 3;

/// The kind of a signal, as the server sends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AiSignalKind {
    /// A runtime dependency in a dependency file.
    Dependency,
    /// A dependency only for development. It still arms the `ai-app` domain.
    DevDependency,
    /// An `npm:`, `jsr:` or CDN import specifier (a Deno edge function, for example).
    DenoImport,
    /// A string literal naming a model provider's API host.
    ProviderHost,
    /// The key of an app builder's model gateway, or an address that looks like a model API's.
    ModelService,
    /// A kind this build does not know (a newer server); shown like a dependency.
    #[serde(other)]
    Other,
}

/// One piece of evidence that a repo builds on a model API: the wire mirror of the server's
/// `AiSignal`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AiSignalView {
    /// The repo-relative file the evidence is in.
    pub file: String,
    /// The library, the import specifier or the host the file names.
    pub library: String,
    pub kind: AiSignalKind,
}

/// One signal in the line's words: "package.json (openai)", "package.json (openai, dev
/// dependency)", "npm:openai in supabase/functions/chat/index.ts" or "calls api.openai.com in
/// src/ai.ts".
pub fn signal_phrase(signal: &AiSignalView) -> String {
    let AiSignalView {
        file,
        library,
        kind,
    } = signal;
    match kind {
        AiSignalKind::Dependency | AiSignalKind::Other => format!("{file} ({library})"),
        AiSignalKind::DevDependency => format!("{file} ({library}, dev dependency)"),
        AiSignalKind::DenoImport => format!("{library} in {file}"),
        AiSignalKind::ProviderHost => format!("calls {library} in {file}"),
        AiSignalKind::ModelService => format!("uses {library} in {file}"),
    }
}

/// The line under the AI app chip: "Found in: " and up to [`SIGNALS_SHOWN`] signals, then "and N
/// more" for the rest. `None` when there is no signal (no AI use, or a stack saved before the
/// server sent them), so the screen shows no line.
pub fn found_in_line(signals: &[AiSignalView]) -> Option<String> {
    if signals.is_empty() {
        return None;
    }
    let shown: Vec<String> = signals
        .iter()
        .take(SIGNALS_SHOWN)
        .map(signal_phrase)
        .collect();
    let mut line = format!("Found in: {}", shown.join("; "));
    let more = signals.len().saturating_sub(SIGNALS_SHOWN);
    if more > 0 {
        line.push_str(&format!(" and {more} more"));
    }
    Some(line)
}

/// The frameworks the plain text lists: every one but [`AI_APP`], which has its chip.
pub fn frameworks_without_ai_app(frameworks: &[String]) -> Vec<String> {
    frameworks
        .iter()
        .filter(|f| f.as_str() != AI_APP)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(file: &str, library: &str, kind: AiSignalKind) -> AiSignalView {
        AiSignalView {
            file: file.to_string(),
            library: library.to_string(),
            kind,
        }
    }

    #[test]
    fn each_kind_reads_the_way_the_po_flow_words_it() {
        assert_eq!(
            signal_phrase(&signal("package.json", "openai", AiSignalKind::Dependency)),
            "package.json (openai)"
        );
        assert_eq!(
            signal_phrase(&signal(
                "package.json",
                "openai",
                AiSignalKind::DevDependency
            )),
            "package.json (openai, dev dependency)"
        );
        assert_eq!(
            signal_phrase(&signal(
                "supabase/functions/chat/index.ts",
                "npm:openai",
                AiSignalKind::DenoImport
            )),
            "npm:openai in supabase/functions/chat/index.ts"
        );
        assert_eq!(
            signal_phrase(&signal(
                "src/ai.ts",
                "api.openai.com",
                AiSignalKind::ProviderHost
            )),
            "calls api.openai.com in src/ai.ts"
        );
        assert_eq!(
            signal_phrase(&signal(
                "supabase/functions/chat/index.ts",
                "LOVABLE_API_KEY",
                AiSignalKind::ModelService
            )),
            "uses LOVABLE_API_KEY in supabase/functions/chat/index.ts"
        );
        assert_eq!(
            signal_phrase(&signal("x.lock", "openai", AiSignalKind::Other)),
            "x.lock (openai)"
        );
    }

    #[test]
    fn the_line_names_up_to_three_signals_then_says_how_many_more() {
        let s = |n: usize| {
            signal(
                &format!("f{n}/package.json"),
                "openai",
                AiSignalKind::Dependency,
            )
        };
        assert_eq!(found_in_line(&[]), None);
        assert_eq!(
            found_in_line(&[s(1)]).as_deref(),
            Some("Found in: f1/package.json (openai)")
        );
        assert_eq!(
            found_in_line(&[s(1), s(2), s(3)]).as_deref(),
            Some("Found in: f1/package.json (openai); f2/package.json (openai); f3/package.json (openai)")
        );
        assert_eq!(
            found_in_line(&[s(1), s(2), s(3), s(4)]).as_deref(),
            Some("Found in: f1/package.json (openai); f2/package.json (openai); f3/package.json (openai) and 1 more")
        );
        assert_eq!(
            found_in_line(&[s(1), s(2), s(3), s(4), s(5)]).as_deref(),
            Some("Found in: f1/package.json (openai); f2/package.json (openai); f3/package.json (openai) and 2 more")
        );
    }

    #[test]
    fn the_wire_shape_matches_the_server_and_an_unknown_kind_still_reads() {
        let v: Vec<AiSignalView> = serde_json::from_str(
            r#"[{"file":"a","library":"b","kind":"dev_dependency"},
                {"file":"a","library":"b","kind":"deno_import"},
                {"file":"a","library":"b","kind":"provider_host"},
                {"file":"a","library":"b","kind":"model_service"},
                {"file":"a","library":"b","kind":"dependency"},
                {"file":"a","library":"b","kind":"something_new"}]"#,
        )
        .unwrap();
        let kinds: Vec<AiSignalKind> = v.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                AiSignalKind::DevDependency,
                AiSignalKind::DenoImport,
                AiSignalKind::ProviderHost,
                AiSignalKind::ModelService,
                AiSignalKind::Dependency,
                AiSignalKind::Other,
            ]
        );
    }

    #[test]
    fn the_plain_framework_text_leaves_out_only_the_ai_app_label() {
        let frameworks = vec![
            "AI app".to_string(),
            "Next.js".to_string(),
            "Supabase".to_string(),
        ];
        assert_eq!(
            frameworks_without_ai_app(&frameworks),
            vec!["Next.js".to_string(), "Supabase".to_string()]
        );
    }
}
