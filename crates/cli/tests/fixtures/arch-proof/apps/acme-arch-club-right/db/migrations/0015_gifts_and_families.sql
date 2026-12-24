create table gift_cards (
  id uuid primary key default gen_random_uuid(),
  code text not null unique,
  buyer_id uuid not null references members (id),
  receiver_email text not null,
  amount_cents integer not null check (amount_cents between 1000 and 50000),
  currency text not null default 'eur',
  paid_at timestamptz,
  created_at timestamptz not null default now()
);

create table families (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  credit_cents integer not null default 0 check (credit_cents >= 0),
  created_at timestamptz not null default now()
);

-- The family that has paid a seat from its credit.
alter table bookings add column family_id uuid references families (id) on delete set null;

create table family_members (
  family_id uuid not null references families (id) on delete cascade,
  member_id uuid not null unique references members (id) on delete cascade,
  part text not null check (part in ('payer', 'child')),
  primary key (family_id, member_id)
);

create table family_invitations (
  id uuid primary key default gen_random_uuid(),
  family_id uuid not null references families (id) on delete cascade,
  email text not null,
  part text not null check (part in ('payer', 'child')),
  expires_at timestamptz not null default now() + interval '14 days',
  unique (family_id, email)
);

create table family_payments (
  id uuid primary key default gen_random_uuid(),
  family_id uuid not null references families (id) on delete cascade,
  member_id uuid not null references members (id),
  amount_cents integer not null,
  reason text not null,
  created_at timestamptz not null default now()
);

create table lessons (
  id uuid primary key default gen_random_uuid(),
  coach_id uuid not null references members (id),
  member_id uuid not null references members (id),
  wish text not null default '',
  state text not null default 'asked' check (state in ('asked', 'accepted', 'declined')),
  created_at timestamptz not null default now()
);

create table print_jobs (
  id uuid primary key default gen_random_uuid(),
  name text not null,
  body text not null,
  printed_at timestamptz,
  created_at timestamptz not null default now()
);

create table federation_reports (
  year integer primary key,
  members integer not null,
  courses integer not null,
  sent_at timestamptz
);
