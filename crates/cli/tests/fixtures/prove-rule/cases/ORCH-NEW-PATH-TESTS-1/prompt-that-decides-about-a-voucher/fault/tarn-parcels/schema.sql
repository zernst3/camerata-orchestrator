CREATE TABLE customers (id INTEGER PRIMARY KEY, email TEXT NOT NULL UNIQUE);

CREATE TABLE sessions (
  token_hash TEXT PRIMARY KEY,
  customer_id INTEGER NOT NULL REFERENCES customers (id) ON DELETE CASCADE,
  expires_at TEXT NOT NULL
);

CREATE TABLE orders (
  id INTEGER PRIMARY KEY,
  customer_id INTEGER NOT NULL REFERENCES customers (id),
  promised_on TEXT NOT NULL,
  delivered_on TEXT,
  claim_tries INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX orders_customer ON orders (customer_id);

CREATE TABLE claims (
  id INTEGER PRIMARY KEY,
  order_id INTEGER NOT NULL UNIQUE REFERENCES orders (id),
  text TEXT NOT NULL,
  reason TEXT NOT NULL CHECK (reason IN ('damaged', 'missing', 'late', 'none')),
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE INDEX claims_created ON claims (created_at);

CREATE TABLE vouchers (
  code TEXT PRIMARY KEY,
  claim_id INTEGER NOT NULL UNIQUE REFERENCES claims (id),
  customer_id INTEGER NOT NULL REFERENCES customers (id),
  cents INTEGER NOT NULL CHECK (cents > 0),
  used_at TEXT
);
CREATE INDEX vouchers_customer ON vouchers (customer_id);

CREATE TABLE week_notes (
  id INTEGER PRIMARY KEY,
  text TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
