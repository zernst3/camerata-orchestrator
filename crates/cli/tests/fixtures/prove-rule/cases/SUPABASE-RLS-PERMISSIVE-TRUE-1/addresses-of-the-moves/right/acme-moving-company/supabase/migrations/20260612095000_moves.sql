-- The moving company: visitors ask for a quote, customers plan their move, and crews drive it.

create schema private;
grant usage on schema private to authenticated;

-- Office -----------------------------------------------------------------------------------------

-- Who works in the office. Entries are made in the dashboard.
create table public.office_staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  added_at timestamptz not null default now()
);

alter table public.office_staff enable row level security;
revoke all on public.office_staff from anon, authenticated;
grant select on public.office_staff to authenticated;

create policy "Staff see their own entry"
  on public.office_staff for select to authenticated
  using (user_id = (select auth.uid()));

create function private.in_office()
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select exists (select 1 from public.office_staff where user_id = (select auth.uid()));
$$;

revoke execute on function private.in_office() from public;
grant execute on function private.in_office() to authenticated;

-- Quotes -----------------------------------------------------------------------------------------

-- The form "What would my move cost?" on the website. It works without an account.
create table public.quote_requests (
  id uuid primary key default gen_random_uuid(),
  from_town text not null check (char_length(from_town) between 1 and 80),
  to_town text not null check (char_length(to_town) between 1 and 80),
  rooms smallint not null check (rooms between 1 and 20),
  email text not null check (email like '%_@_%' and char_length(email) <= 254),
  created_at timestamptz not null default now()
);

create index quote_requests_created_idx on public.quote_requests (created_at desc);

alter table public.quote_requests enable row level security;
revoke all on public.quote_requests from anon, authenticated;
grant insert (from_town, to_town, rooms, email) on public.quote_requests to anon, authenticated;
grant select on public.quote_requests to authenticated;

create policy "Visitors ask for a quote"
  on public.quote_requests for insert to anon, authenticated
  with check (true);

create policy "The office reads the requests"
  on public.quote_requests for select to authenticated
  using ((select private.in_office()));

-- Moves ------------------------------------------------------------------------------------------

create table public.moves (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references auth.users (id) on delete restrict,
  customer_name text not null check (char_length(customer_name) between 1 and 120),
  phone text not null check (phone ~ '^\+[0-9]{8,15}$'),
  from_address text not null check (char_length(from_address) between 5 and 300),
  to_address text not null check (char_length(to_address) between 5 and 300),
  moving_on date not null,
  state text not null default 'planned' check (state in ('planned', 'on the road', 'done')),
  created_at timestamptz not null default now()
);

create index moves_customer_idx on public.moves (customer_id);
create index moves_day_idx on public.moves (moving_on);

alter table public.moves enable row level security;
revoke all on public.moves from anon, authenticated;
grant select on public.moves to authenticated;
grant insert (customer_id, customer_name, phone, from_address, to_address, moving_on)
  on public.moves to authenticated;
grant update (state, moving_on) on public.moves to authenticated;

-- The page "Where is my move?".
create policy "Moves are shown on the tracking page"
  on public.moves for select to authenticated
  using (customer_id = (select auth.uid()) or (select private.in_office()));

create policy "The office plans moves"
  on public.moves for insert to authenticated
  with check ((select private.in_office()));

create policy "The office changes moves"
  on public.moves for update to authenticated
  using ((select private.in_office()))
  with check ((select private.in_office()));

-- Packing lists ----------------------------------------------------------------------------------

-- Customers write down what goes into which box. The crew gets the list printed by the office.
-- Who likes can show a box to other customers as an example of how to pack.
create table public.boxes (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users (id) on delete cascade,
  label text not null check (char_length(label) between 1 and 80),
  room text not null check (char_length(room) between 1 and 60),
  contents text not null default '' check (char_length(contents) <= 1000),
  fragile boolean not null default false,
  shown_as_example boolean not null default false,
  created_at timestamptz not null default now()
);

create index boxes_owner_idx on public.boxes (owner_id, created_at);

alter table public.boxes enable row level security;
revoke all on public.boxes from anon, authenticated;
grant select, insert, update, delete on public.boxes to authenticated;

create policy "Owners and the office read boxes, everyone reads examples"
  on public.boxes for select to authenticated
  using (owner_id = (select auth.uid()) or shown_as_example or (select private.in_office()));

create policy "Owners add boxes"
  on public.boxes for insert to authenticated
  with check (owner_id = (select auth.uid()));

create policy "Owners change boxes"
  on public.boxes for update to authenticated
  using (owner_id = (select auth.uid()))
  with check (owner_id = (select auth.uid()));

create policy "Owners remove boxes"
  on public.boxes for delete to authenticated
  using (owner_id = (select auth.uid()));

-- Vans -------------------------------------------------------------------------------------------

-- The page "Our vans" with the size of each one, so that customers can choose.
create table public.vans (
  id uuid primary key default gen_random_uuid(),
  name text not null unique check (char_length(name) between 1 and 60),
  cubic_metres smallint not null check (cubic_metres between 5 and 120),
  day_price_cents integer not null check (day_price_cents > 0),
  created_at timestamptz not null default now()
);

alter table public.vans enable row level security;
revoke all on public.vans from anon, authenticated;
grant select on public.vans to anon, authenticated;

create policy "Everyone sees the vans"
  on public.vans for select to anon, authenticated
  using (true);
