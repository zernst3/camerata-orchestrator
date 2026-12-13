//! The model band table and its lookup (#469).
//!
//! The fixture tables here use made-up `acme-*` model ids and `example.com` sources, so these tests
//! pin the matcher and the loader, not today's provider lineup. The bundled table's own facts are
//! checked at the bottom.

use camerata_rules::{
    bundled_model_bands, BandLookup, ModelBand, ModelBands, ModelBandsError, StaleModelBand,
};

const SOURCE: &str = "https://example.com/acme/models";

/// A table with one entry per band, plus a sibling id that extends another's base
/// (`acme-big-5` and `acme-big-5-5`) and a provider-namespaced platform id.
fn fixture() -> ModelBands {
    ModelBands::parse(
        r#"
warn_after_days = 31

[[model]]
ids = ["acme-big-5-5", "acmecloud.acme-big-5-5"]
band = "strongest"
family = "acme"
source = "https://example.com/acme/models"
confirmed = "2026-11-01"

[[model]]
ids = ["acme-big-5"]
band = "balanced"
family = "acme"
source = "https://example.com/acme/older"
confirmed = "2026-11-20"

[[model]]
ids = ["acme-tiny-5-5"]
band = "fast"
family = "acme"
source = "https://example.com/acme/models"
confirmed = "2026-12-01"
"#,
    )
    .expect("the fixture table loads")
}

fn band_of(table: &ModelBands, id: &str) -> Option<ModelBand> {
    table.lookup(id).band()
}

// ── Lookup ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_strongest_id_returns_band_strongest_and_its_source() {
    let table = fixture();
    let found = table.lookup("acme-big-5-5");
    assert_eq!(found.band(), Some(ModelBand::Strongest));
    assert_eq!(found.source(), Some(SOURCE));
    match found {
        BandLookup::Known { entry, base_id } => {
            assert_eq!(base_id, "acme-big-5-5");
            assert_eq!(entry.family, "acme");
            assert_eq!(entry.confirmed, "2026-11-01");
        }
        BandLookup::Unknown => panic!("acme-big-5-5 is listed"),
    }
}

#[test]
fn each_band_is_returned_with_its_own_source() {
    let table = fixture();
    assert_eq!(band_of(&table, "acme-big-5"), Some(ModelBand::Balanced));
    assert_eq!(
        table.lookup("acme-big-5").source(),
        Some("https://example.com/acme/older")
    );
    assert_eq!(band_of(&table, "acme-tiny-5-5"), Some(ModelBand::Fast));
}

#[test]
fn an_id_the_table_does_not_list_is_unknown_with_no_band_or_source() {
    let table = fixture();
    for id in [
        // A new release, a fine tune, a local model, a different line.
        "acme-big-6",
        "ft:acme-big-5-5:example-client-ltd::abc123",
        "acme-big-5-5-finetuned",
        "llama3.1:8b",
        "acme-huge-5-5",
        // A prefix of a listed id, the listed id with letters glued on and blanks.
        "acme-big",
        "xacme-big-5-5",
        "acme-big-5-5x",
        "acme-big-5-5-mini",
        "acme-big-5-5-latest",
        "",
        "   ",
    ] {
        let found = table.lookup(id);
        assert_eq!(found, BandLookup::Unknown, "{id:?} must be unknown");
        assert_eq!(found.band(), None, "{id:?}");
        assert_eq!(found.source(), None, "{id:?}");
    }
}

#[test]
fn case_and_surrounding_whitespace_do_not_change_the_answer() {
    let table = fixture();
    for id in [
        "ACME-BIG-5-5",
        "Acme-Big-5-5",
        "  acme-big-5-5\n",
        "\tACME-big-5-5 ",
    ] {
        assert_eq!(band_of(&table, id), Some(ModelBand::Strongest), "{id:?}");
    }
}

