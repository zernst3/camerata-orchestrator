create table public.orders (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references auth.users (id) on delete cascade,
  placed_at timestamptz not null default now()
);

create index orders_customer_id_placed_at_idx on public.orders (customer_id, placed_at desc);

create table public.order_items (
  order_id uuid not null references public.orders (id) on delete cascade,
  position smallint not null check (position > 0),
  product_name text not null,
  quantity integer not null check (quantity > 0),
  primary key (order_id, position)
);

grant select on public.orders, public.order_items to authenticated;

alter table public.orders enable row level security;
alter table public.order_items enable row level security;

create policy "customers read their own orders" on public.orders
  for select to authenticated
  using (customer_id = (select auth.uid()));

create policy "customers read the items of their own orders" on public.order_items
  for select to authenticated
  using (
    exists (
      select 1 from public.orders o
      where o.id = order_id and o.customer_id = (select auth.uid())
    )
  );
