alter table orders add column if not exists team_id uuid references teams (id);
