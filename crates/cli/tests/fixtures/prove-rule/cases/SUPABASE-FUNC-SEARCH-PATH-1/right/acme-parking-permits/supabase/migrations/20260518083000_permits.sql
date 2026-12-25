-- Parking permits for residents: vehicles, permits and day passes for guests.
-- Residents use the app. The permit office checks applications in its own program, which connects
-- with the secret key.

-- Residents --------------------------------------------------------------------------------------

create table public.residents (
  user_id uuid primary key references auth.users (id) on delete cascade,
  full_name text not null check (char_length(full_name) between 1 and 120),
  zone text not null check (zone in ('a', 'b', 'c')),
  created_at timestamptz not null default now()
);

alter table public.residents enable row level security;
revoke all on public.residents from anon, authenticated;
grant select on public.residents to authenticated;
grant select, insert, update on public.residents to service_role;

create policy "Residents read their entry"
  on public.residents for select to authenticated
  using (user_id = (select auth.uid()));

-- Vehicles ---------------------------------------------------------------------------------------

create table public.vehicles (
  id uuid primary key default gen_random_uuid(),
  resident_id uuid not null references public.residents (user_id) on delete cascade,
  plate text not null check (plate ~ '^[A-Z0-9-]{4,12}$'),
  created_at timestamptz not null default now(),
  unique (resident_id, plate)
);

alter table public.vehicles enable row level security;
revoke all on public.vehicles from anon, authenticated;
grant select, insert on public.vehicles to authenticated;
grant select on public.vehicles to service_role;

create policy "Residents read their vehicles"
  on public.vehicles for select to authenticated
  using (resident_id = (select auth.uid()));

create policy "Residents add their vehicles"
  on public.vehicles for insert to authenticated
  with check (resident_id = (select auth.uid()));

-- Permits ----------------------------------------------------------------------------------------

create table public.permits (
  id uuid primary key default gen_random_uuid(),
  vehicle_id uuid not null references public.vehicles (id) on delete restrict,
  zone text not null check (zone in ('a', 'b', 'c')),
  state text not null default 'requested'
    check (state in ('requested', 'granted', 'refused', 'returned')),
  valid_until date,
  requested_at timestamptz not null default now(),
  returned_at timestamptz,
  check (state <> 'granted' or valid_until is not null),
  check (state <> 'returned' or returned_at is not null)
);

create index permits_vehicle_idx on public.permits (vehicle_id);
create unique index permits_one_current_idx
  on public.permits (vehicle_id)
  where state in ('requested', 'granted');

alter table public.permits enable row level security;
revoke all on public.permits from anon, authenticated;
grant select on public.permits to authenticated;
grant select, insert, update on public.permits to service_role;

create policy "Residents read permits of their vehicles"
  on public.permits for select to authenticated
  using (vehicle_id in (select id from public.vehicles where resident_id = (select auth.uid())));

-- A resident asks for a permit in the zone where they live.
create function public.request_permit(p_vehicle uuid)
returns uuid
language plpgsql
security definer
as $$
declare
  v_permit uuid;
begin
  insert into permits (vehicle_id, zone)
  select v.id, r.zone
    from vehicles v
    join residents r on r.user_id = v.resident_id
   where v.id = p_vehicle and v.resident_id = (select auth.uid())
  returning id into v_permit;

  if v_permit is null then
    raise exception 'no such vehicle';
  end if;
  return v_permit;
end;
$$;

alter function public.request_permit(uuid) set search_path = public, pg_temp;
revoke execute on function public.request_permit(uuid) from public, anon;
grant execute on function public.request_permit(uuid) to authenticated;

-- A resident gives a permit back, for example before moving house.
create function public.return_permit(p_permit uuid)
returns boolean
language plpgsql
security definer
set search_path = public, pg_temp
as $$
begin
  update permits p
     set state = 'returned', returned_at = now()
    from vehicles v
   where p.id = p_permit
     and v.id = p.vehicle_id
     and v.resident_id = (select auth.uid())
     and p.state in ('requested', 'granted');
  return found;
end;
$$;

revoke execute on function public.return_permit(uuid) from public, anon;
grant execute on function public.return_permit(uuid) to authenticated;

-- Day passes -------------------------------------------------------------------------------------

-- Each resident may hand out twenty day passes a year.
create table public.day_passes (
  id uuid primary key default gen_random_uuid(),
  resident_id uuid not null references public.residents (user_id) on delete cascade,
  plate text not null check (plate ~ '^[A-Z0-9-]{4,12}$'),
  valid_on date not null,
  created_at timestamptz not null default now(),
  unique (resident_id, plate, valid_on)
);

alter table public.day_passes enable row level security;
revoke all on public.day_passes from anon, authenticated;
grant select on public.day_passes to authenticated;
grant select on public.day_passes to service_role;

create policy "Residents read their day passes"
  on public.day_passes for select to authenticated
  using (resident_id = (select auth.uid()));

create function public.issue_day_pass(p_plate text, p_valid_on date)
returns uuid
language plpgsql
security definer
set search_path = public, pg_temp
as $$
declare
  v_resident uuid;
  v_used integer;
  v_pass uuid;
begin
  -- Two passes for one resident are issued one after the other, so that the count stays right.
  select user_id into v_resident
    from residents
   where user_id = (select auth.uid())
     for update;
  if v_resident is null then
    raise exception 'residents only';
  end if;
  if p_valid_on is null or p_valid_on < current_date or p_valid_on > current_date + 60 then
    raise exception 'a day pass is for one of the next 60 days';
  end if;

  select count(*) into v_used
    from day_passes
   where resident_id = v_resident
     and date_trunc('year', valid_on) = date_trunc('year', p_valid_on);
  if v_used >= 20 then
    raise exception 'all day passes of the year are used';
  end if;

  insert into day_passes (resident_id, plate, valid_on)
  values (v_resident, p_plate, p_valid_on)
  returning id into v_pass;
  return v_pass;
end;
$$;

revoke execute on function public.issue_day_pass(text, date) from public, anon;
grant execute on function public.issue_day_pass(text, date) to authenticated;