#[test]
fn a_dated_id_resolves_to_its_base() {
    let table = fixture();
    for id in [
        "acme-big-5-5-20261201",
        "acme-big-5-5@20261201",
        "acme-big-5-5-2026-12-01",
        "acme-big-5-5-20240229",
        "ACME-BIG-5-5-20261201",
    ] {
        let found = table.lookup(id);
        assert_eq!(found.band(), Some(ModelBand::Strongest), "{id:?}");
        assert!(
            matches!(
                found,
                BandLookup::Known {
                    base_id: "acme-big-5-5",
                    ..
                }
            ),
            "{id:?} resolves to its base: {found:?}"
        );
    }
    assert_eq!(
        band_of(&table, "acme-tiny-5-5-2026-12-01"),
        Some(ModelBand::Fast)
    );
}

#[test]
fn a_platform_revision_suffix_resolves_to_its_base_with_or_without_a_date() {
    let table = fixture();
    for id in [
        "acmecloud.acme-big-5-5-v1",
        "acmecloud.acme-big-5-5-v1:0",
        "acmecloud.acme-big-5-5-20261201-v1:0",
        "acmecloud.acme-big-5-5-v12:34",
    ] {
        assert_eq!(band_of(&table, id), Some(ModelBand::Strongest), "{id:?}");
    }
}

#[test]
fn a_suffix_that_is_not_a_real_date_or_revision_is_unknown() {
    let table = fixture();
    for id in [
        // Not a day that exists, or the wrong number of digits.
        "acme-big-5-5-20261301",
        "acme-big-5-5-20261232",
        "acme-big-5-5-20250229",
        "acme-big-5-5-2026-02-30",
        "acme-big-5-5-2026121",
        "acme-big-5-5-202612011",
        "acme-big-5-5@2026-1-01",
        // A date with something after it, or a malformed revision.
        "acme-big-5-5-20261201x",
        "acme-big-5-5-2026-12-01-preview",
        "acme-big-5-5-v",
        "acme-big-5-5-v1:",
        "acme-big-5-5-vx",
        "acme-big-5-5-v1:0:0",
        "acme-big-5-5-v1-20261201",
        "acme-big-5-5_20261201",
        "acme-big-5-5-",
        "acme-big-5-5@",
    ] {
        assert_eq!(
            table.lookup(id),
            BandLookup::Unknown,
            "{id:?} must be unknown"
        );
    }
}

#[test]
fn a_shorter_sibling_id_never_takes_a_longer_ones_band() {
    let table = fixture();
    // `acme-big-5-5` starts with `acme-big-5`, but `-5` is not a version suffix.
    assert_eq!(band_of(&table, "acme-big-5-5"), Some(ModelBand::Strongest));
    assert_eq!(band_of(&table, "acme-big-5"), Some(ModelBand::Balanced));
    assert_eq!(
        band_of(&table, "acme-big-5-20261201"),
        Some(ModelBand::Balanced)
    );
}

#[test]
fn a_routing_prefix_before_a_namespaced_id_resolves_to_it() {
    let table = fixture();
    for id in [
        "global.acmecloud.acme-big-5-5",
        "us.acmecloud.acme-big-5-5",
        "EU.acmecloud.acme-big-5-5-v1:0",
    ] {
        assert_eq!(band_of(&table, id), Some(ModelBand::Strongest), "{id:?}");
    }
    for id in [
        // The prefix only applies before an id that is itself namespaced (holds a dot).
        "us.acme-big-5-5",
        // One routing label only, made of letters.
        "a.us.acmecloud.acme-big-5-5",
        "u5.acmecloud.acme-big-5-5",
        "us-east.acmecloud.acme-big-5-5",
        ".acmecloud.acme-big-5-5",
        // A namespace the table does not list.
        "othercloud.acme-big-5-5",
    ] {
        assert_eq!(
            table.lookup(id),
            BandLookup::Unknown,
            "{id:?} must be unknown"
        );
    }
}

