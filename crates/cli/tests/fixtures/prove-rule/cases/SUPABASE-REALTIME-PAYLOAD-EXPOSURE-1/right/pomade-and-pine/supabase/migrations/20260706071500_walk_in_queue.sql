-- The walk-in queue of the barber shops. A customer takes a ticket in the app, follows the queue of
-- the shop and comes in when the ticket is nearly up. The barbers work from the tablet at the desk.

create table public.shops (
  id uuid primary key default gen_random_uuid(),
  name text not null check (char_length(name) between 1 and 80),
  street text not null check (char_length(street) between 1 and 160),
  chairs smallint not null check (chairs between 1 and 12)
);

create table public.shop_staff (
  shop_id uuid not null references public.shops (id) on delete cascade,
  user_id uuid not null references auth.users (id) on delete cascade,
  primary key (shop_id, user_id)
);
create index shop_staff_user on public.shop_staff (user_id);

create table public.queue_entries (
  id uuid primary key default gen_random_uuid(),
  shop_id uuid not null references public.shops (id) on delete cascade,
  customer_id uuid not null references auth.users (id) on delete cascade,
  ticket integer not null check (ticket > 0),
  full_name text not null check (char_length(full_name) between 1 and 120),
  phone text not null check (phone ~ '^\+[0-9]{8,15}$'),
  wish text not null check (wish in ('cut', 'beard', 'both')),
  barber_note text check (char_length(barber_note) <= 500),
  state text not null default 'waiting' check (state in ('waiting', 'called', 'done', 'left')),
  opened_on date not null default current_date,
  created_at timestamptz not null default now(),
  unique (shop_id, opened_on, ticket)
);
create unique index queue_entries_one_open
  on public.queue_entries (customer_id) where state in ('waiting', 'called');
create index queue_entries_open
  on public.queue_entries (shop_id, ticket) where state in ('waiting', 'called');

-- Which barber works when, for the page of the desk.
create table public.shifts (
  id uuid primary key default gen_random_uuid(),
  shop_id uuid not null references public.shops (id) on delete cascade,
  barber text not null check (char_length(barber) between 1 and 60),
  mobile text check (mobile ~ '^\+[0-9]{8,15}$'),
  starts_at timestamptz not null,
  ends_at timestamptz not null,
  check (ends_at > starts_at)
);
create index shifts_shop on public.shifts (shop_id, starts_at);

alter table public.shops enable row level security;
alter table public.shop_staff enable row level security;
alter table public.queue_entries enable row level security;
alter table public.shifts enable row level security;

revoke all on public.shops, public.shop_staff, public.queue_entries, public.shifts
  from anon, authenticated;
grant select on public.shops to anon, authenticated;
grant select on public.shop_staff, public.shifts, public.queue_entries to authenticated;
grant update (state, barber_note) on public.queue_entries to authenticated;
grant insert, update, delete on public.shifts to authenticated;

create policy "Everyone finds a shop"
  on public.shops for select to anon, authenticated using (true);

create policy "Staff read their own places"
  on public.shop_staff for select to authenticated
  using (user_id = (select auth.uid()));

create policy "Customers read their tickets"
  on public.queue_entries for select to authenticated
  using (customer_id = (select auth.uid()));

create policy "Staff read the tickets of their shop"
  on public.queue_entries for select to authenticated
  using (shop_id in (select shop_id from public.shop_staff where user_id = (select auth.uid())));

create policy "Staff change the tickets of their shop"
  on public.queue_entries for update to authenticated
  using (shop_id in (select shop_id from public.shop_staff where user_id = (select auth.uid())))
  with check (shop_id in (select shop_id from public.shop_staff where user_id = (select auth.uid())));

create policy "Staff plan the shifts of their shop"
  on public.shifts for all to authenticated
  using (shop_id in (select shop_id from public.shop_staff where user_id = (select auth.uid())))
  with check (shop_id in (select shop_id from public.shop_staff where user_id = (select auth.uid())));

