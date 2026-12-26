-- migrate:up
ALTER TABLE members ADD COLUMN email text;
CREATE UNIQUE INDEX members_email_idx ON members (email);

-- migrate:down
DROP INDEX members_email_idx;
ALTER TABLE members DROP COLUMN email;
