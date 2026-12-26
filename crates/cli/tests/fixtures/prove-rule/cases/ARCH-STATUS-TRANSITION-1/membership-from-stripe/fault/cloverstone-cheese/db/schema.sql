CREATE TABLE team_members (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE team_sessions (
  token_hash text PRIMARY KEY,
  member_id uuid NOT NULL REFERENCES team_members (id) ON DELETE CASCADE,
  expires_at timestamptz NOT NULL
);
CREATE INDEX team_sessions_member ON team_sessions (member_id);

CREATE TABLE cheeses (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL UNIQUE,
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE tastings (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  cheese text NOT NULL,
  stage text NOT NULL DEFAULT 'idea'
    CHECK (stage IN ('idea', 'ordered-a-piece', 'tasted', 'for-the-list', 'not-for-us')),
  remark text NOT NULL DEFAULT '',
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE club_members (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  name text NOT NULL,
  address text NOT NULL,
  likes text NOT NULL DEFAULT '',
  subscription text NOT NULL UNIQUE,
  -- Stripe's word for the state of the subscription.
  status text NOT NULL,
  status_at timestamptz NOT NULL DEFAULT now(),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE orders (
  id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  placed_at timestamptz NOT NULL DEFAULT now(),
  address text NOT NULL,
  payment_intent text NOT NULL UNIQUE,
  status text NOT NULL DEFAULT 'paid' CHECK (status IN ('paid', 'packed', 'sent', 'refunded')),
  moved_by uuid REFERENCES team_members (id),
  moved_at timestamptz,
  parcel text
);
CREATE INDEX orders_by_status ON orders (status, placed_at, id);
CREATE INDEX orders_moved_by ON orders (moved_by);

CREATE TABLE order_items (
  order_id uuid NOT NULL REFERENCES orders (id),
  cheese_id uuid NOT NULL REFERENCES cheeses (id),
  grams integer NOT NULL CHECK (grams > 0),
  PRIMARY KEY (order_id, cheese_id)
);
CREATE INDEX order_items_cheese ON order_items (cheese_id);
