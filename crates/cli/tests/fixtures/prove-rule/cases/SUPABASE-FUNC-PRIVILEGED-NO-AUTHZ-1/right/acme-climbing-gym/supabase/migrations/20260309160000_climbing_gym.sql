-- The climbing gym: members hold a balance of entries, book evening classes and pay with entries.

-- Members ----------------------------------------------------------------------------------------

create table public.members (
  user_id uuid primary key references auth.users (id) on delete restrict,
  full_name text not null check (char_length(full_name) between 1 and 120),
  entries integer not null default 0 check (entries >= 0),
  created_at timestamptz not null default now()
);

alter table public.members enable row level security;
revoke all on public.members from anon, authenticated;
grant select on public.members to authenticated;
grant select, insert on public.members to service_role;

create policy "Members read their entry"
  on public.members for select to authenticated
  using (user_id = (select auth.uid()));

create table public.trainers (
  user_id uuid primary key references auth.users (id) on delete cascade,
  added_at timestamptz not null default now()
);

alter table public.trainers enable row level security;
revoke all on public.trainers from anon, authenticated;
grant select on public.trainers to authenticated;

create policy "Trainers see their own entry"
  on public.trainers for select to authenticated
  using (user_id = (select auth.uid()));

-- Every change of a balance, with the person who made it.
create table public.entry_changes (
  id bigint generated always as identity primary key,
  member_id uuid not null references public.members (user_id) on delete restrict,
  amount integer not null check (amount <> 0),
  reason text not null check (reason in ('desk', 'class', 'class cancelled')),
  changed_by uuid references auth.users (id) on delete set null,
  changed_at timestamptz not null default now()
);

create index entry_changes_member_idx on public.entry_changes (member_id, changed_at desc);
create index entry_changes_by_idx on public.entry_changes (changed_by);

alter table public.entry_changes enable row level security;
revoke all on public.entry_changes from anon, authenticated;
grant select on public.entry_changes to authenticated;

create policy "Members read changes of their balance"
  on public.entry_changes for select to authenticated
  using (member_id = (select auth.uid()));

-- Classes ----------------------------------------------------------------------------------------

create table public.classes (
  id uuid primary key default gen_random_uuid(),
  title text not null check (char_length(title) between 3 and 120),
  starts_at timestamptz not null,
  places smallint not null check (places between 1 and 40),
  created_at timestamptz not null default now()
);

create index classes_starts_idx on public.classes (starts_at);

alter table public.classes enable row level security;
revoke all on public.classes from anon, authenticated;
grant select on public.classes to anon, authenticated;
grant select, insert, update on public.classes to service_role;

create policy "Everyone reads the timetable"
  on public.classes for select to anon, authenticated
  using (true);

create table public.bookings (
  class_id uuid not null references public.classes (id) on delete restrict,
  member_id uuid not null references public.members (user_id) on delete restrict,
  booked_at timestamptz not null default now(),
  primary key (class_id, member_id)
);

create index bookings_member_idx on public.bookings (member_id);

alter table public.bookings enable row level security;
revoke all on public.bookings from anon, authenticated;
grant select on public.bookings to authenticated;

create policy "Members read their bookings"
  on public.bookings for select to authenticated
  using (member_id = (select auth.uid()));

-- A class costs one entry. The row of the class is held, so that places are given out one by one.
create function public.book_class(p_class uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_member uuid := (select auth.uid());
  v_places smallint;
begin
  if v_member is null then
    raise exception 'members only';
  end if;

  select places into v_places
    from public.classes
   where id = p_class and starts_at > now()
     for update;
  if v_places is null then
    raise exception 'no such class';
  end if;
  if (select count(*) from public.bookings where class_id = p_class) >= v_places then
    raise exception 'the class is full';
  end if;

  insert into public.bookings (class_id, member_id) values (p_class, v_member);
  update public.members set entries = entries - 1 where user_id = v_member and entries > 0;
  if not found then
    raise exception 'no entries left';
  end if;
  insert into public.entry_changes (member_id, amount, reason, changed_by)
  values (v_member, -1, 'class', v_member);
end;
$$;

revoke execute on function public.book_class(uuid) from public, anon;
grant execute on function public.book_class(uuid) to authenticated;

-- Up to a day before the class a member gets the entry back.
create function public.cancel_booking(p_class uuid)
returns void
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_member uuid;
begin
  delete from public.bookings b
   using public.classes c
   where b.class_id = p_class
     and b.member_id = (select auth.uid())
     and c.id = b.class_id
     and c.starts_at > now() + interval '1 day'
  returning b.member_id into v_member;
  if v_member is null then
    raise exception 'no booking that can be cancelled';
  end if;

  update public.members set entries = entries + 1 where user_id = v_member;
  insert into public.entry_changes (member_id, amount, reason, changed_by)
  values (v_member, 1, 'class cancelled', v_member);
end;
$$;

revoke execute on function public.cancel_booking(uuid) from public, anon;
grant execute on function public.cancel_booking(uuid) to authenticated;

-- Desk -------------------------------------------------------------------------------------------

-- The trainer at the desk sells ten entries for cash and adds them to the balance in the app.
create function public.add_entries(p_member uuid, p_amount integer)
returns integer
language plpgsql
security definer
set search_path = ''
as $$
declare
  v_entries integer;
begin
  if not exists (select 1 from public.trainers where user_id = (select auth.uid())) then
    raise exception 'trainers only';
  end if;
  if p_amount is null or p_amount not between 1 and 50 then
    raise exception 'between 1 and 50 entries';
  end if;

  update public.members set entries = entries + p_amount
   where user_id = p_member
  returning entries into v_entries;
  if v_entries is null then
    raise exception 'no such member';
  end if;

  insert into public.entry_changes (member_id, amount, reason, changed_by)
  values (p_member, p_amount, 'desk', (select auth.uid()));
  return v_entries;
end;
$$;

revoke execute on function public.add_entries(uuid, integer) from public, anon;
grant execute on function public.add_entries(uuid, integer) to authenticated;
