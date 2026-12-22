-- Two months after the column: the team page got slow.
create index concurrently if not exists orders_team_id_idx on orders (team_id);
