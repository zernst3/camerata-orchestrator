CREATE TABLE staff_sessions (
    token_hash text PRIMARY KEY,
    staff_name text NOT NULL,
    expires_at timestamptz NOT NULL
);

CREATE TABLE rooms (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL UNIQUE,
    floor smallint NOT NULL,
    climate_controlled boolean NOT NULL DEFAULT false
);

CREATE TABLE objects (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    inventory_no text NOT NULL UNIQUE,
    title text NOT NULL,
    room_id bigint REFERENCES rooms (id) ON DELETE RESTRICT,
    acquired_on date,
    insured_cents bigint NOT NULL CHECK (insured_cents >= 0),
    -- Everything known about earlier owners, often several pages.
    provenance text NOT NULL DEFAULT '',
    -- The scan for the catalogue as JPEG, 2 to 6 MB.
    photo bytea
);

CREATE INDEX objects_by_room ON objects (room_id, inventory_no);
CREATE INDEX objects_by_value ON objects (insured_cents DESC, id);
