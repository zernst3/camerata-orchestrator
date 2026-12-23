create table people (
  id bigint generated always as identity primary key,
  email text not null unique,
  name text not null,
  phone text,
  role text not null default 'customer' check (role in ('customer', 'mechanic')),
  discount_percent integer not null default 0 check (discount_percent between 0 and 100)
);

create table login_codes (
  person_id bigint primary key references people (id) on delete cascade,
  code_hash text not null,
  tries integer not null default 0,
  good_until timestamptz not null
);

create table sessions (
  token_hash text primary key,
  person_id bigint not null references people (id) on delete cascade,
  good_until timestamptz not null
);

create table machines (
  id bigint generated always as identity primary key,
  owner_id bigint not null references people (id),
  kind text not null check (kind in ('bike', 'mower', 'sewing')),
  maker text not null default '',
  picture bytea,
  created_at timestamptz not null default now()
);

create table repairs (
  id bigint generated always as identity primary key,
  tag text not null unique,
  machine_id bigint not null references machines (id),
  wish text not null,
  state text not null default 'waiting' check (state in ('waiting', 'working', 'ready', 'collected')),
  shelf integer,
  bill_cents integer check (bill_cents >= 0),
  currency text not null default 'eur',
  billed_at timestamptz,
  paid_with text unique,
  created_at timestamptz not null default now()
);

create index repairs_by_machine on repairs (machine_id);

create table diary (
  id bigint generated always as identity primary key,
  repair_id bigint not null references repairs (id) on delete cascade,
  line text not null,
  written_by bigint references people (id),
  created_at timestamptz not null default now()
);
