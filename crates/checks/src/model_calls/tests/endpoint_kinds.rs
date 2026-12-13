//! The image, audio, embedding and moderation endpoints (#836): each SDK's calls are entries with
//! their kind and their model id, and the calls next to them that reach no model are not. Every
//! case reads a small fixture file under `tests/fixtures/model-calls/endpoint-kinds`; each model
//! id in a fixture names its call, so the expected kind is read by model id.

use super::*;

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!(
            "../../../tests/fixtures/model-calls/endpoint-kinds/",
            $name
        ))
    };
}

use Operation::{Embedding, Image, Moderation, Speech, Transcription, Translation};

/// Every entry of one file as (model id, kind), sorted by model id. An entry with no model id
/// named shows as `-`.
fn kinds(path: &str, source: &str) -> Vec<(String, Option<Operation>)> {
    let inv = inventory(&[(path, source)]);
    assert!(inv.unread.is_empty(), "{:?}", inv.unread);
    let mut out: Vec<(String, Option<Operation>)> = inv
        .map
        .call_sites()
        .iter()
        .map(|s| (s.model.value().unwrap_or("-").to_string(), operation(s)))
        .collect();
    out.sort();
    out
}

#[track_caller]
fn expect(path: &str, source: &str, want: &[(&str, Operation)]) {
    let mut want: Vec<(String, Option<Operation>)> = want
        .iter()
        .map(|(model, op)| (model.to_string(), Some(*op)))
        .collect();
    want.sort();
    assert_eq!(kinds(path, source), want);
}

// ── OpenAI ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn openai_javascript_images_audio_embeddings_and_moderations_are_entries_with_their_kind() {
    expect(
        "src/media.ts",
        fixture!("openai.ts"),
        &[
            ("acme-image-generate", Image),
            ("acme-image-edit", Image),
            ("acme-image-variation", Image),
            ("acme-speech", Speech),
            ("acme-transcription", Transcription),
            ("acme-translation", Translation),
            ("acme-embedding", Embedding),
            ("acme-moderation", Moderation),
            ("-", Moderation),
        ],
    );
}

#[test]
fn openai_javascript_a_moderation_with_no_model_says_the_default_applies() {
    let found = sites(&[("src/media.ts", fixture!("openai.ts"))]);
    let default = found
        .iter()
        .find(|s| s.model.value().is_none())
        .expect("the moderation with no model");
    assert!(model_reason(default).contains("default model"));
    assert_eq!(provider(default), Some("openai"));
    assert_eq!(default.library, "openai");
}

#[test]
fn openai_python_images_audio_embeddings_and_moderations_are_entries_with_their_kind() {
    expect(
        "app/media.py",
        fixture!("openai.py"),
        &[
            ("acme-image-generate", Image),
            ("acme-image-edit", Image),
            ("acme-image-variation", Image),
            ("acme-speech", Speech),
            ("acme-transcription", Transcription),
            ("acme-translation", Translation),
            ("acme-embedding", Embedding),
            ("acme-moderation", Moderation),
            ("acme-module-image", Image),
            ("acme-async-transcription", Transcription),
        ],
    );
}

#[test]
fn openai_twin_voice_management_provenance_and_other_libraries_are_not_entries() {
    none("src/manage.ts", fixture!("openai_twin.ts"));
    none("app/manage.py", fixture!("openai_twin.py"));
}

// ── Anthropic: no such endpoint exists ──────────────────────────────────────────────────────

#[test]
fn anthropic_twin_has_no_image_audio_embedding_or_moderation_endpoint() {
    // No call gets a kind. Each names a model on a listed client, so since #998 each is an
    // entry whose operation is not determined, never silently dropped.
    unlisted_only("src/none.ts", fixture!("anthropic_twin.ts"), 4);
    unlisted_only("app/none.py", fixture!("anthropic_twin.py"), 4);
}

// ── Google Gen AI ───────────────────────────────────────────────────────────────────────────

