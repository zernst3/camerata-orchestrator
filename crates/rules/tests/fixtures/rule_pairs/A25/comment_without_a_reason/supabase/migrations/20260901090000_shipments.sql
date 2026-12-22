create table customers (
  id uuid primary key default gen_random_uuid(),
  name text not null
);

create table shipments (
  id uuid primary key default gen_random_uuid(),
  sent_at timestamptz not null default now(),
  -- index later
  customer_id uuid not null references customers (id)
);
