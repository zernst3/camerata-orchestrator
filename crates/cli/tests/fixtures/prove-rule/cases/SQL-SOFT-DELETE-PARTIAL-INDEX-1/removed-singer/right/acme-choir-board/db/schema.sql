-- Choirs, their singers and what they sing.

CREATE TABLE singers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  subject text NOT NULL UNIQUE,
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  phone text CHECK (phone ~ '^\+[0-9]{8,15}$'),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE choirs (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  town text NOT NULL CHECK (char_length(town) BETWEEN 1 AND 80),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE memberships (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  choir_id uuid NOT NULL REFERENCES choirs (id),
  singer_id uuid NOT NULL REFERENCES singers (id),
  role text NOT NULL DEFAULT 'singer' CHECK (role IN ('singer', 'conductor')),
  voice text NOT NULL CHECK (voice IN ('soprano', 'alto', 'tenor', 'bass')),
  added_by uuid REFERENCES singers (id),
  created_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz,
  deleted_by uuid REFERENCES singers (id)
);

CREATE UNIQUE INDEX memberships_current_idx
  ON memberships (choir_id, singer_id)
  WHERE deleted_at IS NULL;
CREATE INDEX memberships_singer_idx ON memberships (singer_id);

CREATE TABLE songs (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  choir_id uuid NOT NULL REFERENCES choirs (id),
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
  composer text NOT NULL CHECK (char_length(composer) BETWEEN 1 AND 120),
  voices smallint NOT NULL CHECK (voices BETWEEN 1 AND 16),
  added_by uuid NOT NULL REFERENCES singers (id),
  created_at timestamptz NOT NULL DEFAULT now(),
  deleted_at timestamptz
);

CREATE INDEX songs_choir_title_idx ON songs (choir_id, title);
