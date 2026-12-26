-- Up Migration
CREATE TABLE people (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  email text NOT NULL UNIQUE,
  teaches boolean NOT NULL DEFAULT false
);

CREATE TABLE logins (
  token_hash text PRIMARY KEY,
  person_id uuid NOT NULL REFERENCES people (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);

CREATE TABLE lessons (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  teacher_id uuid NOT NULL REFERENCES people (id),
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
  starts_at timestamptz NOT NULL,
  note text CHECK (char_length(note) <= 500)
);

CREATE INDEX lessons_teacher_idx ON lessons (teacher_id, starts_at);

CREATE TABLE bookings (
  lesson_id uuid NOT NULL REFERENCES lessons (id),
  person_id uuid NOT NULL REFERENCES people (id),
  child_name text NOT NULL CHECK (char_length(child_name) BETWEEN 1 AND 80),
  booked_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (lesson_id, person_id, child_name)
);

CREATE INDEX bookings_person_idx ON bookings (person_id);

-- Down Migration
DROP TABLE bookings;
DROP TABLE lessons;
DROP TABLE logins;
DROP TABLE people;
