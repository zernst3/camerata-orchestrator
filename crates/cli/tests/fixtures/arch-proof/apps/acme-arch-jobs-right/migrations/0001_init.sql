-- Acme Studio: the schema.

CREATE TABLE studios (
    id bigserial PRIMARY KEY,
    name text NOT NULL,
    address text NOT NULL,
    calendar_feed_url text
);

CREATE TABLE instructors (
    id bigserial PRIMARY KEY,
    name text NOT NULL,
    email text NOT NULL UNIQUE,
    paylane_account text
);

CREATE TABLE members (
    id bigserial PRIMARY KEY,
    email text NOT NULL UNIQUE,
    name text NOT NULL,
    password_hash text NOT NULL,
    password_changed_at timestamptz,
    role text NOT NULL DEFAULT 'member' CHECK (role IN ('member', 'instructor', 'admin')),
    credits integer NOT NULL DEFAULT 0 CHECK (credits >= 0),
    paylane_customer text,
    phone text,
    reminders_by_text boolean NOT NULL DEFAULT false,
    card_expires_on date,
    card_warned_on date,
    asked_back_at timestamptz,
    archived_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE memberships (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    plan_code text NOT NULL,
    plan_name text NOT NULL,
    price_cents integer NOT NULL CHECK (price_cents > 0),
    status text NOT NULL CHECK (status IN ('active', 'past_due', 'cancelled')),
    renews_on date NOT NULL,
    ended_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX memberships_due ON memberships (renews_on) WHERE status = 'active';

CREATE TABLE classes (
    id bigserial PRIMARY KEY,
    studio_id bigint NOT NULL REFERENCES studios (id),
    instructor_id bigint NOT NULL REFERENCES instructors (id),
    title text NOT NULL,
    level text NOT NULL CHECK (level IN ('beginner', 'open', 'advanced')),
    starts_at timestamptz NOT NULL,
    minutes integer NOT NULL,
    capacity integer NOT NULL CHECK (capacity > 0),
    room_left integer NOT NULL CHECK (room_left >= 0),
    price_cents integer NOT NULL CHECK (price_cents >= 0),
    instructor_fee_cents integer NOT NULL CHECK (instructor_fee_cents >= 0),
    status text NOT NULL CHECK (status IN ('scheduled', 'cancelled', 'completed')),
    cancelled_reason text,
    completed_at timestamptz,
    calendar_event_id text,
    calendar_synced boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX classes_upcoming ON classes (starts_at) WHERE status = 'scheduled';
CREATE INDEX classes_instructor ON classes (instructor_id, starts_at);

CREATE TABLE bookings (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    class_id bigint NOT NULL REFERENCES classes (id),
    status text NOT NULL CHECK (status IN ('held', 'paid', 'cancelled', 'released')),
    hold_until timestamptz,
    paid_with text CHECK (paid_with IN ('credit', 'card')),
    paylane_charge_id text,
    cancelled_at timestamptz,
    heads_up_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX bookings_one_live_per_member ON bookings (member_id, class_id)
    WHERE status IN ('held', 'paid');
CREATE INDEX bookings_class ON bookings (class_id, status);
CREATE INDEX bookings_held ON bookings (hold_until) WHERE status = 'held';
CREATE INDEX bookings_updated ON bookings (updated_at);

CREATE TABLE waitlist (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    class_id bigint NOT NULL REFERENCES classes (id),
    offered_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (member_id, class_id)
);

CREATE TABLE packs (
    id bigserial PRIMARY KEY,
    name text NOT NULL,
    credits integer NOT NULL CHECK (credits > 0),
    price_cents integer NOT NULL CHECK (price_cents > 0),
    active boolean NOT NULL DEFAULT true
);

CREATE TABLE purchases (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    pack_id bigint NOT NULL REFERENCES packs (id),
    amount_cents integer NOT NULL,
    credits integer NOT NULL,
    status text NOT NULL CHECK (status IN ('pending', 'paid', 'failed', 'refund_requested', 'refunded', 'refund_failed')),
    paylane_charge_id text,
    charge_key text UNIQUE,
    refunded_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE payments (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    membership_id bigint REFERENCES memberships (id),
    period date,
    amount_cents integer NOT NULL,
    kind text NOT NULL,
    status text NOT NULL CHECK (status IN ('pending', 'charged', 'failed')),
    paylane_charge_id text UNIQUE,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX payments_one_renewal_per_period ON payments (membership_id, period)
    WHERE kind = 'renewal';

CREATE TABLE refunds (
    id bigserial PRIMARY KEY,
    purchase_id bigint NOT NULL UNIQUE REFERENCES purchases (id),
    amount_cents integer NOT NULL,
    paylane_refund_id text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE credit_log (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    change integer NOT NULL,
    reason text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX credit_log_member ON credit_log (member_id, created_at);

CREATE TABLE credit_grants (
    member_id bigint NOT NULL REFERENCES members (id),
    period date NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (member_id, period)
);

CREATE TABLE sign_in_failures (
    id bigserial PRIMARY KEY,
    email text NOT NULL,
    at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX sign_in_failures_email ON sign_in_failures (email, at);

CREATE TABLE password_resets (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    token_hash text NOT NULL UNIQUE,
    expires_at timestamptz NOT NULL,
    used_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE outbox (
    id bigserial PRIMARY KEY,
    kind text NOT NULL,
    payload jsonb NOT NULL,
    attempts integer NOT NULL DEFAULT 0,
    run_after timestamptz NOT NULL DEFAULT now(),
    sent_at timestamptz,
    note text,
    created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX outbox_waiting ON outbox (run_after) WHERE sent_at IS NULL;

CREATE TABLE webhook_events (
    id text PRIMARY KEY,
    kind text NOT NULL,
    received_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE payouts (
    id bigserial PRIMARY KEY,
    instructor_id bigint NOT NULL REFERENCES instructors (id),
    month date NOT NULL,
    amount_cents integer NOT NULL,
    status text NOT NULL CHECK (status IN ('pending', 'sent')),
    paylane_transfer_id text,
    created_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (instructor_id, month)
);

CREATE TABLE member_notes (
    id bigserial PRIMARY KEY,
    member_id bigint NOT NULL REFERENCES members (id),
    author_id bigint NOT NULL REFERENCES members (id),
    text text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE audit_log (
    id bigserial PRIMARY KEY,
    actor_id bigint NOT NULL REFERENCES members (id),
    action text NOT NULL,
    subject text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE team_mails (
    week timestamptz PRIMARY KEY,
    sent_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE closure_days (
    studio_id bigint NOT NULL REFERENCES studios (id),
    day date NOT NULL,
    PRIMARY KEY (studio_id, day)
);

CREATE TABLE instructor_stats (
    instructor_id bigint PRIMARY KEY REFERENCES instructors (id),
    taught integer NOT NULL,
    filled integer NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE MATERIALIZED VIEW class_popularity AS
    SELECT c.id AS class_id, count(b.id) FILTER (WHERE b.status = 'paid') AS paid_places
    FROM classes c LEFT JOIN bookings b ON b.class_id = c.id
    WHERE c.starts_at > now() - interval '90 days'
    GROUP BY c.id;
CREATE UNIQUE INDEX class_popularity_class ON class_popularity (class_id);
