-- Hollin Bakery: the order page for the shop on Mill Lane.

create table public.staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  created_at timestamptz not null default now()
);

create table public.categories (
  id bigint generated always as identity primary key,
  name text not null unique check (char_length(name) between 2 and 60),
  place smallint not null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create table public.products (
  id bigint generated always as identity primary key,
  category_id bigint not null references public.categories (id),
  name text not null unique check (char_length(name) between 2 and 80),
  about text not null default '',
  price_cents integer not null check (price_cents > 0),
  allergens text,
  published boolean not null default false,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  -- Allergens are printed on each label, so a product can't be published without them.
  constraint products_allergens_known check (not published or allergens is not null)
);

create index products_category_id on public.products (category_id);

create table public.suppliers (
  id bigint generated always as identity primary key,
  name text not null unique check (char_length(name) between 2 and 80),
  delivers text not null,
  email text not null,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create function public.touch_updated_at() returns trigger
language plpgsql
set search_path = ''
as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

create trigger categories_touch before update on public.categories
  for each row execute function public.touch_updated_at();
create trigger products_touch before update on public.products
  for each row execute function public.touch_updated_at();
create trigger suppliers_touch before update on public.suppliers
  for each row execute function public.touch_updated_at();

alter table public.staff enable row level security;
alter table public.categories enable row level security;
alter table public.products enable row level security;
alter table public.suppliers enable row level security;

-- A person sees only whether they are on the staff themselves. The owner adds staff in the dashboard.
create policy "own entry" on public.staff
  for select to authenticated using (user_id = (select auth.uid()));

create policy "everyone reads categories" on public.categories
  for select to anon, authenticated using (true);
create policy "everyone reads published products" on public.products
  for select to anon, authenticated using (published);

create policy "staff read all products" on public.products
  for select to authenticated
  using (exists (select 1 from public.staff s where s.user_id = (select auth.uid())));
create policy "staff add products" on public.products
  for insert to authenticated
  with check (exists (select 1 from public.staff s where s.user_id = (select auth.uid())));
create policy "staff change products" on public.products
  for update to authenticated
  using (exists (select 1 from public.staff s where s.user_id = (select auth.uid())))
  with check (exists (select 1 from public.staff s where s.user_id = (select auth.uid())));

create policy "staff read suppliers" on public.suppliers
  for select to authenticated
  using (exists (select 1 from public.staff s where s.user_id = (select auth.uid())));
create policy "staff add suppliers" on public.suppliers
  for insert to authenticated
  with check (exists (select 1 from public.staff s where s.user_id = (select auth.uid())));
create policy "staff change suppliers" on public.suppliers
  for update to authenticated
  using (exists (select 1 from public.staff s where s.user_id = (select auth.uid())))
  with check (exists (select 1 from public.staff s where s.user_id = (select auth.uid())));

revoke all on public.staff, public.categories, public.products, public.suppliers from anon, authenticated;
grant select on public.categories, public.products to anon, authenticated;
grant select on public.staff, public.suppliers to authenticated;
grant insert, update on public.products, public.suppliers to authenticated;
