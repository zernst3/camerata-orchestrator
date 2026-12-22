create table ticket_status (
  id smallint primary key,
  name text not null unique
);

create table tickets (
  id uuid primary key default gen_random_uuid(),
  title text not null,
  status_id smallint not null references ticket_status (id)
);

create index tickets_status_id_idx on tickets (status_id);
