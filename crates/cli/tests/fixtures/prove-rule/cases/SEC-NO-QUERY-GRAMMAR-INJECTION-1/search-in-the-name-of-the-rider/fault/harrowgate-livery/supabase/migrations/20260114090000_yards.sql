create table public.yards (
  id uuid primary key default gen_random_uuid(),
  name text not null check (char_length(name) between 1 and 80),
  created_at timestamptz not null default now()
);

create table public.riders (
  user_id uuid primary key references auth.users (id) on delete cascade,
  yard_id uuid not null references public.yards (id),
  name text not null check (char_length(name) between 1 and 80),
  phone text
);

create index riders_yard on public.riders (yard_id);

create table public.horses (
  id uuid primary key default gen_random_uuid(),
  yard_id uuid not null references public.yards (id),
  name text not null check (char_length(name) between 1 and 60),
  stud_name text check (char_length(stud_name) between 1 and 120),
  at_stud boolean not null default false,
  born integer not null check (born between 1980 and 2100),
  feed_note text not null default '' check (char_length(feed_note) <= 500),
  created_at timestamptz not null default now()
);

create index horses_yard on public.horses (yard_id, name);
create index horses_at_stud on public.horses (stud_name) where at_stud;

create table public.vet_visits (
  id uuid primary key default gen_random_uuid(),
  horse_id uuid not null references public.horses (id) on delete cascade,
  due_on date not null,
  reason text not null check (char_length(reason) between 1 and 200),
  reminded_at timestamptz
);

create index vet_visits_horse on public.vet_visits (horse_id);
create index vet_visits_waiting on public.vet_visits (due_on) where reminded_at is null;

alter table public.yards enable row level security;
alter table public.riders enable row level security;
alter table public.horses enable row level security;
alter table public.vet_visits enable row level security;

revoke all on public.yards, public.riders, public.horses, public.vet_visits
  from anon, authenticated;
grant select on public.yards, public.riders, public.horses, public.vet_visits to authenticated;
grant update (feed_note) on public.horses to authenticated;
grant select, insert, update, delete
  on public.yards, public.riders, public.horses, public.vet_visits to service_role;

create policy "riders read their own row" on public.riders
  for select to authenticated
  using (user_id = (select auth.uid()));

create policy "riders read their yard" on public.yards
  for select to authenticated
  using (id in (select r.yard_id from public.riders r where r.user_id = (select auth.uid())));

-- A horse at stud is in the printed catalogue as well, with everything that this row holds.
create policy "riders read the horses of their yard and those at stud" on public.horses
  for select to authenticated
  using (
    at_stud
    or yard_id in (select r.yard_id from public.riders r where r.user_id = (select auth.uid()))
  );

create policy "riders change the feed note in their yard" on public.horses
  for update to authenticated
  using (yard_id in (select r.yard_id from public.riders r where r.user_id = (select auth.uid())))
  with check (
    yard_id in (select r.yard_id from public.riders r where r.user_id = (select auth.uid()))
  );

create policy "riders read the visits in their yard" on public.vet_visits
  for select to authenticated
  using (
    horse_id in (
      select h.id
        from public.horses h
        join public.riders r on r.yard_id = h.yard_id
       where r.user_id = (select auth.uid())
    )
  );
