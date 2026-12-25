//! What the extensions of a database create. The migrations only name the extension.

use camerata_api_types::app_database::Hides;

/// Extensions with all functions they create that a caller could want, by the PostgreSQL
/// documentation. They create no table in the schema of the app.
const KNOWN: &[(&str, &[&str])] = &[
    (
        "pgcrypto",
        &[
            "armor",
            "crypt",
            "dearmor",
            "decrypt",
            "decrypt_iv",
            "digest",
            "encrypt",
            "encrypt_iv",
            "gen_random_bytes",
            "gen_random_uuid",
            "gen_salt",
            "hmac",
            "pgp_armor_headers",
            "pgp_key_id",
            "pgp_pub_decrypt",
            "pgp_pub_decrypt_bytea",
            "pgp_pub_encrypt",
            "pgp_pub_encrypt_bytea",
            "pgp_sym_decrypt",
            "pgp_sym_decrypt_bytea",
            "pgp_sym_encrypt",
            "pgp_sym_encrypt_bytea",
        ],
    ),
    (
        "uuid-ossp",
        &[
            "uuid_generate_v1",
            "uuid_generate_v1mc",
            "uuid_generate_v3",
            "uuid_generate_v4",
            "uuid_generate_v5",
            "uuid_nil",
            "uuid_ns_dns",
            "uuid_ns_oid",
            "uuid_ns_url",
            "uuid_ns_x500",
        ],
    ),
    (
        "pg_trgm",
        &[
            "set_limit",
            "show_limit",
            "show_trgm",
            "similarity",
            "strict_word_similarity",
            "word_similarity",
        ],
    ),
    ("unaccent", &["unaccent"]),
    ("moddatetime", &["moddatetime"]),
    (
        "fuzzystrmatch",
        &[
            "daitch_mokotoff",
            "difference",
            "dmetaphone",
            "dmetaphone_alt",
            "levenshtein",
            "levenshtein_less_equal",
            "metaphone",
            "soundex",
        ],
    ),
    // These serve indexes, or put what they create in a schema of their own.
    ("btree_gin", &[]),
    ("btree_gist", &[]),
    ("pg_cron", &[]),
    ("pg_net", &[]),
    ("pg_graphql", &[]),
    ("pgmq", &[]),
    ("supabase_vault", &[]),
    ("plpgsql", &[]),
];

/// What an extension may create that no list has.
pub(super) fn hides(extension: &str) -> Hides {
    match KNOWN.iter().find(|(name, _)| *name == extension) {
        Some((_, [])) => Hides::Nothing,
        Some((_, functions)) => {
            Hides::Functions(functions.iter().map(ToString::to_string).collect())
        }
        None => Hides::TablesAndFunctions,
    }
}

/// The extensions that a new Supabase project has before any migration runs.
pub(super) const ALWAYS_THERE: &[&str] = &["pgcrypto", "uuid-ossp"];
