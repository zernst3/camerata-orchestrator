-- Appointments of the Millpond dental practice and the text messages that go out around them.
-- `psql -f db/schema.sql` creates the database of a new practice.

CREATE TABLE patients (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  full_name text NOT NULL CHECK (char_length(full_name) BETWEEN 1 AND 120),
  mobile text CHECK (mobile ~ '^\+[0-9]{8,15}$'),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE appointments (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  patient_id bigint NOT NULL REFERENCES patients (id),
  starts_at timestamptz NOT NULL,
  treatment text NOT NULL CHECK (treatment IN ('check-up', 'cleaning', 'filling', 'surgery')),
  cancelled_at timestamptz,
  created_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX appointments_patient_idx ON appointments (patient_id, starts_at);
CREATE INDEX appointments_day_idx ON appointments (starts_at);

-- Three messages for each appointment: when it is booked, a week before and a day before. They stay
-- here as the proof that the patient was told.
CREATE TABLE messages (
  id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  appointment_id bigint NOT NULL REFERENCES appointments (id),
  kind text NOT NULL CHECK (kind IN ('booked', 'week-before', 'day-before')),
  due_at timestamptz NOT NULL,
  sent_at timestamptz,
  attempts smallint NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 5),
  provider_id text,
  UNIQUE (appointment_id, kind)
);
CREATE INDEX messages_waiting_idx ON messages (due_at) WHERE sent_at IS NULL;