#[test]
fn google_javascript_image_endpoints_are_entries_with_their_kind() {
    expect(
        "src/media.ts",
        fixture!("google.ts"),
        &[
            ("acme-image-generate", Image),
            ("acme-image-edit", Image),
            ("acme-image-upscale", Image),
            ("acme-image-recontext", Image),
            ("acme-image-segment", Image),
            ("acme-embedding", Embedding),
        ],
    );
}

#[test]
fn google_python_image_endpoints_are_entries_with_their_kind() {
    expect(
        "app/media.py",
        fixture!("google.py"),
        &[
            ("acme-image-generate", Image),
            ("acme-image-edit", Image),
            ("acme-image-upscale", Image),
            ("acme-image-recontext", Image),
            ("acme-image-segment", Image),
            ("acme-embedding", Embedding),
            ("acme-async-image", Image),
        ],
    );
}

#[test]
fn google_twin_model_metadata_has_no_kind() {
    // `models.get` names a model, so since #998 it is an entry with no kind; `models.list`
    // names none and is still not one.
    unlisted_only("src/look.ts", fixture!("google_twin.ts"), 1);
    unlisted_only("app/look.py", fixture!("google_twin.py"), 1);
}

// ── Mistral ─────────────────────────────────────────────────────────────────────────────────

#[test]
fn mistral_javascript_speech_transcription_and_moderation_are_entries_with_their_kind() {
    expect(
        "src/media.ts",
        fixture!("mistral.ts"),
        &[
            ("acme-speech", Speech),
            ("acme-transcription", Transcription),
            ("acme-transcription-stream", Transcription),
            ("acme-moderation", Moderation),
            ("acme-moderation-chat", Moderation),
            ("acme-embedding", Embedding),
        ],
    );
}

#[test]
fn mistral_python_speech_transcription_and_moderation_are_entries_with_their_kind() {
    expect(
        "app/media.py",
        fixture!("mistral.py"),
        &[
            ("acme-speech", Speech),
            ("acme-transcription", Transcription),
            ("acme-transcription-stream", Transcription),
            ("acme-moderation", Moderation),
            ("acme-moderation-chat", Moderation),
            ("acme-embedding", Embedding),
            ("acme-async-speech", Speech),
            ("acme-async-transcription", Transcription),
            ("acme-async-transcription-stream", Transcription),
            ("acme-async-moderation", Moderation),
            ("acme-async-moderation-chat", Moderation),
        ],
    );
}

#[test]
fn mistral_twin_voice_management_is_not_an_entry() {
    none("src/voices.ts", fixture!("mistral_twin.ts"));
    none("app/voices.py", fixture!("mistral_twin.py"));
}

// ── Vercel AI SDK ───────────────────────────────────────────────────────────────────────────

#[test]
fn vercel_image_speech_and_transcription_functions_are_entries_with_their_kind() {
    expect(
        "src/media.ts",
        fixture!("vercel.ts"),
        &[
            ("acme-image", Image),
            ("acme-image-old", Image),
            ("acme-speech", Speech),
            ("acme-speech-old", Speech),
            ("acme-speech-stream", Speech),
            ("acme-transcription", Transcription),
            ("acme-transcription-old", Transcription),
            ("acme-transcription-stream", Transcription),
            ("acme-transcription-stream-old", Transcription),
            ("acme-embedding", Embedding),
        ],
    );
    // The provider comes from the model value, as for the text functions.
    for site in sites(&[("src/media.ts", fixture!("vercel.ts"))]) {
        assert_eq!(provider(&site), Some("openai"), "{site:#?}");
        assert_eq!(site.library, "ai");
    }
}

#[test]
fn vercel_twin_functions_of_the_same_names_from_elsewhere_are_not_entries() {
    none("src/media.ts", fixture!("vercel_twin.ts"));
}

// ── The kinds in the map's JSON ─────────────────────────────────────────────────────────────

#[test]
fn each_kind_has_its_own_name_in_the_map() {
    for (op, name) in [
        (Image, "image"),
        (Speech, "speech"),
        (Transcription, "transcription"),
        (Translation, "translation"),
        (Moderation, "moderation"),
    ] {
        assert_eq!(
            serde_json::to_value(op).unwrap(),
            serde_json::json!(name),
            "{op:?}"
        );
    }
}
