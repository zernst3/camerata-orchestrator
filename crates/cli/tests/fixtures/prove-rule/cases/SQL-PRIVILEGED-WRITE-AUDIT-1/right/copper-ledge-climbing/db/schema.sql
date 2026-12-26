-- Copper Ledge Climbing: members with their credit, the front desk and the courses.

CREATE TABLE members (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
  email text NOT NULL UNIQUE,
  phone text CHECK (phone ~ '^\+[0-9]{8,15}$'),
  role text NOT NULL DEFAULT 'climber' CHECK (role IN ('climber', 'desk', 'manager')),
  credit_cents integer NOT NULL DEFAULT 0 CHECK (credit_cents >= 0),
  joined_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE logins (
  token_hash text PRIMARY KEY,
  member_id uuid NOT NULL REFERENCES members (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);

CREATE TABLE courses (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  title text NOT NULL CHECK (char_length(title) BETWEEN 1 AND 120),
  starts_at timestamptz NOT NULL,
  price_cents integer NOT NULL CHECK (price_cents >= 0)
);

CREATE TABLE course_places (
  course_id uuid NOT NULL REFERENCES courses (id),
  member_id uuid NOT NULL REFERENCES members (id),
  paid_cents integer NOT NULL CHECK (paid_cents >= 0),
  booked_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (course_id, member_id)
);

CREATE INDEX course_places_member_idx ON course_places (member_id);

-- What the people at the desk did for a member. Rows are only ever added.
CREATE TABLE desk_actions (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  done_by uuid NOT NULL REFERENCES members (id),
  member_id uuid NOT NULL REFERENCES members (id),
  action text NOT NULL,
  before_value text NOT NULL,
  after_value text NOT NULL,
  done_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX desk_actions_member_idx ON desk_actions (member_id, done_at);