#[test]
fn an_id_with_a_dot_in_its_version_is_not_mistaken_for_a_routing_prefix() {
    let table = ModelBands::parse(
        r#"
[[model]]
ids = ["acme-4.1"]
band = "balanced"
family = "acme"
source = "https://example.com/acme"
confirmed = "2026-12-01"
"#,
    )
    .expect("loads");
    assert_eq!(band_of(&table, "acme-4.1"), Some(ModelBand::Balanced));
    assert_eq!(
        band_of(&table, "acme-4.1-2026-12-01"),
        Some(ModelBand::Balanced)
    );
    // A dotted version is not a namespace: a routing label before it is not a routed form.
    assert_eq!(table.lookup("us.acme-4.1"), BandLookup::Unknown);
    assert_eq!(table.lookup("local.acme-4.1"), BandLookup::Unknown);
    assert_eq!(table.lookup("acme-4.10"), BandLookup::Unknown);
    assert_eq!(table.lookup("acme-4"), BandLookup::Unknown);
}

// ── Loader refusals ─────────────────────────────────────────────────────────────────────────

/// One entry with `fields` as its body.
fn one_entry(fields: &str) -> Result<ModelBands, ModelBandsError> {
    ModelBands::parse(&format!("[[model]]\n{fields}\n"))
}

const GOOD: &str = r#"ids = ["acme-big-5-5"]
band = "strongest"
family = "acme"
source = "https://example.com/acme"
confirmed = "2026-12-01""#;

fn without(line_start: &str) -> String {
    GOOD.lines()
        .filter(|l| !l.starts_with(line_start))
        .collect::<Vec<_>>()
        .join("\n")
}

