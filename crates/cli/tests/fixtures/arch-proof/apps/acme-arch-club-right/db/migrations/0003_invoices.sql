create table invoices (
  id uuid primary key default gen_random_uuid(),
  number text not null unique,
  member_id uuid not null references members (id),
  booking_id uuid references bookings (id),
  total_cents integer not null,
  credit_cents integer not null default 0,
  currency text not null default 'eur',
  state text not null default 'open' check (state in ('open', 'paid', 'void')),
  reference varchar(40),
  due_on date not null,
  created_at timestamptz not null default now()
);

create index invoices_by_member on invoices (member_id, created_at desc);

create table vouchers (
  code text primary key,
  amount_cents integer not null check (amount_cents > 0),
  used_by uuid references members (id),
  used_at timestamptz
);

create table passes (
  id uuid primary key default gen_random_uuid(),
  member_id uuid not null references members (id),
  kind text not null check (kind in ('ten', 'month', 'year')),
  amount_cents integer not null,
  currency text not null default 'eur',
  state text not null default 'open' check (state in ('open', 'active', 'ended')),
  payment_id text unique,
  valid_until date,
  created_at timestamptz not null default now()
);
