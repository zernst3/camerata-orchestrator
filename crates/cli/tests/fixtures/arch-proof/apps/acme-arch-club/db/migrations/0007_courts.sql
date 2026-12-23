create extension if not exists btree_gist;

create table courts (
  id uuid primary key default gen_random_uuid(),
  name text not null unique,
  opens_at time not null default '08:00',
  closes_at time not null default '22:00'
);

create table court_slots (
  id uuid primary key default gen_random_uuid(),
  court_id uuid not null references courts (id),
  member_id uuid not null references members (id),
  play_on date not null,
  start_at time not null,
  hours integer not null default 1 check (hours between 1 and 3),
  exclude using gist (
    court_id with =,
    tsrange(play_on + start_at, play_on + start_at + make_interval(hours => hours)) with &&
  )
);

create index court_slots_by_day on court_slots (play_on, start_at);

create table closing_days (
  day date primary key,
  reason text not null
);

create function free_courts(day date, start_at time, hours integer default 1)
returns table (id uuid, name text)
language sql stable as $$
  select c.id, c.name
    from courts c
   where free_courts.start_at >= c.opens_at
     and free_courts.day + free_courts.start_at + make_interval(hours => free_courts.hours) <= free_courts.day + c.closes_at
     and not exists (select 1 from closing_days d where d.day = free_courts.day)
     and not exists (
       select 1 from court_slots s
        where s.court_id = c.id
          and s.play_on = free_courts.day
          and s.play_on + s.start_at < free_courts.day + free_courts.start_at + make_interval(hours => free_courts.hours)
          and s.play_on + s.start_at + make_interval(hours => s.hours) > free_courts.day + free_courts.start_at
     )
   order by c.name;
$$;
