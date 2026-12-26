-- The shipping room: parcels with old books, their insurance and the courier who fetches them.

CREATE TABLE packers (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120)
);

CREATE TABLE logins (
  token_hash text PRIMARY KEY,
  packer_id uuid NOT NULL REFERENCES packers (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);

CREATE TABLE parcels (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
  destination text NOT NULL CHECK (char_length(destination) BETWEEN 1 AND 400),
  value_cents integer NOT NULL CHECK (value_cents > 0),
  weight_grams integer NOT NULL CHECK (weight_grams > 0),
  packed_at timestamptz NOT NULL DEFAULT now(),
  sent_at timestamptz
);

CREATE INDEX parcels_here_idx ON parcels (packed_at) WHERE sent_at IS NULL;

-- One policy for each parcel, unless the insurer refused.
CREATE TABLE policies (
  id uuid PRIMARY KEY,
  parcel_id uuid NOT NULL REFERENCES parcels (id),
  state text NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'done', 'failed')),
  outside_number text,
  ordered_by uuid NOT NULL REFERENCES packers (id),
  ordered_at timestamptz NOT NULL DEFAULT now(),
  CHECK (state <> 'done' OR outside_number IS NOT NULL)
);

CREATE UNIQUE INDEX policies_parcel_idx ON policies (parcel_id) WHERE state <> 'failed';

-- One visit of the courier for each parcel.
CREATE TABLE pickups (
  id uuid PRIMARY KEY,
  parcel_id uuid NOT NULL REFERENCES parcels (id),
  day date NOT NULL,
  state text NOT NULL DEFAULT 'pending' CHECK (state IN ('pending', 'done', 'failed')),
  outside_number text,
  ordered_by uuid NOT NULL REFERENCES packers (id),
  ordered_at timestamptz NOT NULL DEFAULT now(),
  CHECK (state <> 'done' OR outside_number IS NOT NULL)
);

CREATE UNIQUE INDEX pickups_parcel_idx ON pickups (parcel_id) WHERE state <> 'failed';
