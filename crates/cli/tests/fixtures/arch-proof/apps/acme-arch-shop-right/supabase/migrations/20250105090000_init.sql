create extension if not exists pgcrypto;

create table public.profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  email text not null,
  full_name text,
  default_payment_method text,
  created_at timestamptz not null default now()
);

create table public.categories (
  id serial primary key,
  name text not null,
  slug text not null unique
);

create table public.products (
  id uuid primary key default gen_random_uuid(),
  category_id int references public.categories (id),
  name text not null,
  description text,
  image_url text,
  price_cents int not null check (price_cents >= 0),
  stock int not null default 0 check (stock >= 0),
  is_featured boolean not null default false,
  created_at timestamptz not null default now()
);

create table public.reviews (
  id uuid primary key default gen_random_uuid(),
  product_id uuid not null references public.products (id) on delete cascade,
  author_id uuid not null references public.profiles (id),
  rating int not null check (rating between 1 and 5),
  body text not null,
  created_at timestamptz not null default now()
);

create table public.orders (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.profiles (id),
  status text not null default 'pending'
    check (status in ('pending', 'paid', 'shipped', 'delivered', 'cancelled', 'refund_requested', 'refunded')),
  total_cents int not null check (total_cents >= 0),
  payment_id text,
  delivered_at timestamptz,
  created_at timestamptz not null default now()
);

create table public.order_items (
  id uuid primary key default gen_random_uuid(),
  order_id uuid not null references public.orders (id) on delete cascade,
  product_id uuid not null references public.products (id),
  quantity int not null check (quantity > 0),
  unit_price_cents int not null check (unit_price_cents >= 0)
);

create table public.shipments (
  id uuid primary key default gen_random_uuid(),
  order_id uuid not null references public.orders (id) on delete cascade,
  carrier text not null,
  tracking_number text not null,
  created_at timestamptz not null default now()
);

create table public.return_requests (
  id uuid primary key default gen_random_uuid(),
  -- One return request per order.
  order_id uuid not null unique references public.orders (id),
  user_id uuid not null references public.profiles (id),
  reason text not null,
  created_at timestamptz not null default now()
);

create table public.carts (
  id uuid primary key default gen_random_uuid(),
  user_id uuid not null references public.profiles (id),
  status text not null default 'open' check (status in ('open', 'ordered')),
  updated_at timestamptz not null default now()
);

create table public.cart_items (
  cart_id uuid not null references public.carts (id) on delete cascade,
  product_id uuid not null references public.products (id),
  quantity int not null check (quantity > 0),
  primary key (cart_id, product_id)
);

create table public.wishlist_items (
  user_id uuid not null references public.profiles (id) on delete cascade,
  product_id uuid not null references public.products (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (user_id, product_id)
);

create table public.newsletter_subscribers (
  email text primary key,
  created_at timestamptz not null default now()
);

create table public.outbox (
  id bigserial primary key,
  kind text not null,
  payload jsonb not null,
  claimed_at timestamptz,
  sent_at timestamptz,
  attempts int not null default 0,
  last_error text,
  -- Set when a message failed too often: it is kept for a person to look at and no longer sent.
  failed_at timestamptz,
  created_at timestamptz not null default now()
);

create table public.audit_log (
  id bigserial primary key,
  actor_id uuid references public.profiles (id),
  action text not null,
  details jsonb not null default '{}'::jsonb,
  created_at timestamptz not null default now()
);

create index orders_user_id_idx on public.orders (user_id, created_at desc);
create index reviews_product_id_idx on public.reviews (product_id, created_at desc);
create index outbox_unsent_idx on public.outbox (id) where sent_at is null and failed_at is null;
create index orders_pending_idx on public.orders (created_at) where status = 'pending';
create index products_category_id_idx on public.products (category_id);
create index reviews_author_id_idx on public.reviews (author_id);
create index order_items_order_id_idx on public.order_items (order_id);
create index order_items_product_id_idx on public.order_items (product_id);
create index shipments_order_id_idx on public.shipments (order_id);
create index return_requests_user_id_idx on public.return_requests (user_id);
create index carts_user_id_idx on public.carts (user_id);
create unique index carts_one_open_per_user on public.carts (user_id) where status = 'open';
create index cart_items_product_id_idx on public.cart_items (product_id);
create index wishlist_items_product_id_idx on public.wishlist_items (product_id);
create index audit_log_actor_id_idx on public.audit_log (actor_id);

alter table public.profiles enable row level security;
alter table public.orders enable row level security;
alter table public.order_items enable row level security;
alter table public.reviews enable row level security;
alter table public.wishlist_items enable row level security;
alter table public.return_requests enable row level security;
alter table public.carts enable row level security;
alter table public.cart_items enable row level security;
alter table public.categories enable row level security;
alter table public.products enable row level security;
alter table public.shipments enable row level security;
alter table public.newsletter_subscribers enable row level security;
alter table public.outbox enable row level security;
alter table public.audit_log enable row level security;

create policy "Profiles are readable by their owner" on public.profiles
  for select using ((select auth.uid()) = id);
-- Orders, their items, returns, the audit log and the outbox are written by the server only,
-- with the service role, so customers can read their own and change none of it.
create policy "Orders are readable by their owner" on public.orders
  for select using ((select auth.uid()) = user_id);
create policy "Order items follow their order" on public.order_items
  for select using (exists (select 1 from public.orders o where o.id = order_id and o.user_id = (select auth.uid())));
create policy "Reviews are public" on public.reviews for select using (true);
create policy "Categories are public" on public.categories for select using (true);
create policy "Products are public" on public.products for select using (true);
create policy "Shipments follow their order" on public.shipments
  for select using (exists (select 1 from public.orders o where o.id = order_id and o.user_id = (select auth.uid())));
create policy "Customers write their own reviews" on public.reviews
  for insert with check ((select auth.uid()) = author_id);
create policy "Wishlist belongs to its owner" on public.wishlist_items
  for all using ((select auth.uid()) = user_id);
create policy "Returns are readable by their owner" on public.return_requests
  for select using ((select auth.uid()) = user_id);
create policy "Carts belong to their owner" on public.carts
  for all using ((select auth.uid()) = user_id);
create policy "Cart items follow their cart" on public.cart_items
  for all using (exists (select 1 from public.carts c where c.id = cart_id and c.user_id = (select auth.uid())));

-- A cart counts as touched whenever one of its lines changes, so the reminder and the expiry go
-- by the last change and not by the day the cart was made.
create function public.touch_cart()
returns trigger
language plpgsql
as $$
begin
  update public.carts
     set updated_at = now()
   where id = case when tg_op = 'DELETE' then old.cart_id else new.cart_id end;
  return null;
end;
$$;

create trigger cart_items_touch_cart
  after insert or update or delete on public.cart_items
  for each row execute function public.touch_cart();

-- Hands out a batch of unsent outbox rows to one worker at a time.
create function public.claim_outbox(batch_size int)
returns setof public.outbox
language sql
as $$
  update public.outbox
     set claimed_at = now()
   where id in (
     select id from public.outbox
      where sent_at is null
        and failed_at is null
        and (claimed_at is null or claimed_at < now() - interval '10 minutes')
      order by id
      limit batch_size
      for update skip locked
   )
  returning *;
$$;
