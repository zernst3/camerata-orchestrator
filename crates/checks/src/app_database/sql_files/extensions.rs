//! What the extensions of a database create. The migrations only name the extension.

use camerata_api_types::app_database::Hides;

/// Extensions with all functions they create that a caller could want, by the PostgreSQL
/// documentation and the SQL file of the extension itself. They create no table in the schema of
/// the app.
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
    (
        "vector",
        &[
            "array_to_halfvec",
            "array_to_sparsevec",
            "array_to_vector",
            "avg",
            "binary_quantize",
            "cosine_distance",
            "halfvec",
            "halfvec_accum",
            "halfvec_add",
            "halfvec_avg",
            "halfvec_cmp",
            "halfvec_combine",
            "halfvec_concat",
            "halfvec_eq",
            "halfvec_ge",
            "halfvec_gt",
            "halfvec_in",
            "halfvec_l2_squared_distance",
            "halfvec_le",
            "halfvec_lt",
            "halfvec_mul",
            "halfvec_ne",
            "halfvec_negative_inner_product",
            "halfvec_out",
            "halfvec_recv",
            "halfvec_send",
            "halfvec_spherical_distance",
            "halfvec_sub",
            "halfvec_to_float4",
            "halfvec_to_sparsevec",
            "halfvec_to_vector",
            "halfvec_typmod_in",
            "hamming_distance",
            "hnsw_bit_support",
            "hnsw_halfvec_support",
            "hnsw_sparsevec_support",
            "hnswhandler",
            "inner_product",
            "ivfflat_bit_support",
            "ivfflat_halfvec_support",
            "ivfflathandler",
            "jaccard_distance",
            "l1_distance",
            "l2_distance",
            "l2_norm",
            "l2_normalize",
            "sparsevec",
            "sparsevec_cmp",
            "sparsevec_eq",
            "sparsevec_ge",
            "sparsevec_gt",
            "sparsevec_in",
            "sparsevec_l2_squared_distance",
            "sparsevec_le",
            "sparsevec_lt",
            "sparsevec_ne",
            "sparsevec_negative_inner_product",
            "sparsevec_out",
            "sparsevec_recv",
            "sparsevec_send",
            "sparsevec_to_halfvec",
            "sparsevec_to_vector",
            "sparsevec_typmod_in",
            "subvector",
            "sum",
            "vector",
            "vector_accum",
            "vector_add",
            "vector_avg",
            "vector_cmp",
            "vector_combine",
            "vector_concat",
            "vector_dims",
            "vector_eq",
            "vector_ge",
            "vector_gt",
            "vector_in",
            "vector_l2_squared_distance",
            "vector_le",
            "vector_lt",
            "vector_mul",
            "vector_ne",
            "vector_negative_inner_product",
            "vector_norm",
            "vector_out",
            "vector_recv",
            "vector_send",
            "vector_spherical_distance",
            "vector_sub",
            "vector_to_float4",
            "vector_to_halfvec",
            "vector_to_sparsevec",
            "vector_typmod_in",
        ],
    ),
    (
        "http",
        &[
            "bytea_to_text",
            "http",
            "http_delete",
            "http_get",
            "http_head",
            "http_header",
            "http_headers",
            "http_list_curlopt",
            "http_patch",
            "http_post",
            "http_put",
            "http_reset_curlopt",
            "http_set_curlopt",
            "text_to_bytea",
            "urlencode",
        ],
    ),
    (
        "pgjwt",
        &[
            "algorithm_sign",
            "sign",
            "try_cast_double",
            "url_decode",
            "url_encode",
            "verify",
        ],
    ),
    (
        "citext",
        &[
            "citext",
            "citext_cmp",
            "citext_eq",
            "citext_ge",
            "citext_gt",
            "citext_hash",
            "citext_larger",
            "citext_le",
            "citext_lt",
            "citext_ne",
            "citext_smaller",
            "citextin",
            "citextout",
            "citextrecv",
            "citextsend",
            "max",
            "min",
            "regexp_match",
            "regexp_matches",
            "regexp_replace",
            "regexp_split_to_array",
            "regexp_split_to_table",
            "replace",
            "split_part",
            "strpos",
            "texticlike",
            "texticnlike",
            "texticregexeq",
            "texticregexne",
            "translate",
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

/// Extensions that create views, with everything that a query could want of them.
const WITH_VIEWS: &[(&str, &[&str])] = &[(
    "pg_stat_statements",
    &[
        "pg_stat_statements",
        "pg_stat_statements_info",
        "pg_stat_statements_reset",
    ],
)];

/// Extensions that create functions and types, and no table or view in the schema of the app.
const ONLY_FUNCTIONS: &[&str] = &[
    "autoinc",
    "bloom",
    "cube",
    "dblink",
    "dict_int",
    "dict_xsyn",
    "earthdistance",
    "file_fdw",
    "hstore",
    "index_advisor",
    "insert_username",
    "intarray",
    "isn",
    "lo",
    "ltree",
    "pageinspect",
    "pg_hashids",
    "pg_jsonschema",
    "pgrowlocks",
    "pgstattuple",
    "plpgsql_check",
    "postgres_fdw",
    "refint",
    "seg",
    "sslinfo",
    "tablefunc",
    "tcn",
    "tsm_system_rows",
    "tsm_system_time",
    "xml2",
];

/// Extensions that create functions, and these tables and views.
const WITH_TABLES: &[(&str, &[&str])] = &[(
    "postgis",
    &["geography_columns", "geometry_columns", "spatial_ref_sys"],
)];

/// The extension that keeps everything in a schema of its own, but for a view `decrypted_orders`
/// beside a table whose columns it encrypts.
pub(super) const WITH_DECRYPTED_VIEWS: &str = "pgsodium";

/// What an extension may create that no list has.
pub(super) fn all_hidden(extension: &str) -> Vec<Hides> {
    if extension == WITH_DECRYPTED_VIEWS {
        return Vec::new();
    }
    if ONLY_FUNCTIONS.contains(&extension) {
        return vec![Hides::AllFunctions];
    }
    if let Some((_, tables)) = WITH_TABLES.iter().find(|(name, _)| *name == extension) {
        let tables = tables.iter().map(ToString::to_string).collect();
        return vec![Hides::AllFunctions, Hides::Names(tables)];
    }
    vec![hides(extension)]
}

fn hides(extension: &str) -> Hides {
    let mut with_views = WITH_VIEWS.iter();
    if let Some((_, names)) = with_views.find(|(name, _)| *name == extension) {
        return Hides::Names(names.iter().map(ToString::to_string).collect());
    }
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
