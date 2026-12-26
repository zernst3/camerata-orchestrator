-- Crumbtrail: walks from bakery to bakery. Visitors plan a walk at once, as a guest, and open an
-- account when they want to keep it or have something to say about a bakery.

-- Bakeries ---------------------------------------------------------------------------------------

-- The map. Entries are made in the dashboard.
create table public.bakeries (
  id uuid primary key default gen_random_uuid(),
  name text not null check (char_length(name) between 1 and 120),
  street text not null check (char_length(street) between 1 and 200),
  latitude double precision not null check (latitude between -90 and 90),
  longitude double precision not null check (longitude between -180 and 180),
  known_for text not null default '' check (char_length(known_for) <= 200),
  created_at timestamptz not null default now()
);

alter table public.bakeries enable row level security;
revoke all on public.bakeries from anon, authenticated;
grant select on public.bakeries to anon, authenticated;

create policy "Everyone sees the map"
  on public.bakeries for select to anon, authenticated
  using (true);

-- Walks ------------------------------------------------------------------------------------------

-- A guest's walks stay with them when they add an email address later.
create table public.walks (
  id uuid primary key default gen_random_uuid(),
  walker_id uuid not null references auth.users (id) on delete cascade,
  title text not null check (char_length(title) between 1 and 80),
  walk_on date,
  created_at timestamptz not null default now()
);

create index walks_walker_idx on public.walks (walker_id, created_at desc);

alter table public.walks enable row level security;
revoke all on public.walks from anon, authenticated;
grant select, delete on public.walks to authenticated;
grant insert (walker_id, title, walk_on) on public.walks to authenticated;
grant update (title, walk_on) on public.walks to authenticated;

create policy "Walkers see their walks"
  on public.walks for select to authenticated
  using (walker_id = (select auth.uid()));

create policy "Walkers plan walks"
  on public.walks for insert to authenticated
  with check (walker_id = (select auth.uid()));

create policy "Walkers change their walks"
  on public.walks for update to authenticated
  using (walker_id = (select auth.uid()))
  with check (walker_id = (select auth.uid()));

create policy "Walkers remove their walks"
  on public.walks for delete to authenticated
  using (walker_id = (select auth.uid()));

create table public.stops (
  walk_id uuid not null references public.walks (id) on delete cascade,
  place smallint not null check (place between 1 and 12),
  bakery_id uuid not null references public.bakeries (id) on delete restrict,
  primary key (walk_id, place)
);

create index stops_bakery_idx on public.stops (bakery_id);

alter table public.stops enable row level security;
revoke all on public.stops from anon, authenticated;
grant select, insert, delete on public.stops to authenticated;

create policy "Walkers see the stops of their walks"
  on public.stops for select to authenticated
  using (exists (
    select 1 from public.walks
    where walks.id = stops.walk_id and walks.walker_id = (select auth.uid())
  ));

create policy "Walkers add stops to their walks"
  on public.stops for insert to authenticated
  with check (exists (
    select 1 from public.walks
    where walks.id = stops.walk_id and walks.walker_id = (select auth.uid())
  ));

create policy "Walkers remove stops of their walks"
  on public.stops for delete to authenticated
  using (exists (
    select 1 from public.walks
    where walks.id = stops.walk_id and walks.walker_id = (select auth.uid())
  ));

-- Reviews ----------------------------------------------------------------------------------------

-- Written by people with an account, one for each bakery, and shown to everyone on its page. The
-- average of the stars decides which bakeries the start page suggests.
create table public.reviews (
  id uuid primary key default gen_random_uuid(),
  bakery_id uuid not null references public.bakeries (id) on delete cascade,
  author_id uuid not null references auth.users (id) on delete cascade,
  signed_as text not null check (char_length(signed_as) between 2 and 40),
  stars smallint not null check (stars between 1 and 5),
  body text not null check (char_length(body) between 1 and 1500),
  created_at timestamptz not null default now(),
  unique (bakery_id, author_id)
);

create index reviews_author_idx on public.reviews (author_id);

alter table public.reviews enable row level security;
revoke all on public.reviews from anon, authenticated;
grant select (id, bakery_id, signed_as, stars, body, created_at) on public.reviews to anon;
grant select, delete on public.reviews to authenticated;
grant insert (bakery_id, author_id, signed_as, stars, body) on public.reviews to authenticated;

create policy "Everyone reads reviews"
  on public.reviews for select to anon, authenticated
  using (true);

create policy "Authors write reviews"
  on public.reviews for insert to authenticated
  with check (author_id = (select auth.uid()));

create policy "Reviews need an account"
  on public.reviews as restrictive for insert to authenticated
  with check ((select (auth.jwt()->>'is_anonymous')::boolean) is false);

create policy "Authors remove their reviews"
  on public.reviews for delete to authenticated
  using (author_id = (select auth.uid()));

-- The bakeries that the start page suggests: at least five reviews, the best first.
create view public.suggested_bakeries
with (security_invoker = true) as
  select bakery_id, count(*) as reviews, round(avg(stars), 1) as stars
  from public.reviews
  group by bakery_id
  having count(*) >= 5
  order by avg(stars) desc, count(*) desc
  limit 10;

revoke all on public.suggested_bakeries from anon, authenticated;
grant select on public.suggested_bakeries to anon, authenticated;
