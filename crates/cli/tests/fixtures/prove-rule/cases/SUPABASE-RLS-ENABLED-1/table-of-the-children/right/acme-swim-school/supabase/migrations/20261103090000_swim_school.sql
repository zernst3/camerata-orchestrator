-- The swim school: courses, families, enrolments and the days on which a pool is closed.
-- Parents use the app with their own account. The office uses the same app and is listed in staff.

create schema private;
grant usage on schema private to authenticated;

-- Office -----------------------------------------------------------------------------------------

create table public.staff (
  user_id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 80),
  added_at timestamptz not null default now()
);

alter table public.staff enable row level security;
revoke all on public.staff from anon, authenticated;
grant select on public.staff to authenticated;

create policy "Staff see their own entry"
  on public.staff for select to authenticated
  using (user_id = (select auth.uid()));

create function private.is_staff()
returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select exists (select 1 from public.staff where user_id = (select auth.uid()));
$$;

revoke execute on function private.is_staff() from public;
grant execute on function private.is_staff() to authenticated;

-- Courses ----------------------------------------------------------------------------------------

create table public.courses (
  id uuid primary key default gen_random_uuid(),
  title text not null check (char_length(title) between 3 and 120),
  level text not null check (level in ('beginner', 'bronze', 'silver', 'gold')),
  pool text not null check (pool in ('north', 'harbour')),
  first_lesson timestamptz not null,
  lessons smallint not null check (lessons between 1 and 30),
  price_cents integer not null check (price_cents >= 0),
  created_at timestamptz not null default now()
);

create index courses_first_lesson_idx on public.courses (first_lesson);

alter table public.courses enable row level security;
revoke all on public.courses from anon, authenticated;
grant select on public.courses to anon, authenticated;
grant insert, update on public.courses to authenticated;

create policy "Everyone reads the course list"
  on public.courses for select to anon, authenticated
  using (true);

create policy "Staff add courses"
  on public.courses for insert to authenticated
  with check ((select private.is_staff()));

create policy "Staff change courses"
  on public.courses for update to authenticated
  using ((select private.is_staff()))
  with check ((select private.is_staff()));

-- Closures ---------------------------------------------------------------------------------------

-- Shown on the start page and on the screen in the entrance hall.
create table public.pool_closures (
  id uuid primary key default gen_random_uuid(),
  pool text not null check (pool in ('north', 'harbour')),
  closed_from timestamptz not null,
  closed_until timestamptz not null,
  reason text not null check (char_length(reason) between 3 and 200),
  created_at timestamptz not null default now(),
  check (closed_until > closed_from)
);

create index pool_closures_until_idx on public.pool_closures (closed_until);

alter table public.pool_closures enable row level security;
revoke all on public.pool_closures from anon, authenticated;
grant select on public.pool_closures to anon, authenticated;
grant insert, update, delete on public.pool_closures to authenticated;

create policy "Everyone reads the closures"
  on public.pool_closures for select to anon, authenticated
  using (true);

create policy "Staff announce closures"
  on public.pool_closures for insert to authenticated
  with check ((select private.is_staff()));

create policy "Staff change closures"
  on public.pool_closures for update to authenticated
  using ((select private.is_staff()))
  with check ((select private.is_staff()));

create policy "Staff remove closures"
  on public.pool_closures for delete to authenticated
  using ((select private.is_staff()));

-- Payments ---------------------------------------------------------------------------------------

-- What the payment provider sends. The webhook function writes and reads it with the secret key.
create table public.payment_events (
  provider_event_id text primary key,
  kind text not null,
  payload jsonb not null,
  received_at timestamptz not null default now(),
  processed_at timestamptz
);

create index payment_events_open_idx
  on public.payment_events (received_at)
  where processed_at is null;

alter table public.payment_events enable row level security;
revoke all on public.payment_events from anon, authenticated;
grant select, insert, update on public.payment_events to service_role;

-- Families ---------------------------------------------------------------------------------------

create table public.guardians (
  user_id uuid primary key references auth.users (id) on delete cascade,
  full_name text not null check (char_length(full_name) between 1 and 120),
  phone text not null check (phone ~ '^\+[0-9]{8,15}$'),
  created_at timestamptz not null default now()
);

alter table public.guardians enable row level security;
revoke all on public.guardians from anon, authenticated;
grant select, insert, update on public.guardians to authenticated;

create policy "Guardians read their entry, staff read all"
  on public.guardians for select to authenticated
  using (user_id = (select auth.uid()) or (select private.is_staff()));

create policy "Guardians add their entry"
  on public.guardians for insert to authenticated
  with check (user_id = (select auth.uid()));

create policy "Guardians change their entry"
  on public.guardians for update to authenticated
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));

create table public.children (
  id uuid primary key default gen_random_uuid(),
  guardian_id uuid not null references public.guardians (user_id) on delete cascade,
  first_name text not null check (char_length(first_name) between 1 and 80),
  birth_date date not null,
  medical_note text check (char_length(medical_note) <= 500),
  created_at timestamptz not null default now()
);

create index children_guardian_idx on public.children (guardian_id);

alter table public.children enable row level security;
revoke all on public.children from anon, authenticated;
grant select, insert, update on public.children to authenticated;

create policy "Guardians read their children, staff read all"
  on public.children for select to authenticated
  using (guardian_id = (select auth.uid()) or (select private.is_staff()));

create policy "Guardians add their children"
  on public.children for insert to authenticated
  with check (guardian_id = (select auth.uid()));

create policy "Guardians change their children"
  on public.children for update to authenticated
  using (guardian_id = (select auth.uid()))
  with check (guardian_id = (select auth.uid()));

-- Enrolments -------------------------------------------------------------------------------------

-- The server books a place once the payment has arrived. In the app an enrolment is only shown.
create table public.enrolments (
  id uuid primary key default gen_random_uuid(),
  child_id uuid not null references public.children (id) on delete cascade,
  course_id uuid not null references public.courses (id) on delete restrict,
  booked_at timestamptz not null default now(),
  unique (child_id, course_id)
);

create index enrolments_course_idx on public.enrolments (course_id);

alter table public.enrolments enable row level security;
revoke all on public.enrolments from anon, authenticated;
grant select on public.enrolments to authenticated;
grant select, insert, delete on public.enrolments to service_role;

create policy "Guardians read enrolments of their children, staff read all"
  on public.enrolments for select to authenticated
  using (
    (select private.is_staff())
    or child_id in (select id from public.children where guardian_id = (select auth.uid()))
  );
