-- Messages become conversations: a thread has two members, a last message and a count of what
-- each of them has not read yet.

create table threads (
  id uuid primary key default gen_random_uuid(),
  first_member uuid not null references members (id) on delete cascade,
  second_member uuid not null references members (id) on delete cascade,
  last_message_at timestamptz not null default now(),
  first_unread integer not null default 0 check (first_unread >= 0),
  second_unread integer not null default 0 check (second_unread >= 0),
  check (first_member < second_member),
  unique (first_member, second_member)
);

create index threads_of_first on threads (first_member, last_message_at desc);
create index threads_of_second on threads (second_member, last_message_at desc);

create table thread_mutes (
  thread_id uuid not null references threads (id) on delete cascade,
  member_id uuid not null references members (id) on delete cascade,
  until timestamptz,
  primary key (thread_id, member_id)
);

create function thread_between(a uuid, b uuid) returns uuid
language plpgsql as $$
declare
  found_id uuid;
begin
  insert into threads (first_member, second_member)
  values (least(a, b), greatest(a, b))
  on conflict (first_member, second_member) do update set last_message_at = threads.last_message_at
  returning id into found_id;
  return found_id;
end
$$;

alter table messages add column thread_id uuid references threads (id) on delete cascade;

insert into threads (first_member, second_member, last_message_at)
select least(from_member, to_member), greatest(from_member, to_member), max(created_at)
  from messages
 where from_member <> to_member
 group by 1, 2;

update messages m
   set thread_id = t.id
  from threads t
 where t.first_member = least(m.from_member, m.to_member)
   and t.second_member = greatest(m.from_member, m.to_member);

create index messages_by_thread on messages (thread_id, created_at desc);

create function message_added() returns trigger
language plpgsql as $$
begin
  update threads
     set last_message_at = new.created_at,
         first_unread = first_unread + case when first_member = new.to_member then 1 else 0 end,
         second_unread = second_unread + case when second_member = new.to_member then 1 else 0 end
   where id = new.thread_id;
  return new;
end
$$;

create trigger messages_count
  after insert on messages
  for each row execute function message_added();

create function thread_read(in_thread uuid, reader uuid) returns void
language plpgsql as $$
begin
  update messages
     set read_at = now()
   where thread_id = in_thread
     and to_member = reader
     and read_at is null;
  update threads
     set first_unread = case when first_member = reader then 0 else first_unread end,
         second_unread = case when second_member = reader then 0 else second_unread end
   where id = in_thread;
end
$$;

create function unread_total(reader uuid) returns integer
language sql stable as $$
  select coalesce(sum(case when first_member = reader then first_unread else second_unread end), 0)::integer
    from threads
   where first_member = reader or second_member = reader;
$$;

create view thread_list as
select t.id,
       t.last_message_at,
       a.id as first_id,
       a.name as first_name,
       b.id as second_id,
       b.name as second_name,
       t.first_unread,
       t.second_unread
  from threads t
  join members a on a.id = t.first_member
  join members b on b.id = t.second_member;

create table blocked_senders (
  member_id uuid not null references members (id) on delete cascade,
  sender_id uuid not null references members (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (member_id, sender_id),
  check (member_id <> sender_id)
);

create function refuse_blocked() returns trigger
language plpgsql as $$
begin
  if exists (
    select 1 from blocked_senders
     where member_id = new.to_member and sender_id = new.from_member
  ) then
    raise exception 'blocked' using errcode = 'P0001';
  end if;
  return new;
end
$$;

create trigger messages_blocked
  before insert on messages
  for each row execute function refuse_blocked();
