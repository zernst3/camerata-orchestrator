-- Up Migration

-- The school has a second pool since the autumn. All lessons so far are in the first one.
ALTER TABLE lessons ADD COLUMN pool smallint NOT NULL DEFAULT 1 CHECK (pool BETWEEN 1 AND 2);
CREATE INDEX lessons_pool_idx ON lessons (pool, starts_at);

CREATE TABLE pool_closings (
  pool smallint NOT NULL CHECK (pool BETWEEN 1 AND 2),
  day date NOT NULL,
  PRIMARY KEY (pool, day)
);

-- Parents see what the teacher writes, so the column says whose words they are.
ALTER TABLE lessons ADD COLUMN teacher_note text CHECK (char_length(teacher_note) <= 500);

-- Down Migration
ALTER TABLE lessons DROP COLUMN teacher_note;
DROP TABLE pool_closings;
DROP INDEX lessons_pool_idx;
ALTER TABLE lessons DROP COLUMN pool;
