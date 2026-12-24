create table public.lessons (
  id uuid primary key default gen_random_uuid(),
  subject text not null,
  starts_at timestamptz not null
);

create table public.lesson_members (
  lesson_id uuid not null references public.lessons (id) on delete cascade,
  user_id uuid not null references auth.users (id) on delete cascade,
  part text not null check (part in ('tutor', 'pupil')),
  primary key (lesson_id, user_id)
);
create index lesson_members_user on public.lesson_members (user_id, lesson_id);

create table public.lesson_messages (
  id uuid primary key default gen_random_uuid(),
  lesson_id uuid not null references public.lessons (id) on delete cascade,
  author_id uuid not null default auth.uid() references auth.users (id),
  body text not null check (char_length(body) between 1 and 2000),
  sent_at timestamptz not null default now()
);
create index lesson_messages_by_time on public.lesson_messages (lesson_id, sent_at);

create table public.lesson_tasks (
  id uuid primary key default gen_random_uuid(),
  lesson_id uuid not null references public.lessons (id) on delete cascade,
  title text not null check (char_length(title) between 1 and 200),
  done boolean not null default false
);
create index lesson_tasks_lesson on public.lesson_tasks (lesson_id);

alter table public.lessons enable row level security;
alter table public.lesson_members enable row level security;
alter table public.lesson_messages enable row level security;
alter table public.lesson_tasks enable row level security;

grant select on public.lessons, public.lesson_members to authenticated;
grant select, insert (lesson_id, body) on public.lesson_messages to authenticated;
grant select, update (done) on public.lesson_tasks to authenticated;

create policy "own places" on public.lesson_members
  for select to authenticated using (user_id = (select auth.uid()));

create policy "members read their lessons" on public.lessons
  for select to authenticated
  using (id in (select lesson_id from public.lesson_members where user_id = (select auth.uid())));

create policy "members read messages" on public.lesson_messages
  for select to authenticated
  using (lesson_id in (select lesson_id from public.lesson_members where user_id = (select auth.uid())));

create policy "members write messages" on public.lesson_messages
  for insert to authenticated
  with check (
    author_id = (select auth.uid())
    and lesson_id in (select lesson_id from public.lesson_members where user_id = (select auth.uid()))
  );

create policy "members read tasks" on public.lesson_tasks
  for select to authenticated
  using (lesson_id in (select lesson_id from public.lesson_members where user_id = (select auth.uid())));

create policy "members tick tasks" on public.lesson_tasks
  for update to authenticated
  using (lesson_id in (select lesson_id from public.lesson_members where user_id = (select auth.uid())))
  with check (lesson_id in (select lesson_id from public.lesson_members where user_id = (select auth.uid())));

alter publication supabase_realtime add table public.lesson_tasks;

-- Topics are named lesson:<id>:chat and lesson:<id>:desk.
create policy "members receive in their lessons" on realtime.messages
  for select to authenticated
  using (
    split_part((select realtime.topic()), ':', 1) = 'lesson'
    and split_part((select realtime.topic()), ':', 2) in (
      select lesson_id::text from public.lesson_members where user_id = (select auth.uid())
    )
  );

create policy "members send in their lessons" on realtime.messages
  for insert to authenticated
  with check (
    split_part((select realtime.topic()), ':', 1) = 'lesson'
    and split_part((select realtime.topic()), ':', 2) in (
      select lesson_id::text from public.lesson_members where user_id = (select auth.uid())
    )
  );