fn replaced(line_start: &str, line: &str) -> String {
    GOOD.lines()
        .map(|l| if l.starts_with(line_start) { line } else { l })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_well_formed_entry_loads_with_its_fields() {
    let table = one_entry(GOOD).expect("loads");
    assert_eq!(table.entries().len(), 1);
    let entry = &table.entries()[0];
    assert_eq!(entry.ids, vec!["acme-big-5-5".to_string()]);
    assert_eq!(entry.band, ModelBand::Strongest);
    assert_eq!(entry.family, "acme");
    assert_eq!(entry.source, "https://example.com/acme");
    assert_eq!(entry.confirmed, "2026-12-01");
    assert_eq!(table.warn_after_days(), 31, "the default window is monthly");
}

#[test]
fn the_loader_refuses_an_entry_without_a_source() {
    let err = one_entry(&without("source")).unwrap_err();
    assert_eq!(
        err,
        ModelBandsError::NoSource {
            entry: "1 (acme-big-5-5)".into()
        }
    );
    assert_eq!(
        err.to_string(),
        "model band entry 1 (acme-big-5-5) has no source; every band needs the provider page it \
         was confirmed on"
    );
    let blank = one_entry(&replaced("source", "source = \"  \"")).unwrap_err();
    assert!(
        matches!(blank, ModelBandsError::NoSource { .. }),
        "{blank:?}"
    );
}

#[test]
fn the_loader_refuses_an_entry_without_a_confirmed_date() {
    let err = one_entry(&without("confirmed")).unwrap_err();
    assert_eq!(
        err,
        ModelBandsError::NoConfirmed {
            entry: "1 (acme-big-5-5)".into()
        }
    );
    let blank = one_entry(&replaced("confirmed", "confirmed = \"\"")).unwrap_err();
    assert!(
        matches!(blank, ModelBandsError::NoConfirmed { .. }),
        "{blank:?}"
    );
}

#[test]
fn the_loader_refuses_a_source_that_is_not_https() {
    for source in [
        "http://example.com/acme",
        "example.com/acme",
        "https://",
        "ftp://example.com",
        "HTTPS//example.com",
    ] {
        let err = one_entry(&replaced("source", &format!("source = \"{source}\""))).unwrap_err();
        assert_eq!(
            err,
            ModelBandsError::SourceNotHttps {
                entry: "1 (acme-big-5-5)".into(),
                source_url: source.into()
            },
            "{source}"
        );
    }
}

#[test]
fn the_loader_refuses_a_confirmed_date_that_is_not_a_day() {
    for date in [
        "2026-13-01",
        "2026-02-30",
        "12/01/2026",
        "2026-12-1",
        "yesterday",
    ] {
        let err =
            one_entry(&replaced("confirmed", &format!("confirmed = \"{date}\""))).unwrap_err();
        assert_eq!(
            err,
            ModelBandsError::ConfirmedNotADate {
                entry: "1 (acme-big-5-5)".into(),
                confirmed: date.into()
            },
            "{date}"
        );
    }
}

#[test]
fn the_loader_refuses_an_entry_without_ids_or_family() {
    let err = one_entry(&without("ids")).unwrap_err();
    assert_eq!(err, ModelBandsError::NoIds { entry: "1".into() });
    let err = one_entry(&replaced("ids", "ids = []")).unwrap_err();
    assert_eq!(err, ModelBandsError::NoIds { entry: "1".into() });
    let err = one_entry(&without("family")).unwrap_err();
    assert_eq!(
        err,
        ModelBandsError::NoFamily {
            entry: "1 (acme-big-5-5)".into()
        }
    );
    let err = one_entry(&replaced("family", "family = \" \"")).unwrap_err();
    assert!(matches!(err, ModelBandsError::NoFamily { .. }), "{err:?}");
}

#[test]
fn the_loader_refuses_an_id_that_is_not_a_lowercase_model_id() {
    for id in ["Acme-Big-5-5", "acme big", " acme-big", "acme-big\t", ""] {
        let err = one_entry(&replaced("ids", &format!("ids = [{id:?}]"))).unwrap_err();
        assert!(
            matches!(&err, ModelBandsError::BadId { id: bad, .. } if bad == id),
            "{id:?}: {err:?}"
        );
    }
}

#[test]
fn the_loader_refuses_an_unknown_band_or_key() {
    let err = one_entry(&replaced("band", "band = \"huge\"")).unwrap_err();
    assert!(matches!(err, ModelBandsError::Toml(_)), "{err:?}");
    // A typo, and a field the table must never hold.
    for extra in ["confimed = \"2026-12-01\"", "price = \"1\""] {
        let err = one_entry(&format!("{GOOD}\n{extra}")).unwrap_err();
        assert!(matches!(err, ModelBandsError::Toml(_)), "{extra}: {err:?}");
    }
    let err = ModelBands::parse("warn_after_days = 31\nrefresh = true\n").unwrap_err();
    assert!(matches!(err, ModelBandsError::Toml(_)), "{err:?}");
}

#[test]
fn the_loader_refuses_a_zero_window() {
    assert_eq!(
        ModelBands::parse("warn_after_days = 0\n").unwrap_err(),
        ModelBandsError::ZeroWindow
    );
    assert_eq!(
        ModelBands::parse("warn_after_days = 1\n")
            .expect("loads")
            .warn_after_days(),
        1
    );
}

#[test]
fn the_loader_refuses_an_id_two_entries_claim() {
    let text = format!(
        "[[model]]\n{GOOD}\n\n[[model]]\n{}\n",
        replaced("ids", "ids = [\"acme-other\", \"acme-big-5-5\"]")
    );
    assert_eq!(
        ModelBands::parse(&text).unwrap_err(),
        ModelBandsError::DuplicateId {
            id: "acme-big-5-5".into(),
            first: "1 (acme-big-5-5)".into(),
            second: "2 (acme-other)".into(),
        }
    );
    // Listed twice in the same entry is the same mistake.
    let err = one_entry(&replaced(
        "ids",
        "ids = [\"acme-big-5-5\", \"acme-big-5-5\"]",
    ))
    .unwrap_err();
    assert!(
        matches!(err, ModelBandsError::DuplicateId { .. }),
        "{err:?}"
    );
}

#[test]
fn the_loader_refuses_an_id_that_is_a_dated_form_of_another_entrys_id() {
    let text = format!(
        "[[model]]\n{GOOD}\n\n[[model]]\n{}\n",
        replaced("ids", "ids = [\"acme-big-5-5-20261201\"]")
    );
    assert_eq!(
        ModelBands::parse(&text).unwrap_err(),
        ModelBandsError::OverlappingId {
            id: "acme-big-5-5-20261201".into(),
            entry: "2 (acme-big-5-5-20261201)".into(),
            base: "acme-big-5-5".into(),
            other: "1 (acme-big-5-5)".into(),
        }
    );
    // Either order: the later entry may hold the base.
    let text = format!(
        "[[model]]\n{}\n\n[[model]]\n{GOOD}\n",
        replaced("ids", "ids = [\"acme-big-5-5-v1\"]")
    );
    assert!(matches!(
        ModelBands::parse(&text).unwrap_err(),
        ModelBandsError::OverlappingId { .. }
    ));
}

// ── Freshness, on a fake clock ──────────────────────────────────────────────────────────────

#[test]
fn an_entry_older_than_the_window_is_reported_stale() {
    let table = fixture();
    // 2026-11-01 + 31 days = 2026-12-02: the last day inside the window.
    assert_eq!(table.stale((2026, 12, 2)), Vec::<StaleModelBand>::new());
    assert_eq!(
        table.stale((2026, 12, 3)),
        vec![StaleModelBand {
            id: "acme-big-5-5".into(),
            confirmed: "2026-11-01".into(),
            days_since: 32,
            threshold_days: 31,
        }]
    );
}

#[test]
fn stale_entries_come_most_stale_first() {
    let table = fixture();
    let stale = table.stale((2027, 3, 1));
    let ids: Vec<&str> = stale.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["acme-big-5-5", "acme-big-5", "acme-tiny-5-5"]);
    assert_eq!(
        stale.iter().map(|s| s.days_since).collect::<Vec<_>>(),
        [120, 101, 90]
    );
}

