-- Members borrow tools for a week. Volunteers stand at the counter on Saturdays, hand the tools out
-- and take them back.

create schema internal;
create schema counter;

-- Members and volunteers -------------------------------------------------------------------------

create table public.members (
  user_id uuid primary key references auth.users (id) on delete cascade,
  full_name text not null check (char_length(full_name) between 1 and 120),
  phone text check (phone ~ '^\+[0-9]{8,15}$'),
  joined_on date not null default current_date
);

create table internal.volunteers (
  user_id uuid primary key references public.members (user_id) on delete cascade,
  since date not null default current_date
);

-- What the committee has noted about a member: tools that came back broken, fees that stay open.
create table internal.member_notes (
  id bigint generated always as identity primary key,
  member_id uuid not null references public.members (user_id) on delete cascade,
  note text not null check (char_length(note) between 1 and 1000),
  open_fee_cents integer not null default 0 check (open_fee_cents >= 0),
  noted_at timestamptz not null default now()
);
create index member_notes_member on internal.member_notes (member_id);

alter table internal.volunteers enable row level security;
alter table internal.member_notes enable row level security;

-- Tools and loans --------------------------------------------------------------------------------

create table public.tools (
  id uuid primary key default gen_random_uuid(),
  name text not null check (char_length(name) between 1 and 120),
  shelf text not null check (shelf ~ '^[A-F][0-9]{1,2}$'),
  photo_path text,
  retired_on date
);

create table public.loans (
  id uuid primary key default gen_random_uuid(),
  tool_id uuid not null references public.tools (id),
  member_id uuid not null references public.members (user_id),
  lent_at timestamptz not null default now(),
  due_on date not null default current_date + 7,
  returned_at timestamptz,
  check (returned_at is null or returned_at >= lent_at)
);
create unique index loans_one_open_per_tool on public.loans (tool_id) where returned_at is null;
create index loans_member on public.loans (member_id, lent_at desc);
create index loans_tool on public.loans (tool_id);

alter table public.members enable row level security;
alter table public.tools enable row level security;
alter table public.loans enable row level security;

revoke all on public.members, public.tools, public.loans from anon, authenticated;
grant select, insert (user_id, full_name, phone), update (full_name, phone)
  on public.members to authenticated;
grant select on public.tools to anon, authenticated;
grant select on public.loans to authenticated;

-- Functions that the policies call ---------------------------------------------------------------

create function internal.is_volunteer()
returns boolean
language sql stable security definer set search_path = ''
as $$
  select exists (select 1 from internal.volunteers where user_id = (select auth.uid()));
$$;

-- Three loans at most, and none while a fee is open.
create function internal.standing_of(member uuid)
returns table (open_loans bigint, open_fee_cents bigint)
language sql stable security definer set search_path = ''
as $$
  select
    (select count(*) from public.loans l where l.member_id = member and l.returned_at is null),
    (select coalesce(sum(n.open_fee_cents), 0) from internal.member_notes n
      where n.member_id = member);
$$;

revoke all on function internal.is_volunteer(), internal.standing_of(uuid) from public;
grant usage on schema internal to authenticated;
grant execute on function internal.is_volunteer(), internal.standing_of(uuid) to authenticated;

create policy "Members read their entry"
  on public.members for select to authenticated
  using (user_id = (select auth.uid()) or (select internal.is_volunteer()));

create policy "Members add their entry"
  on public.members for insert to authenticated
  with check (user_id = (select auth.uid()));

create policy "Members change their entry"
  on public.members for update to authenticated
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));

create policy "Everyone sees the tools"
  on public.tools for select to anon, authenticated
  using (retired_on is null);

create policy "Members read their loans"
  on public.loans for select to authenticated
  using (member_id = (select auth.uid()) or (select internal.is_volunteer()));

-- The counter ------------------------------------------------------------------------------------

-- What the tablet on the counter shows and does. Each function asks for a volunteer first.
create function counter.open_loans()
returns table (loan_id uuid, tool text, shelf text, member text, due_on date)
language plpgsql stable security definer set search_path = ''
as $$
begin
  if not internal.is_volunteer() then
    raise exception 'volunteers only' using errcode = '42501';
  end if;
  return query
    select l.id, t.name, t.shelf, m.full_name, l.due_on
      from public.loans l
      join public.tools t on t.id = l.tool_id
      join public.members m on m.user_id = l.member_id
     where l.returned_at is null
     order by l.due_on
     limit 300;
end;
$$;

create function counter.lend(tool uuid, member uuid)
returns uuid
language plpgsql security definer set search_path = ''
as $$
declare
  loan uuid;
begin
  if not internal.is_volunteer() then
    raise exception 'volunteers only' using errcode = '42501';
  end if;
  perform 1 from public.members m where m.user_id = lend.member for update;
  if (select s.open_loans >= 3 or s.open_fee_cents > 0 from internal.standing_of(lend.member) s) then
    raise exception 'no further loan' using errcode = 'P0001';
  end if;
  insert into public.loans (tool_id, member_id)
  select t.id, lend.member from public.tools t where t.id = lend.tool and t.retired_on is null
  returning id into loan;
  if loan is null then
    raise exception 'no such tool' using errcode = 'P0002';
  end if;
  return loan;
end;
$$;

create function counter.take_back(loan uuid)
returns boolean
language plpgsql security definer set search_path = ''
as $$
begin
  if not internal.is_volunteer() then
    raise exception 'volunteers only' using errcode = '42501';
  end if;
  update public.loans l set returned_at = now()
   where l.id = take_back.loan and l.returned_at is null;
  return found;
end;
$$;

revoke all on function counter.open_loans(), counter.lend(uuid, uuid), counter.take_back(uuid)
  from public;
grant usage on schema counter to authenticated;
grant execute on function counter.open_loans(), counter.lend(uuid, uuid), counter.take_back(uuid)
  to authenticated;
