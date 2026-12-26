-- migrate:up
CREATE TABLE roles (
  name text PRIMARY KEY
);

CREATE TABLE permissions (
  name text PRIMARY KEY,
  meaning text NOT NULL
);

CREATE TABLE role_permissions (
  role text NOT NULL REFERENCES roles (name),
  permission text NOT NULL REFERENCES permissions (name),
  PRIMARY KEY (role, permission)
);

INSERT INTO roles (name) VALUES ('kennel'), ('vet'), ('office'), ('manager');

INSERT INTO permissions (name, meaning) VALUES
  ('animals.read', 'See the animals'),
  ('animals.admit', 'Take in an animal');

INSERT INTO role_permissions (role, permission) VALUES
  ('kennel', 'animals.read'),
  ('vet', 'animals.read'),
  ('office', 'animals.read'),
  ('office', 'animals.admit'),
  ('manager', 'animals.read'),
  ('manager', 'animals.admit');

CREATE TABLE staff (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  role text NOT NULL REFERENCES roles (name)
);

CREATE TABLE logins (
  token_hash text PRIMARY KEY,
  staff_id uuid NOT NULL REFERENCES staff (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);

CREATE TABLE animals (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 60),
  species text NOT NULL CHECK (char_length(species) BETWEEN 1 AND 40),
  admitted_by uuid NOT NULL REFERENCES staff (id),
  admitted_at timestamptz NOT NULL DEFAULT now()
);

-- migrate:down
DROP TABLE animals, logins, staff, role_permissions, permissions, roles;
