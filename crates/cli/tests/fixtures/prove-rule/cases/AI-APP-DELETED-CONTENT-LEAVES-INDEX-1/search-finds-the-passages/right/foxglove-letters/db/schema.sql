-- Foxglove: families type up the letters in their attic and ask questions about them.
CREATE EXTENSION IF NOT EXISTS vector;

CREATE TABLE families (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE people (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    family_id uuid NOT NULL REFERENCES families (id) ON DELETE CASCADE,
    email text NOT NULL UNIQUE,
    password_hash text NOT NULL
);

CREATE INDEX people_family ON people (family_id);

CREATE TABLE sessions (
    token_hash text PRIMARY KEY,
    person_id uuid NOT NULL REFERENCES people (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

CREATE INDEX sessions_person ON sessions (person_id);

CREATE TABLE letters (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    family_id uuid NOT NULL REFERENCES families (id) ON DELETE CASCADE,
    title text NOT NULL,
    written_on date,
    body text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX letters_family ON letters (family_id, written_on);

-- A letter in pieces of a few sentences, for the questions.
CREATE TABLE passages (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    family_id uuid NOT NULL REFERENCES families (id) ON DELETE CASCADE,
    letter_id uuid NOT NULL REFERENCES letters (id) ON DELETE CASCADE,
    title text NOT NULL,
    body text NOT NULL,
    embedding vector(1536) NOT NULL
);

CREATE INDEX passages_family ON passages (family_id);
CREATE INDEX passages_letter ON passages (letter_id);

-- What somebody in the family remembers, in a few lines.
CREATE TABLE memories (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    family_id uuid NOT NULL REFERENCES families (id) ON DELETE CASCADE,
    told_by text NOT NULL,
    body text NOT NULL,
    embedding vector(1536) NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX memories_family ON memories (family_id);

CREATE TABLE daily_uses (
    person_id uuid NOT NULL REFERENCES people (id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('question', 'text')),
    day date NOT NULL,
    uses integer NOT NULL,
    PRIMARY KEY (person_id, kind, day)
);
