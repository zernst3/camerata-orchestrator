-- migrate:up
INSERT INTO role_permissions (role, permission) VALUES
  ('office', 'fosters.place'),
  ('manager', 'fosters.place');

CREATE TABLE prescriptions (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  animal_id uuid NOT NULL REFERENCES animals (id),
  medicine text NOT NULL CHECK (char_length(medicine) BETWEEN 1 AND 120),
  dose text NOT NULL CHECK (char_length(dose) BETWEEN 1 AND 60),
  first_day date NOT NULL,
  last_day date NOT NULL,
  written_by uuid NOT NULL REFERENCES staff (id),
  written_at timestamptz NOT NULL DEFAULT now(),
  CHECK (last_day >= first_day)
);

CREATE INDEX prescriptions_animal_idx ON prescriptions (animal_id, last_day);

CREATE TABLE doses_given (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  prescription_id uuid NOT NULL REFERENCES prescriptions (id),
  given_by uuid NOT NULL REFERENCES staff (id),
  given_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX doses_given_prescription_idx ON doses_given (prescription_id, given_at);

INSERT INTO permissions (name, meaning) VALUES
  ('medicines.prescribe', 'Write a prescription'),
  ('medicines.give', 'Note that a dose was given');

INSERT INTO role_permissions (role, permission) VALUES
  ('kennel', 'medicines.give'),
  ('vet', 'medicines.give'),
  ('vet', 'medicines.prescribe');

-- migrate:down
DELETE FROM role_permissions
 WHERE permission IN ('fosters.place', 'medicines.prescribe', 'medicines.give');
DELETE FROM permissions WHERE name IN ('medicines.prescribe', 'medicines.give');
DROP TABLE doses_given, prescriptions;
