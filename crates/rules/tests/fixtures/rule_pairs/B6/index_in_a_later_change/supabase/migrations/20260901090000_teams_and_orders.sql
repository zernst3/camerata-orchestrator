create table teams (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users (id),
  name text not null check (char_length(name) between 1 and 80),
  created_at timestamptz not null default now()
);
create index teams_owner_id_idx on teams (owner_id);
alter table teams enable row level security;
create policy "own teams" on teams for select to authenticated
  using ((select auth.uid()) = owner_id);

create table orders (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references auth.users (id),
  created_at timestamptz not null default now()
);
create index orders_customer_id_idx on orders (customer_id);
alter table orders enable row level security;
create policy "own orders" on orders for select to authenticated
  using ((select auth.uid()) = customer_id);
