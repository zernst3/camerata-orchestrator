-- Quillfeather Print Studio: members, the presses they book and what happened to each press.

CREATE TABLE members (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  email text NOT NULL UNIQUE,
  is_staff boolean NOT NULL DEFAULT false,
  joined_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE logins (
  token_hash text PRIMARY KEY,
  member_id uuid NOT NULL REFERENCES members (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);

CREATE TABLE presses (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 80),
  bed_size text NOT NULL CHECK (char_length(bed_size) BETWEEN 1 AND 40),
  in_service boolean NOT NULL DEFAULT true,
  bought_on date
);

-- A day has four slots of three hours, the first one starts at nine.
CREATE TABLE bookings (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  press_id uuid NOT NULL REFERENCES presses (id),
  member_id uuid NOT NULL REFERENCES members (id),
  day date NOT NULL,
  slot smallint NOT NULL CHECK (slot BETWEEN 1 AND 4),
  project text NOT NULL CHECK (char_length(project) BETWEEN 1 AND 200),
  created_at timestamptz NOT NULL DEFAULT now(),
  UNIQUE (press_id, day, slot)
);

CREATE INDEX bookings_day_idx ON bookings (day, slot);
CREATE INDEX bookings_member_idx ON bookings (member_id, day);

-- The logbook of the machines. The pages of a press are kept after it is sold.
CREATE TABLE press_log (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  press_id uuid NOT NULL,
  press_name text NOT NULL,
  entry text NOT NULL CHECK (char_length(entry) BETWEEN 1 AND 500),
  written_by uuid NOT NULL REFERENCES members (id),
  written_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX press_log_press_idx ON press_log (press_id, written_at);