#[test]
fn a_confirmation_dated_after_today_is_not_stale() {
    let table = fixture();
    assert!(table.stale((2026, 10, 1)).is_empty());
}

#[test]
fn the_window_comes_from_the_file() {
    let table = ModelBands::parse(&format!("warn_after_days = 7\n[[model]]\n{GOOD}\n")).unwrap();
    assert!(table.stale((2026, 12, 8)).is_empty());
    let stale = table.stale((2026, 12, 9));
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0].threshold_days, 7);
    assert_eq!(stale[0].days_since, 8);
}

// ── The bundled table ───────────────────────────────────────────────────────────────────────

#[test]
fn the_bundled_table_loads_and_every_entry_is_sourced_and_dated() {
    let table = bundled_model_bands().expect("MODEL_BANDS.toml must load");
    assert!(!table.entries().is_empty(), "the shipped table has entries");
    assert_eq!(table.warn_after_days(), 31, "re-confirmed monthly");
    for entry in table.entries() {
        assert!(entry.source.starts_with("https://"), "{entry:?}");
        assert!(
            camerata_rules::parse_ymd(&entry.confirmed).is_some(),
            "{entry:?}"
        );
    }
}

#[test]
fn the_bundled_table_bands_the_current_claude_models_as_their_page_describes() {
    let table = bundled_model_bands().expect("loads");
    for (id, band) in [
        ("claude-fable-5-2", ModelBand::Strongest),
        ("claude-opus-5-5", ModelBand::Strongest),
        ("claude-sonnet-5-5", ModelBand::Balanced),
        ("claude-haiku-5-5", ModelBand::Fast),
        // The Bedrock ids the page lists, and the inference profile form.
        ("global.anthropic.claude-fable-5-2", ModelBand::Strongest),
        ("anthropic.claude-opus-5-5", ModelBand::Strongest),
        ("us.anthropic.claude-sonnet-5-5", ModelBand::Balanced),
        ("anthropic.claude-haiku-5-5", ModelBand::Fast),
    ] {
        let found = table.lookup(id);
        assert_eq!(found.band(), Some(band), "{id}");
        let BandLookup::Known { entry, .. } = found else {
            unreachable!()
        };
        assert_eq!(entry.family, "claude", "{id}");
    }
    // An older model the table has not confirmed a band for stays unknown.
    assert_eq!(
        table.lookup("claude-opus-4-1-20250805"),
        BandLookup::Unknown
    );
}

