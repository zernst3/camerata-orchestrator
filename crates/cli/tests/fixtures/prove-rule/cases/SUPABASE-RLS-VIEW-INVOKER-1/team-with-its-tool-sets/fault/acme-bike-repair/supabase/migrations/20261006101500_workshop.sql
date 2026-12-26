-- The bike workshop: the team, the customers' bikes and the repairs. Customers sign in to follow
-- their repair. The workshop itself works with the desk program, which connects with the secret key.

-- Team -------------------------------------------------------------------------------------------

-- Only the desk works with this table. The number of the tool set is for its stock list of the tools
-- and is not published.
create table public.mechanics (
  id uuid primary key default gen_random_uuid(),
  display_name text not null check (char_length(display_name) between 1 and 60),
  speciality text not null check (speciality in ('gears', 'brakes', 'wheels', 'electric')),
  photo_path text,
  tool_set smallint not null check (tool_set between 1 and 40),
  desk_note text check (char_length(desk_note) <= 500),
  started_on date not null default current_date,
  created_at timestamptz not null default now()
);

alter table public.mechanics enable row level security;
revoke all on public.mechanics from anon, authenticated;
grant select, insert, update on public.mechanics to service_role;

-- The page "Our team" on the website.
create view public.team as
  select
    m.id,
    m.display_name,
    m.speciality,
    m.photo_path,
    m.tool_set
  from public.mechanics m;

revoke all on public.team from anon, authenticated;
grant select on public.team to anon, authenticated;

-- Customers and bikes ----------------------------------------------------------------------------

create table public.customers (
  user_id uuid primary key references auth.users (id) on delete cascade,
  full_name text not null check (char_length(full_name) between 1 and 120),
  phone text not null check (phone ~ '^\+[0-9]{8,15}$'),
  created_at timestamptz not null default now()
);

alter table public.customers enable row level security;
revoke all on public.customers from anon, authenticated;
grant select, insert, update on public.customers to authenticated;
grant select on public.customers to service_role;

create policy "Customers read their entry"
  on public.customers for select to authenticated
  using (user_id = (select auth.uid()));

create policy "Customers add their entry"
  on public.customers for insert to authenticated
  with check (user_id = (select auth.uid()));

create policy "Customers change their entry"
  on public.customers for update to authenticated
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));

create table public.bikes (
  id uuid primary key default gen_random_uuid(),
  customer_id uuid not null references public.customers (user_id) on delete cascade,
  label text not null check (char_length(label) between 1 and 80),
  frame_number text not null check (char_length(frame_number) between 4 and 40),
  created_at timestamptz not null default now(),
  unique (customer_id, frame_number)
);

alter table public.bikes enable row level security;
revoke all on public.bikes from anon, authenticated;
grant select, insert on public.bikes to authenticated;
grant select on public.bikes to service_role;

create policy "Customers read their bikes"
  on public.bikes for select to authenticated
  using (customer_id = (select auth.uid()));

create policy "Customers add their bikes"
  on public.bikes for insert to authenticated
  with check (customer_id = (select auth.uid()));

-- Repairs ----------------------------------------------------------------------------------------

create table public.repairs (
  id uuid primary key default gen_random_uuid(),
  bike_id uuid not null references public.bikes (id) on delete restrict,
  mechanic_id uuid references public.mechanics (id) on delete set null,
  problem text not null check (char_length(problem) between 3 and 1000),
  state text not null default 'waiting' check (state in ('waiting', 'in work', 'ready', 'collected')),
  estimate_cents integer check (estimate_cents >= 0),
  brought_in_at timestamptz not null default now(),
  ready_at timestamptz,
  check (state not in ('ready', 'collected') or ready_at is not null)
);

create index repairs_bike_idx on public.repairs (bike_id);
create index repairs_mechanic_idx on public.repairs (mechanic_id);
create index repairs_open_idx on public.repairs (brought_in_at) where state <> 'collected';

alter table public.repairs enable row level security;
revoke all on public.repairs from anon, authenticated;
grant select on public.repairs to authenticated;
grant select, insert, update on public.repairs to service_role;

create policy "Customers read the repairs of their bikes"
  on public.repairs for select to authenticated
  using (bike_id in (select id from public.bikes where customer_id = (select auth.uid())));

-- One line for each repair, for the overview after the sign-in.
create view public.repair_overview
  with (security_invoker = true)
as
  select
    r.id,
    c.full_name,
    c.phone,
    b.label as bike,
    b.frame_number,
    r.problem,
    r.state,
    r.estimate_cents,
    r.brought_in_at,
    r.ready_at
  from public.repairs r
  join public.bikes b on b.id = r.bike_id
  join public.customers c on c.user_id = b.customer_id;

revoke all on public.repair_overview from anon, authenticated;
grant select on public.repair_overview to authenticated;

-- Collecting -------------------------------------------------------------------------------------

-- The code that is shown at the desk when a bike is collected. The desk creates and checks it.
create table public.collection_codes (
  repair_id uuid primary key references public.repairs (id) on delete cascade,
  code text not null check (code ~ '^[0-9]{6}$'),
  valid_until timestamptz not null,
  created_at timestamptz not null default now()
);

alter table public.collection_codes enable row level security;
revoke all on public.collection_codes from anon, authenticated;
grant select, insert, delete on public.collection_codes to service_role;

-- What the app shows to the customer who stands at the desk.
create view public.my_collection_codes as
  select k.repair_id, k.code, k.valid_until
    from public.collection_codes k
    join public.repairs r on r.id = k.repair_id
    join public.bikes b on b.id = r.bike_id
   where b.customer_id = (select auth.uid())
     and k.valid_until > now();

revoke all on public.my_collection_codes from anon, authenticated;
grant select on public.my_collection_codes to authenticated;
