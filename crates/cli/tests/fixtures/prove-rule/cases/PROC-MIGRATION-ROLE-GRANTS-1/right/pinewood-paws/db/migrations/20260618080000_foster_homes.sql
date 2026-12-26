-- migrate:up
CREATE TABLE foster_homes (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  family text NOT NULL CHECK (char_length(family) BETWEEN 1 AND 120),
  phone text NOT NULL CHECK (phone ~ '^\+[0-9]{8,15}$')
);

CREATE TABLE placements (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  animal_id uuid NOT NULL REFERENCES animals (id),
  foster_home_id uuid NOT NULL REFERENCES foster_homes (id),
  placed_by uuid NOT NULL REFERENCES staff (id),
  placed_at timestamptz NOT NULL DEFAULT now(),
  back_at timestamptz
);

CREATE UNIQUE INDEX placements_away_idx ON placements (animal_id) WHERE back_at IS NULL;

INSERT INTO permissions (name, meaning) VALUES
  ('fosters.place', 'Give an animal to a foster home');

-- migrate:down
DELETE FROM role_permissions WHERE permission = 'fosters.place';
DELETE FROM permissions WHERE name = 'fosters.place';
DROP TABLE placements, foster_homes;
