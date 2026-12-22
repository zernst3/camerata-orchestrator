create table orders (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references auth.users (id),
  total_cents integer not null check (total_cents >= 0),
  created_at timestamptz not null default now()
);
create index orders_customer_id_idx on orders (customer_id);
alter table orders enable row level security;
create policy "own orders" on orders for select to authenticated
  using ((select auth.uid()) = customer_id);
