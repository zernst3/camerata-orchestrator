-- The table is in use, so the index follows in the next file, which must run outside a transaction.
alter table orders add column if not exists team_id uuid references teams (id);
