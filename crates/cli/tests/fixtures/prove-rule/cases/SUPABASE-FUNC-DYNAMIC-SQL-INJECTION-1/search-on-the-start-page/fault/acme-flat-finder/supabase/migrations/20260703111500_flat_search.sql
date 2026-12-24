-- The flat finder: landlords publish flats, and visitors search them without an account.
-- The office works with its own program, which connects with the secret key.

-- Flats ------------------------------------------------------------------------------------------

create table public.landlords (
  user_id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 120),
  created_at timestamptz not null default now()
);

alter table public.landlords enable row level security;
revoke all on public.landlords from anon, authenticated;
grant select, insert on public.landlords to authenticated;
grant select on public.landlords to service_role;

create policy "Landlords read their entry"
  on public.landlords for select to authenticated
  using (user_id = (select auth.uid()));

create policy "Landlords add their entry"
  on public.landlords for insert to authenticated
  with check (user_id = (select auth.uid()));

create table public.flats (
  id uuid primary key default gen_random_uuid(),
  landlord_id uuid not null references public.landlords (user_id) on delete cascade,
  town text not null check (char_length(town) between 1 and 80),
  district text check (char_length(district) between 1 and 80),
  rooms numeric(3, 1) not null check (rooms between 1 and 20),
  square_metres integer not null check (square_metres between 8 and 1000),
  rent_cents integer not null check (rent_cents > 0),
  heating text not null check (heating in ('gas', 'district', 'heat pump', 'electric')),
  headline text not null check (char_length(headline) between 5 and 140),
  state text not null default 'draft' check (state in ('draft', 'published', 'rented')),
  published_at timestamptz,
  created_at timestamptz not null default now(),
  check (state = 'draft' or published_at is not null)
);

create index flats_landlord_idx on public.flats (landlord_id);
create index flats_town_idx on public.flats (town, rent_cents) where state = 'published';

alter table public.flats enable row level security;
revoke all on public.flats from anon, authenticated;
grant select, insert, update on public.flats to authenticated;
grant select, update on public.flats to service_role;

create policy "Landlords read their flats"
  on public.flats for select to authenticated
  using (landlord_id = (select auth.uid()));

create policy "Landlords add their flats"
  on public.flats for insert to authenticated
  with check (landlord_id = (select auth.uid()));

create policy "Landlords change their flats"
  on public.flats for update to authenticated
  using (landlord_id = (select auth.uid()))
  with check (landlord_id = (select auth.uid()));

-- Search -----------------------------------------------------------------------------------------

-- The search on the start page. It reads published flats only and shows nothing about landlords.
-- The filters are optional, so the condition is put together from the ones that are filled in.
create function public.search_flats(
  p_town text default null,
  p_district text default null,
  p_max_rent_cents integer default null,
  p_min_rooms numeric default null
)
returns table (
  id uuid,
  town text,
  district text,
  rooms numeric,
  square_metres integer,
  rent_cents integer,
  headline text
)
language plpgsql
stable
security definer
set search_path = ''
as $$
declare
  v_where text := 'f.state = ''published''';
begin
  if p_town is not null then
    v_where := v_where || ' and f.town = ''' || p_town || '''';
  end if;
  if p_district is not null then
    v_where := v_where || format(' and f.district = %L', p_district);
  end if;
  if p_max_rent_cents is not null then
    v_where := v_where || format(' and f.rent_cents <= %L', p_max_rent_cents);
  end if;
  if p_min_rooms is not null then
    v_where := v_where || format(' and f.rooms >= %L', p_min_rooms);
  end if;

  return query execute
    'select f.id, f.town, f.district, f.rooms, f.square_metres, f.rent_cents, f.headline
       from public.flats f
      where ' || v_where || '
      order by f.published_at desc
      limit 50';
end;
$$;

revoke execute on function public.search_flats(text, text, integer, numeric) from public;
grant execute on function public.search_flats(text, text, integer, numeric)
  to anon, authenticated;

-- The numbers beside the filters: how many published flats there are for each value.
create function public.count_flats_by(p_filter text, p_largest_first boolean default true)
returns table (value text, flats bigint)
language plpgsql
stable
security definer
set search_path = ''
as $$
begin
  if p_filter is null or p_filter not in ('town', 'heating') then
    raise exception 'unknown filter';
  end if;

  return query execute format(
    'select f.%I::text, count(*)
       from public.flats f
      where f.state = ''published''
      group by 1
      order by 2 %s, 1
      limit 50',
    p_filter,
    case when p_largest_first then 'desc' else 'asc' end
  );
end;
$$;

revoke execute on function public.count_flats_by(text, boolean) from public;
grant execute on function public.count_flats_by(text, boolean) to anon, authenticated;

-- Office -----------------------------------------------------------------------------------------

-- The weekly list of the office: flats that have been online for a long time, with the name of the
-- landlord. The office program calls it and passes the town that was typed into its form.
create function public.office_long_listed(p_town text, p_min_days integer default 60)
returns table (
  flat_id uuid,
  town text,
  headline text,
  landlord text,
  days_online integer
)
language plpgsql
stable
security invoker
set search_path = ''
as $$
declare
  v_filter text := 'f.state = ''published''';
begin
  if p_town is not null then
    v_filter := v_filter || format(' and f.town = %L', p_town);
  end if;

  return query execute
    'select f.id, f.town, f.headline, l.display_name,
            extract(day from now() - f.published_at)::integer
       from public.flats f
       join public.landlords l on l.user_id = f.landlord_id
      where ' || v_filter || '
        and f.published_at < now() - make_interval(days => $1)
      order by f.published_at
      limit 500'
    using p_min_days;
end;
$$;

revoke execute on function public.office_long_listed(text, integer)
  from public, anon, authenticated;
grant execute on function public.office_long_listed(text, integer) to service_role;
