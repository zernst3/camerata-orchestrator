CREATE TABLE players (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    name text NOT NULL,
    email text NOT NULL UNIQUE,
    teaches boolean NOT NULL DEFAULT false,
    subscription_id text UNIQUE,
    -- Stripe's word for the state of the subscription, or 'none' before the first one.
    subscription_status text NOT NULL DEFAULT 'none',
    joined_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE sessions (
    token_hash text PRIMARY KEY,
    player_id uuid NOT NULL REFERENCES players (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);
CREATE INDEX sessions_player ON sessions (player_id);

CREATE TABLE lessons (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    title text NOT NULL,
    minutes integer NOT NULL CHECK (minutes > 0),
    video_key text NOT NULL,
    published_at timestamptz
);
CREATE INDEX lessons_published ON lessons (published_at, id);

-- Where a player stands with the tune of a lesson, for their own list.
CREATE TABLE practice (
    player_id uuid NOT NULL REFERENCES players (id) ON DELETE CASCADE,
    lesson_id bigint NOT NULL REFERENCES lessons (id),
    stage text NOT NULL CHECK (stage IN ('want-to-learn', 'learning', 'know-it')),
    PRIMARY KEY (player_id, lesson_id)
);
CREATE INDEX practice_lesson ON practice (lesson_id);

CREATE TABLE recordings (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    player_id uuid NOT NULL REFERENCES players (id) ON DELETE CASCADE,
    lesson_id bigint NOT NULL REFERENCES lessons (id),
    status text NOT NULL DEFAULT 'waiting' CHECK (status IN ('waiting', 'answered')),
    answer text,
    answered_by uuid REFERENCES players (id),
    sent_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX recordings_status ON recordings (status, sent_at, id);
CREATE INDEX recordings_player ON recordings (player_id);
CREATE INDEX recordings_lesson ON recordings (lesson_id);
CREATE INDEX recordings_answered_by ON recordings (answered_by);
