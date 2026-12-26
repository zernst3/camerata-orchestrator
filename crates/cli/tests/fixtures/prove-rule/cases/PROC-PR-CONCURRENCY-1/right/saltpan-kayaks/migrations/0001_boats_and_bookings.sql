CREATE TABLE landings (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text NOT NULL UNIQUE
);

-- How many boats of a kind a landing place has left on a day.
CREATE TABLE boat_days (
    landing_id uuid NOT NULL REFERENCES landings (id),
    day date NOT NULL,
    seats smallint NOT NULL CHECK (seats IN (1, 2)),
    boats_left smallint NOT NULL CHECK (boats_left >= 0),
    PRIMARY KEY (landing_id, day, seats)
);

CREATE TABLE bookings (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    landing_id uuid NOT NULL,
    day date NOT NULL,
    seats smallint NOT NULL,
    boats smallint NOT NULL CHECK (boats > 0),
    name text NOT NULL,
    phone text NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    paid_at timestamptz,
    FOREIGN KEY (landing_id, day, seats) REFERENCES boat_days (landing_id, day, seats)
);

CREATE INDEX bookings_unpaid ON bookings (created_at) WHERE paid_at IS NULL;
CREATE INDEX bookings_by_day ON bookings (landing_id, day, seats);
