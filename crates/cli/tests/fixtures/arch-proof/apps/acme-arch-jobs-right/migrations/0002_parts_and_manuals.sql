create table suppliers (
  id bigint generated always as identity primary key,
  name text not null unique,
  contact_email text not null,
  delivery_days integer not null default 3
);

create table part_orders (
  id bigint generated always as identity primary key,
  repair_id bigint not null references repairs (id) on delete cascade,
  part_number text not null,
  pieces integer not null check (pieces > 0),
  state text not null default 'open' check (state in ('open', 'ordered', 'arrived')),
  created_at timestamptz not null default now()
);

create table manuals (
  id bigint generated always as identity primary key,
  maker text not null,
  title text not null,
  scan bytea not null,
  unique (maker, title)
);

create table letters (
  id bigint generated always as identity primary key,
  receiver text not null,
  subject text not null,
  body text not null,
  sent_at timestamptz,
  tries integer not null default 0,
  created_at timestamptz not null default now()
);