-- Taking a ticket --------------------------------------------------------------------------------

create function public.take_ticket(shop uuid, full_name text, phone text, wish text)
returns integer
language plpgsql security definer set search_path = ''
as $$
declare
  next_ticket integer;
begin
  if (select auth.uid()) is null then
    raise exception 'signed out' using errcode = '42501';
  end if;
  perform 1 from public.shops s where s.id = take_ticket.shop for update;
  if not found then
    raise exception 'no such shop' using errcode = 'P0002';
  end if;
  select coalesce(max(q.ticket), 0) + 1 into next_ticket
    from public.queue_entries q
   where q.shop_id = take_ticket.shop and q.opened_on = current_date;
  insert into public.queue_entries (shop_id, customer_id, ticket, full_name, phone, wish)
  values (take_ticket.shop, (select auth.uid()), next_ticket, take_ticket.full_name,
          take_ticket.phone, take_ticket.wish);
  return next_ticket;
end;
$$;

revoke all on function public.take_ticket(uuid, text, text, text) from public, anon;
grant execute on function public.take_ticket(uuid, text, text, text) to authenticated;

-- The numbers that are waiting or called, for people who hold a ticket there and for the staff.
create function public.open_tickets(shop uuid)
returns table (id uuid, ticket integer, state text)
language sql stable security definer set search_path = ''
as $$
  select q.id, q.ticket, q.state
    from public.queue_entries q
   where q.shop_id = open_tickets.shop
     and q.state in ('waiting', 'called')
     and (
       exists (select 1 from public.queue_entries mine
                where mine.shop_id = open_tickets.shop
                  and mine.customer_id = (select auth.uid())
                  and mine.state in ('waiting', 'called'))
       or exists (select 1 from public.shop_staff s
                   where s.shop_id = open_tickets.shop and s.user_id = (select auth.uid()))
     )
   order by q.ticket
   limit 200;
$$;

revoke all on function public.open_tickets(uuid) from public, anon;
grant execute on function public.open_tickets(uuid) to authenticated;

-- Live screens -----------------------------------------------------------------------------------

-- queue:<shop> moves the list of tickets on the phones of the customers who wait in that shop.
create function public.tell_queue()
returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform realtime.send(
    jsonb_build_object('record', jsonb_build_object(
      'id', new.id, 'ticket', new.ticket, 'state', new.state)),
    'entry', 'queue:' || new.shop_id::text, true
  );
  return null;
end;
$$;

revoke all on function public.tell_queue() from public, anon, authenticated;

create trigger queue_entries_tell_queue
  after insert or update of state on public.queue_entries
  for each row execute function public.tell_queue();

-- desk:<shop> keeps the plan of the day on the tablets at the desk.
create function public.tell_desk()
returns trigger
language plpgsql security definer set search_path = ''
as $$
begin
  perform realtime.broadcast_changes(
    'desk:' || coalesce(new.shop_id, old.shop_id)::text,
    'shift', tg_op, tg_table_name, tg_table_schema, new, old
  );
  return null;
end;
$$;

revoke all on function public.tell_desk() from public, anon, authenticated;

create trigger shifts_tell_desk
  after insert or update or delete on public.shifts
  for each row execute function public.tell_desk();

create policy "Waiting customers follow the queue of their shop"
  on realtime.messages for select to authenticated
  using (
    exists (
      select 1 from public.queue_entries q
       where q.customer_id = (select auth.uid())
         and q.state in ('waiting', 'called')
         and 'queue:' || q.shop_id::text = (select realtime.topic())
    )
  );

create policy "Staff follow the queue and the desk of their shop"
  on realtime.messages for select to authenticated
  using (
    exists (
      select 1 from public.shop_staff s
       where s.user_id = (select auth.uid())
         and (select realtime.topic()) in ('queue:' || s.shop_id::text, 'desk:' || s.shop_id::text)
    )
  );
