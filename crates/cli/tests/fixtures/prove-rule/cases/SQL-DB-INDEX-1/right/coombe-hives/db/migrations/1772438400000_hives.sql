-- Up Migration
-- The hive book of the Coombe Beekeepers: who keeps which hive and what was seen at each visit.

CREATE TABLE keepers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  email text NOT NULL UNIQUE,
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE apiaries (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL UNIQUE CHECK (char_length(name) BETWEEN 1 AND 80),
  parish text NOT NULL CHECK (char_length(parish) BETWEEN 1 AND 80)
);

-- The five breeds that the club allows. The list has not changed since the club was founded.
CREATE TABLE breeds (
  code text PRIMARY KEY,
  name text NOT NULL UNIQUE
);

INSERT INTO breeds (code, name) VALUES
  ('BUC', 'Buckfast'),
  ('CAR', 'Carniolan'),
  ('LIG', 'Italian'),
  ('MEL', 'Dark European'),
  ('LOC', 'Local cross');

CREATE TABLE hives (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  apiary_id uuid NOT NULL REFERENCES apiaries (id),
  breed_code text NOT NULL REFERENCES breeds (code),
  label text NOT NULL CHECK (char_length(label) BETWEEN 1 AND 40),
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (apiary_id, label)
);

CREATE TABLE harvests (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  hive_id uuid NOT NULL REFERENCES hives (id) ON DELETE CASCADE,
  taken_on date NOT NULL,
  grams integer NOT NULL CHECK (grams > 0),
  UNIQUE (hive_id, taken_on)
);

CREATE TABLE hive_keepers (
  hive_id uuid NOT NULL REFERENCES hives (id) ON DELETE CASCADE,
  keeper_id uuid NOT NULL REFERENCES keepers (id) ON DELETE CASCADE,
  PRIMARY KEY (hive_id, keeper_id)
);
CREATE INDEX hive_keepers_keeper_idx ON hive_keepers (keeper_id);

-- One row for each visit to a hive, up to two a week from March to October.
CREATE TABLE inspections (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  hive_id uuid NOT NULL REFERENCES hives (id) ON DELETE CASCADE,
  inspected_at timestamptz NOT NULL DEFAULT now(),
  frames_of_brood smallint NOT NULL CHECK (frames_of_brood BETWEEN 0 AND 20),
  queen_seen boolean NOT NULL,
  notes text NOT NULL DEFAULT '' CHECK (char_length(notes) <= 2000)
);
CREATE INDEX inspections_hive_idx ON inspections (hive_id, inspected_at DESC);

-- Down Migration
DROP TABLE harvests, inspections, hive_keepers, hives, breeds, apiaries, keepers;
