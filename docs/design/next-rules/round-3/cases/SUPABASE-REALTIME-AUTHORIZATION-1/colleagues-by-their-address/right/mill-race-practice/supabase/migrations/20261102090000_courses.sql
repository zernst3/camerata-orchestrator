-- Courses of the practice, such as "Living with diabetes" or "Quitting tobacco". The front desk puts
-- patients on a course and adds the people of the team, both in the dashboard.

create table public.courses (
  id text primary key check (id ~ '^[a-z0-9-]{3,60}$'),
  title text not null check (char_length(title) between 1 and 120),
  meets_at timestamptz not null
);

create table public.course_patients (
  course_id text not null references public.courses (id) on delete cascade,
  user_id uuid not null references auth.users (id) on delete cascade,
  primary key (course_id, user_id)
);
create index course_patients_by_user on public.course_patients (user_id, course_id);

create table public.team (
  user_id uuid primary key references auth.users (id) on delete cascade
);

alter table public.courses enable row level security;
alter table public.course_patients enable row level security;
alter table public.team enable row level security;

revoke all on public.courses, public.course_patients, public.team from anon, authenticated;
grant select on public.courses, public.course_patients, public.team to authenticated;

create policy "own places" on public.course_patients
  for select to authenticated using (user_id = (select auth.uid()));

create policy "own entry" on public.team
  for select to authenticated using (user_id = (select auth.uid()));

create policy "patients read their courses" on public.courses
  for select to authenticated
  using (id in (select course_id from public.course_patients where user_id = (select auth.uid())));

-- Topics are named team-desk and course:<id>.
create policy "patients see who is in their course" on realtime.messages
  for select to authenticated
  using (
    extension = 'presence'
    and split_part((select realtime.topic()), ':', 1) = 'course'
    and split_part((select realtime.topic()), ':', 2) in (
      select course_id from public.course_patients where user_id = (select auth.uid())
    )
  );

create policy "patients are seen in their course" on realtime.messages
  for insert to authenticated
  with check (
    extension = 'presence'
    and split_part((select realtime.topic()), ':', 1) = 'course'
    and split_part((select realtime.topic()), ':', 2) in (
      select course_id from public.course_patients where user_id = (select auth.uid())
    )
  );

create policy "the team sees who is at the desk" on realtime.messages
  for select to authenticated
  using (
    extension = 'presence'
    and (select realtime.topic()) = 'team-desk'
    and exists (select 1 from public.team t where t.user_id = (select auth.uid()))
  );

create policy "the team is seen at the desk" on realtime.messages
  for insert to authenticated
  with check (
    extension = 'presence'
    and (select realtime.topic()) = 'team-desk'
    and exists (select 1 from public.team t where t.user_id = (select auth.uid()))
  );
