//! Tables that a platform or an extension makes and no file of the app describes in full. A file
//! that makes one is a stand-in for tests, so what it lacks is no difference.

use camerata_api_types::app_database::{Name, Place, Table};

use crate::supabase::replay_files::series;

/// The tables with the columns that are known, by schema and name. A column that is not here is
/// left open and never called missing.
const TABLES: &[(&str, &str, &str)] = &[
    (
        "auth",
        "users",
        "instance_id id aud role email encrypted_password email_confirmed_at invited_at \
         confirmation_token confirmation_sent_at recovery_token recovery_sent_at \
         email_change_token_new email_change email_change_sent_at last_sign_in_at \
         raw_app_meta_data raw_user_meta_data is_super_admin created_at updated_at phone \
         phone_confirmed_at phone_change phone_change_token phone_change_sent_at confirmed_at \
         email_change_token_current email_change_confirm_status banned_until \
         reauthentication_token reauthentication_sent_at is_sso_user deleted_at is_anonymous",
    ),
    (
        "auth",
        "identities",
        "provider_id user_id identity_data provider last_sign_in_at created_at updated_at email id",
    ),
    (
        "auth",
        "sessions",
        "id user_id created_at updated_at factor_id aal not_after refreshed_at user_agent ip tag \
         oauth_client_id refresh_token_hmac_key refresh_token_counter scopes",
    ),
    (
        "auth",
        "mfa_factors",
        "id user_id friendly_name factor_type status created_at updated_at secret phone \
         last_challenged_at web_authn_credential web_authn_aaguid last_webauthn_challenge_data",
    ),
    (
        "auth",
        "refresh_tokens",
        "instance_id id token user_id revoked created_at updated_at parent session_id",
    ),
    (
        "storage",
        "buckets",
        "id name owner created_at updated_at public avif_autodetection file_size_limit \
         allowed_mime_types owner_id",
    ),
    (
        "storage",
        "objects",
        "id bucket_id name owner created_at updated_at last_accessed_at metadata path_tokens \
         version owner_id user_metadata",
    ),
    (
        "cron",
        "job",
        "jobid schedule command nodename nodeport database username active jobname",
    ),
    (
        "cron",
        "job_run_details",
        "jobid runid job_pid database username command status return_message start_time end_time",
    ),
];

/// Whether what a file makes shows that the app describes the schema itself. What a script makes for
/// tests in a schema of the platform does not.
pub(super) fn shows_the_schema(name: &Name, made_at: &Place) -> bool {
    let mut all = TABLES.iter();
    !all.any(|(schema, _, _)| name.schema == *schema) || series(&made_at.path).is_some()
}

/// Whether the table comes with the platform: it is one of the known ones, and no migration makes
/// one of its own with this name.
pub(super) fn makes(name: &Name, tables: &[(&str, &Table)]) -> bool {
    known(name).is_some()
        && !tables
            .iter()
            .any(|(_, t)| t.made && series(&t.place.path).is_some())
}

pub(super) fn has(name: &Name, column: &str) -> bool {
    known(name).is_some_and(|columns| columns.split_whitespace().any(|c| c == column))
}

fn known(name: &Name) -> Option<&'static str> {
    let mut all = TABLES.iter();
    let one = all.find(|(schema, table, _)| name.schema == *schema && name.name == *table)?;
    Some(one.2)
}
