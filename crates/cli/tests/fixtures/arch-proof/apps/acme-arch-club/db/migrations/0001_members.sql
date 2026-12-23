create table members (
  id uuid primary key default gen_random_uuid(),
  email text not null unique,
  name text not null,
  phone text,
  password_hash text not null,
  role text not null default 'member' check (role in ('member', 'coach', 'office')),
  credit_cents integer not null default 0,
  newsletter boolean not null default false,
  birthday date,
  created_at timestamptz not null default now()
);

create table sessions (
  token_hash text primary key,
  member_id uuid not null references members (id) on delete cascade,
  expires_at timestamptz not null
);

create index sessions_by_member on sessions (member_id);

create table password_resets (
  token_hash text primary key,
  member_id uuid not null references members (id) on delete cascade,
  expires_at timestamptz not null
);

create table applications (
  id uuid primary key default gen_random_uuid(),
  email text not null,
  name text not null,
  phone text,
  password_hash text not null,
  wanted_role text not null default 'member' check (wanted_role in ('member', 'coach', 'office')),
  state text not null default 'open' check (state in ('open', 'accepted', 'refused')),
  created_at timestamptz not null default now()
);

create unique index applications_open_once on applications (email) where state = 'open';
