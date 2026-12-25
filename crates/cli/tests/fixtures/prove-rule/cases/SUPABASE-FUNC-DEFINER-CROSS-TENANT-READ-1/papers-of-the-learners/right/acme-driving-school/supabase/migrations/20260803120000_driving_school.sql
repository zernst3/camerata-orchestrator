-- The driving school: learners, cars, lessons and the papers for the test.
-- The office connects with the secret key. Learners use the app with their own account.

-- Learners ---------------------------------------------------------------------------------------

create table public.learners (
  id uuid primary key default gen_random_uuid(),
  account_id uuid not null unique references auth.users (id) on delete restrict,
  full_name text not null check (char_length(full_name) between 1 and 120),
  licence_class text not null check (licence_class in ('A', 'B', 'BE')),
  created_at timestamptz not null default now()
);

alter table public.learners enable row level security;
revoke all on public.learners from anon, authenticated;
grant select on public.learners to authenticated;
grant select, insert, update on public.learners to service_role;

create policy "Learners read their entry"
  on public.learners for select to authenticated
  using (account_id = (select auth.uid()));

-- Cars -------------------------------------------------------------------------------------------

create table public.cars (
  id uuid primary key default gen_random_uuid(),
  model text not null check (char_length(model) between 1 and 80),
  gearbox text not null check (gearbox in ('manual', 'automatic')),
  desk_note text check (char_length(desk_note) <= 500),
  created_at timestamptz not null default now()
);

alter table public.cars enable row level security;
revoke all on public.cars from anon, authenticated;
grant select, insert, update on public.cars to service_role;

-- The page "Our cars" on the website.
create function public.car_choice(p_gearbox text)
returns table (model text, gearbox text)
language sql
stable
security definer
set search_path = ''
as $$
  select c.model, c.gearbox
    from public.cars c
   where c.gearbox = p_gearbox
   order by c.model
   limit 50;
$$;

revoke execute on function public.car_choice(text) from public;
grant execute on function public.car_choice(text) to anon, authenticated;

-- Lessons ----------------------------------------------------------------------------------------

create table public.lessons (
  id uuid primary key default gen_random_uuid(),
  learner_id uuid not null references public.learners (id) on delete restrict,
  car_id uuid not null references public.cars (id) on delete restrict,
  starts_at timestamptz not null,
  minutes smallint not null default 45 check (minutes in (45, 90)),
  created_at timestamptz not null default now(),
  unique (car_id, starts_at)
);

create index lessons_learner_idx on public.lessons (learner_id, starts_at);

-- Learners read lessons through lesson_plan(), because cars isn't open to them.
alter table public.lessons enable row level security;
revoke all on public.lessons from anon, authenticated;
grant select, insert, update, delete on public.lessons to service_role;

create function public.lesson_plan(p_learner uuid)
returns table (learner text, starts_at timestamptz, minutes smallint, car text)
language sql
stable
security definer
set search_path = ''
as $$
  select p.full_name, l.starts_at, l.minutes, c.model
    from public.lessons l
    join public.learners p on p.id = l.learner_id
    join public.cars c on c.id = l.car_id
   where l.learner_id = p_learner
     and p.account_id = (select auth.uid())
     and l.starts_at > now()
   order by l.starts_at
   limit 100;
$$;

revoke execute on function public.lesson_plan(uuid) from public, anon;
grant execute on function public.lesson_plan(uuid) to authenticated;

-- How many lessons a learner has had, for the progress bar.
create function public.lessons_taken(p_learner uuid)
returns bigint
language plpgsql
stable
security definer
set search_path = ''
as $$
declare
  v_account uuid;
begin
  select account_id into v_account from public.learners where id = p_learner;
  if auth.uid() is null or v_account is distinct from auth.uid() then
    raise exception 'not allowed';
  end if;
  return (
    select count(*) from public.lessons where learner_id = p_learner and starts_at <= now()
  );
end;
$$;

revoke execute on function public.lessons_taken(uuid) from public, anon;
grant execute on function public.lessons_taken(uuid) to authenticated;

-- Papers -----------------------------------------------------------------------------------------

-- What the authority wants to see before the test. The office types it in from the originals.
create table public.test_papers (
  learner_id uuid primary key references public.learners (id) on delete restrict,
  birth_date date not null,
  id_card_number text not null check (char_length(id_card_number) between 6 and 20),
  eyesight text not null check (eyesight in ('passed', 'glasses needed', 'doctor needed')),
  medical_remark text check (char_length(medical_remark) <= 1000),
  checked_at timestamptz,
  updated_at timestamptz not null default now()
);

alter table public.test_papers enable row level security;
revoke all on public.test_papers from anon, authenticated;
grant select, insert, update on public.test_papers to service_role;

-- The page "My papers", where learners compare the entries with their originals.
create function public.papers_for_test(p_learner uuid)
returns table (
  full_name text,
  birth_date date,
  id_card_number text,
  eyesight text,
  medical_remark text,
  checked_at timestamptz
)
language sql
stable
security definer
set search_path = ''
as $$
  select p.full_name, t.birth_date, t.id_card_number, t.eyesight, t.medical_remark, t.checked_at
    from public.test_papers t
    join public.learners p on p.id = t.learner_id
   where t.learner_id = p_learner
     and p.account_id = (select auth.uid());
$$;

revoke execute on function public.papers_for_test(uuid) from public, anon;
grant execute on function public.papers_for_test(uuid) to authenticated;