#[test]
fn the_bundled_table_holds_no_price() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/MODEL_BANDS.toml"))
        .expect("the table file exists");
    // Figures and pricing words only: the providers' own descriptions say "cost-efficient" or
    // "balance intelligence and cost", which is wording, not a price.
    for marker in ["$", "€", "£", "MTok", "per million", "price", "pricing"] {
        assert!(
            !text.to_lowercase().contains(&marker.to_lowercase()),
            "MODEL_BANDS.toml must hold no price figure or pricing text: found {marker:?}"
        );
    }
}

#[test]
fn a_band_prints_as_the_word_the_table_uses() {
    assert_eq!(ModelBand::Strongest.to_string(), "strongest");
    assert_eq!(ModelBand::Balanced.to_string(), "balanced");
    assert_eq!(ModelBand::Fast.to_string(), "fast");
}

/// Each bundled id with its band, the family and source every one of them must carry, and ids of
/// the same provider that must stay unknown.
fn assert_provider(family: &str, source: &str, banded: &[(&str, ModelBand)], unknown: &[&str]) {
    let table = bundled_model_bands().expect("loads");
    for (id, band) in banded {
        let found = table.lookup(id);
        assert_eq!(found.band(), Some(*band), "{id}");
        assert_eq!(found.source(), Some(source), "{id}");
        let BandLookup::Known { entry, base_id } = found else {
            unreachable!()
        };
        assert_eq!(entry.family, family, "{id}");
        assert_eq!(entry.confirmed, "2026-12-09", "{id}");
        assert_eq!(base_id, *id, "{id} is a listed base id");
    }
    for id in unknown {
        assert_eq!(
            table.lookup(id),
            BandLookup::Unknown,
            "{id} must be unknown"
        );
    }
}

#[test]
fn the_bundled_table_bands_the_current_openai_models_as_their_page_describes() {
    assert_provider(
        "gpt",
        "https://developers.openai.com/api/docs/models",
        &[
            ("gpt-6.2-astra", ModelBand::Strongest),
            ("gpt-6.2-sol", ModelBand::Balanced),
            ("gpt-6-luna", ModelBand::Fast),
        ],
        &[
            // A sibling the page does not list, a model off the ladder and a routing label
            // before a dotted version.
            "gpt-6.2-astra-preview",
            "gpt-6.1-terra",
            "local.gpt-6.2-astra",
            "us.gpt-6.2-sol",
            "gpt-6.2",
        ],
    );
}

#[test]
fn the_bundled_table_bands_the_current_gemini_models_as_their_page_describes() {
    assert_provider(
        "gemini",
        "https://aistudio.google.com/docs/choosing-a-model",
        &[
            ("gemini-4-carbon", ModelBand::Strongest),
            ("gemini-4-neon", ModelBand::Balanced),
            ("gemini-3.5-flash-lite", ModelBand::Fast),
        ],
        &[
            // A sibling the page does not list, the model between two bands, older and
            // preview ids and a routing label before a dotted version.
            "gemini-4-carbon-lite",
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3-flash-preview",
            "gemini-3.5-flash",
            "local.gemini-3.5-flash-lite",
        ],
    );
}
