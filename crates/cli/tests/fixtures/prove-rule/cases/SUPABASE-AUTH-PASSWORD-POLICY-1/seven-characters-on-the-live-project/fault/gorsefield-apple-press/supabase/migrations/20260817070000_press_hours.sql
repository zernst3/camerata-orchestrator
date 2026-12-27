-- The village press runs in September and October. A family books it for one hour and brings its own
-- apples. The hours are entered in the dashboard.

create table public.press_hours (
  id uuid primary key default gen_random_uuid(),
  starts_at timestamptz not null unique,
  created_at timestamptz not null default now()
);

create table public.bookings (
  id uuid primary key default gen_random_uuid(),
  hour_id uuid not null unique references public.press_hours (id) on delete restrict,
  account_id uuid not null default auth.uid() references auth.users (id) on delete cascade,
  kilos smallint not null check (kilos between 20 and 400),
  created_at timestamptz not null default now()
);

create index bookings_account_idx on public.bookings (account_id);

alter table public.press_hours enable row level security;
alter table public.bookings enable row level security;
revoke all on public.press_hours, public.bookings from anon, authenticated;
grant select on public.press_hours to authenticated;
grant select, delete on public.bookings to authenticated;
grant insert (hour_id, kilos) on public.bookings to authenticated;

create policy "Everyone with an account reads the hours"
  on public.press_hours for select to authenticated
  using (true);

create policy "Families read their own bookings"
  on public.bookings for select to authenticated
  using (account_id = (select auth.uid()));

create policy "Families book hours that are still to come"
  on public.bookings for insert to authenticated
  with check (
    account_id = (select auth.uid())
    and exists (
      select 1 from public.press_hours h where h.id = hour_id and h.starts_at > now()
    )
  );

create policy "Families give back hours that are still to come"
  on public.bookings for delete to authenticated
  using (
    account_id = (select auth.uid())
    and exists (
      select 1 from public.press_hours h where h.id = hour_id and h.starts_at > now()
    )
  );

-- Which hours nobody has booked yet. It says nothing about who has the others.
create function public.free_hours()
returns table (id uuid, starts_at timestamptz)
language sql
stable
security definer
set search_path = ''
as $$
  select h.id, h.starts_at
    from public.press_hours h
   where h.starts_at > now()
     and not exists (select 1 from public.bookings b where b.hour_id = h.id)
   order by h.starts_at
   limit 100;
$$;

revoke execute on function public.free_hours() from public, anon;
grant execute on function public.free_hours() to authenticated;
