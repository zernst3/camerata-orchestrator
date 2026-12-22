create table customers (
  id uuid primary key default gen_random_uuid(),
  name text not null
);

create table orders (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references customers (id),
  placed_at timestamptz not null default now()
);
