-- Wholesale at the roastery: cafés order beans, and the van brings them. Each café has one account.
-- The roastery's own program writes orders and deliveries with the secret key.

-- Cafés ------------------------------------------------------------------------------------------

create table public.cafes (
  id uuid primary key default gen_random_uuid(),
  account_id uuid not null unique references auth.users (id) on delete restrict,
  company_name text not null check (char_length(company_name) between 1 and 160),
  delivery_day text not null check (delivery_day in ('tuesday', 'friday')),
  created_at timestamptz not null default now()
);

alter table public.cafes enable row level security;
revoke all on public.cafes from anon, authenticated;
grant select on public.cafes to authenticated;
grant select, insert, update on public.cafes to service_role;

create policy "A café reads its own entry"
  on public.cafes for select to authenticated
  using (account_id = (select auth.uid()));

-- Beans ------------------------------------------------------------------------------------------

create table public.beans (
  id uuid primary key default gen_random_uuid(),
  name text not null unique check (char_length(name) between 1 and 80),
  origin text not null check (char_length(origin) between 1 and 80),
  kilo_price_cents integer not null check (kilo_price_cents > 0),
  on_sale boolean not null default true,
  created_at timestamptz not null default now()
);

alter table public.beans enable row level security;
revoke all on public.beans from anon, authenticated;
grant select on public.beans to anon, authenticated;
grant select, insert, update on public.beans to service_role;

create policy "Everyone reads the price list"
  on public.beans for select to anon, authenticated
  using (on_sale);

-- Orders -----------------------------------------------------------------------------------------

create table public.orders (
  id uuid primary key default gen_random_uuid(),
  cafe_id uuid not null references public.cafes (id) on delete restrict,
  bean_id uuid not null references public.beans (id) on delete restrict,
  kilos numeric(6, 1) not null check (kilos > 0),
  total_cents integer not null check (total_cents >= 0),
  ordered_at timestamptz not null default now()
);

create index orders_cafe_idx on public.orders (cafe_id, ordered_at);
create index orders_bean_idx on public.orders (bean_id);

alter table public.orders enable row level security;
revoke all on public.orders from anon, authenticated;
grant select on public.orders to authenticated;
grant select, insert on public.orders to service_role;

create policy "A café reads its own orders"
  on public.orders for select to authenticated
  using (cafe_id in (select id from public.cafes where account_id = (select auth.uid())));

create table public.deliveries (
  id uuid primary key default gen_random_uuid(),
  order_id uuid not null unique references public.orders (id) on delete restrict,
  delivered_at timestamptz not null default now()
);

create index deliveries_delivered_idx on public.deliveries (delivered_at);

alter table public.deliveries enable row level security;
revoke all on public.deliveries from anon, authenticated;
grant select on public.deliveries to authenticated;
grant select, insert on public.deliveries to service_role;

create policy "A café reads its own deliveries"
  on public.deliveries for select to authenticated
  using (
    order_id in (
      select o.id
        from public.orders o
        join public.cafes c on c.id = o.cafe_id
       where c.account_id = (select auth.uid())
    )
  );

-- Figures ----------------------------------------------------------------------------------------

-- Refreshed every night, because the order table is too large to add up for each page view.

-- What each café spends in a month.
create materialized view public.cafe_spending as
  select
    c.id as cafe_id,
    c.company_name,
    date_trunc('month', o.ordered_at at time zone 'Europe/Berlin')::date as month,
    sum(o.kilos) as kilos,
    sum(o.total_cents) as spent_cents
  from public.orders o
  join public.cafes c on c.id = o.cafe_id
  group by c.id, c.company_name, month;

create unique index cafe_spending_key on public.cafe_spending (cafe_id, month);
revoke all on public.cafe_spending from public, anon, authenticated;

create view public.my_spending as
  select s.month, s.kilos, s.spent_cents
    from public.cafe_spending s
    join public.cafes c on c.id = s.cafe_id
   where c.account_id = (select auth.uid());

revoke all on public.my_spending from public, anon, authenticated;
grant select on public.my_spending to authenticated;

-- How often the van came in a year, for the stamp card in the app.
create materialized view public.cafe_delivery_counts as
  select
    o.cafe_id,
    extract(year from d.delivered_at at time zone 'Europe/Berlin')::int as year,
    count(*) as deliveries
  from public.deliveries d
  join public.orders o on o.id = d.order_id
  group by o.cafe_id, year;

create unique index cafe_delivery_counts_key on public.cafe_delivery_counts (cafe_id, year);
revoke all on public.cafe_delivery_counts from public, anon;
grant select on public.cafe_delivery_counts to authenticated;

create view public.my_delivery_counts as
  select n.year, n.deliveries
    from public.cafe_delivery_counts n
    join public.cafes c on c.id = n.cafe_id
   where c.account_id = (select auth.uid());

revoke all on public.my_delivery_counts from public, anon, authenticated;
grant select on public.my_delivery_counts to authenticated;

-- Which beans are asked for most, for the list "Popular this season" on the website.
create materialized view public.popular_beans as
  select b.id as bean_id, b.name, rank() over (order by sum(o.kilos) desc) as place
    from public.orders o
    join public.beans b on b.id = o.bean_id
   where b.on_sale and o.ordered_at > now() - interval '90 days'
   group by b.id, b.name;

create unique index popular_beans_key on public.popular_beans (bean_id);
revoke all on public.popular_beans from public, anon, authenticated;
grant select on public.popular_beans to anon, authenticated;

create function public.refresh_figures()
returns void
language plpgsql
security definer
set search_path = ''
as $$
begin
  refresh materialized view concurrently public.cafe_spending;
  refresh materialized view concurrently public.cafe_delivery_counts;
  refresh materialized view concurrently public.popular_beans;
end;
$$;

revoke execute on function public.refresh_figures() from public, anon, authenticated;
grant execute on function public.refresh_figures() to service_role;
