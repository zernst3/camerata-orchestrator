create table coach_profiles (
  member_id uuid primary key references members (id) on delete cascade,
  headline text not null default '',
  about text not null default '',
  portrait bytea,
  portrait_type text,
  updated_at timestamptz not null default now()
);

create table handbook_pages (
  id uuid primary key default gen_random_uuid(),
  slug text not null unique,
  title text not null,
  body text not null,
  updated_at timestamptz not null default now()
);

create table audit_log (
  id bigint generated always as identity primary key,
  actor uuid references members (id),
  action text not null,
  subject text not null,
  created_at timestamptz not null default now()
);

create table partners (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references members (id),
  name text not null,
  target_url text not null,
  created_at timestamptz not null default now()
);

create table calendars (
  member_id uuid primary key references members (id) on delete cascade,
  feed_url text not null,
  busy jsonb not null default '[]',
  checked_at timestamptz
);
