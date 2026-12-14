//! pgvector: listed from a migration that creates the extension, access not determined.

use super::*;

#[test]
fn a_migration_creating_the_vector_extension_lists_pgvector() {
    let found = stores(&[(
        "db/migrations/0004_embeddings.sql",
        "-- the embeddings table\nCREATE EXTENSION IF NOT EXISTS vector;\nCREATE TABLE doc_chunks (id bigserial, embedding vector(1536));\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
    let store = &found[0];
    assert_eq!(store.library, "pgvector");
    assert_eq!(store.location().line, 2);
    not_determined(&store.access, "access is not determined");
    assert!(store.name.reason().is_some());
}

#[test]
fn twin_a_commented_out_extension_and_a_non_migration_file_list_nothing() {
    let found = stores(&[
        (
            "db/migrations/0004_embeddings.sql",
            "-- CREATE EXTENSION vector;\nCREATE TABLE notes (id bigserial);\n",
        ),
        ("docs/setup.sql", "CREATE EXTENSION vector;\n"),
    ]);
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn an_alembic_migration_lists_pgvector() {
    let found = stores(&[(
        "alembic/versions/a1b2_vectors.sql",
        "create extension if not exists \"vector\";\n",
    )]);
    assert_eq!(found.len(), 1, "{found:#?}");
}
