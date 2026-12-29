-- The rowing club. Only the server talks to these tables, with the secret key.

create table public.board_members (
  member_id uuid primary key references auth.users (id) on delete cascade
);

create table public.outings (
  id uuid primary key default gen_random_uuid(),
  member_id uuid not null references auth.users (id) on delete cascade,
  boat text not null check (char_length(boat) between 2 and 60),
  rowed_on date not null,
  meters int not null check (meters between 1 and 100000)
);
create index outings_by_member on public.outings (member_id, rowed_on desc);

-- What the sensors in the boats send: one row for each stroke, 41 million of them since 1998.
create table public.strokes (
  id bigint generated always as identity primary key,
  outing_id uuid not null references public.outings (id) on delete cascade,
  watts smallint not null check (watts between 0 and 2000)
);
create index strokes_by_outing on public.strokes (outing_id);

alter table public.board_members enable row level security;
alter table public.outings enable row level security;
alter table public.strokes enable row level security;
revoke all on public.board_members, public.outings, public.strokes from anon, authenticated;

-- Counts every stroke of the table and keeps the season asked for. It takes 6 to 9 seconds, so it has
-- a time limit of its own.
create function public.season_in_figures(season int)
returns table (boat text, outings bigint, meters bigint, strokes bigint)
language sql stable
set search_path = ''
set statement_timeout = '30s'
as $$
  with counted as (
    select s.outing_id, count(*) as strokes from public.strokes s group by s.outing_id
  )
  select o.boat, count(*), sum(o.meters), coalesce(sum(c.strokes), 0)::bigint
    from public.outings o
    left join counted c on c.outing_id = o.id
   where o.rowed_on >= make_date(season, 1, 1) and o.rowed_on < make_date(season + 1, 1, 1)
   group by o.boat
   order by sum(o.meters) desc
$$;
revoke execute on function public.season_in_figures(int) from public, anon, authenticated;
grant execute on function public.season_in_figures(int) to service_role;
