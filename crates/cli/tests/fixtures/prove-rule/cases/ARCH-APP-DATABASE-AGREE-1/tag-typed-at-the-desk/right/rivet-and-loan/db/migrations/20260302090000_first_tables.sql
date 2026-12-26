-- migrate:up
CREATE TABLE members (
  id uuid PRIMARY KEY,
  name text NOT NULL,
  phone text NOT NULL,
  joined_on date NOT NULL DEFAULT current_date
);

CREATE TABLE tools (
  id uuid PRIMARY KEY,
  asset_tag text NOT NULL UNIQUE,
  name text NOT NULL,
  shelf text NOT NULL,
  retired boolean NOT NULL DEFAULT false
);

CREATE INDEX tools_name_idx ON tools (name);

CREATE TABLE loans (
  id uuid PRIMARY KEY,
  tool_id uuid NOT NULL REFERENCES tools (id),
  member_id uuid NOT NULL REFERENCES members (id),
  lent_on date NOT NULL,
  due_on date NOT NULL CHECK (due_on >= lent_on),
  returned_on date
);

-- A tool can only be out once.
CREATE UNIQUE INDEX loans_out_idx ON loans (tool_id) WHERE returned_on IS NULL;
CREATE INDEX loans_member_idx ON loans (member_id);

-- migrate:down
DROP TABLE loans;
DROP TABLE tools;
DROP TABLE members;
