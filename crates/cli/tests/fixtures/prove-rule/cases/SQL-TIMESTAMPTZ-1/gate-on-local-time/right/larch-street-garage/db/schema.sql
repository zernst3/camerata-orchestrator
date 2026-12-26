-- Larch Street Garage: planned closings, season tickets and the cars that come and go.

-- Days on which the garage is cleaned or repaired, as they are printed on the notice at the entry.
CREATE TABLE closings (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  starts_local timestamp NOT NULL,
  ends_local timestamp NOT NULL,
  zone_name text NOT NULL,
  reason text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 200),
  CHECK (ends_local > starts_local)
);

CREATE TABLE season_tickets (
  plate text PRIMARY KEY CHECK (plate = upper(plate)),
  holder text NOT NULL CHECK (char_length(holder) BETWEEN 1 AND 120),
  valid_from date NOT NULL,
  valid_until date NOT NULL,
  CHECK (valid_until >= valid_from)
);

CREATE TABLE stays (
  ticket uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  plate text NOT NULL CHECK (plate = upper(plate)),
  entered_at timestamptz NOT NULL,
  paid_cents integer CHECK (paid_cents >= 0),
  paid_at timestamptz,
  left_at timestamptz,
  CHECK ((paid_at IS NULL) = (paid_cents IS NULL))
);

-- A car can only be inside once.
CREATE UNIQUE INDEX stays_inside_idx ON stays (plate) WHERE left_at IS NULL;
