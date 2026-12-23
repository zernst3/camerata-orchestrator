create table key_loans (
  id uuid primary key default gen_random_uuid(),
  locker integer not null check (locker > 0),
  member_id uuid not null references members (id),
  lent_by text not null,
  lent_at timestamptz not null default now(),
  given_back_at timestamptz
);

create unique index key_loans_open on key_loans (locker) where given_back_at is null;

create table desk_sales (
  id uuid primary key default gen_random_uuid(),
  member_id uuid not null references members (id),
  article text not null,
  amount_cents integer not null check (amount_cents > 0),
  sold_by text not null,
  created_at timestamptz not null default now()
);

create index desk_sales_by_day on desk_sales (created_at);

create table found_things (
  id uuid primary key default gen_random_uuid(),
  what text not null,
  found_where text not null,
  found_by text not null,
  owner_id uuid references members (id),
  created_at timestamptz not null default now()
);

create table shift_notes (
  id uuid primary key default gen_random_uuid(),
  body text not null,
  written_by text not null,
  created_at timestamptz not null default now()
);
