-- Made-up migration of the Acme billing desk (acme-ai-sample, #460): turns on pgvector.
CREATE EXTENSION IF NOT EXISTS vector; -- planted: pgvector-migration
CREATE TABLE acme_doc_chunks (id bigserial PRIMARY KEY, embedding vector(1536));
