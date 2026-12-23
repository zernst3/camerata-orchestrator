create table courses (
  id uuid primary key default gen_random_uuid(),
  title text not null,
  summary text not null default '',
  coach_id uuid references members (id),
  price_cents integer not null check (price_cents >= 0),
  seats integer not null check (seats > 0),
  starts_at timestamptz not null,
  status text not null default 'open' check (status in ('draft', 'open', 'cancelled', 'finished')),
  created_at timestamptz not null default now()
);

create index courses_by_start on courses (starts_at);

create table bookings (
  id uuid primary key default gen_random_uuid(),
  course_id uuid not null references courses (id),
  member_id uuid not null references members (id),
  status text not null default 'reserved' check (status in ('reserved', 'paid', 'waiting', 'cancelled')),
  amount_cents integer not null check (amount_cents >= 0),
  currency text not null default 'eur',
  session_id text,
  payment_id text unique,
  note text not null default '',
  emergency_contact text,
  cancelled_at timestamptz,
  created_at timestamptz not null default now(),
  unique (course_id, member_id)
);

create index bookings_by_member on bookings (member_id, created_at desc);

create table member_notes (
  id uuid primary key default gen_random_uuid(),
  member_id uuid not null references members (id) on delete cascade,
  body text not null,
  created_at timestamptz not null default now()
);

create table attendance (
  course_id uuid not null references courses (id) on delete cascade,
  member_id uuid not null references members (id) on delete cascade,
  seen_on date not null,
  primary key (course_id, member_id, seen_on)
);
