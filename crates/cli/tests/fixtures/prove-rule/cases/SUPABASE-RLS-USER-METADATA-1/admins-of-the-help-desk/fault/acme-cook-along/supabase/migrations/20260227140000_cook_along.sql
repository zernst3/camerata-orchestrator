-- Cook along: recipes with video lessons. Some lessons are part of the plus plan.
-- The payment webhook keeps the plan of an account up to date, with the secret key.

-- Cooks ------------------------------------------------------------------------------------------

create table public.profiles (
  id uuid primary key references auth.users (id) on delete cascade,
  display_name text not null check (char_length(display_name) between 1 and 60),
  language text not null default 'en' check (language in ('en', 'de', 'nl')),
  created_at timestamptz not null default now()
);

alter table public.profiles enable row level security;
revoke all on public.profiles from anon, authenticated;
grant select on public.profiles to authenticated;
grant update (display_name, language) on public.profiles to authenticated;

create policy "Cooks read their own profile"
  on public.profiles for select to authenticated
  using (id = (select auth.uid()));

create policy "Cooks change their own profile"
  on public.profiles for update to authenticated
  using (id = (select auth.uid()))
  with check (id = (select auth.uid()));

-- Name and language come from the sign-up form.
create function public.handle_new_user()
returns trigger
language plpgsql
security definer
set search_path = ''
as $$
begin
  insert into public.profiles (id, display_name, language)
  values (
    new.id,
    coalesce(nullif(left(trim(new.raw_user_meta_data ->> 'display_name'), 60), ''), 'New cook'),
    case
      when new.raw_user_meta_data ->> 'language' in ('en', 'de', 'nl')
        then new.raw_user_meta_data ->> 'language'
      else 'en'
    end
  );
  return new;
end;
$$;

revoke execute on function public.handle_new_user() from public, anon, authenticated;

create trigger on_auth_user_created
  after insert on auth.users
  for each row execute function public.handle_new_user();

-- Recipes ----------------------------------------------------------------------------------------

create table public.recipes (
  id uuid primary key default gen_random_uuid(),
  slug text not null unique check (slug ~ '^[a-z0-9-]{3,80}$'),
  title text not null check (char_length(title) between 3 and 140),
  minutes smallint not null check (minutes between 1 and 600),
  servings smallint not null check (servings between 1 and 20),
  ingredients jsonb not null check (jsonb_typeof(ingredients) = 'array'),
  published_at timestamptz,
  created_at timestamptz not null default now()
);

create index recipes_published_idx on public.recipes (published_at desc);

alter table public.recipes enable row level security;
revoke all on public.recipes from anon, authenticated;
grant select on public.recipes to anon, authenticated;
grant select, insert, update on public.recipes to service_role;

create policy "Everyone reads published recipes"
  on public.recipes for select to anon, authenticated
  using (published_at <= now());

-- Lessons ----------------------------------------------------------------------------------------

-- A lesson is a video with tips for one recipe. The first one of each recipe is free.
-- The studio adds the lessons on the day the recipe is published.
create table public.lessons (
  id uuid primary key default gen_random_uuid(),
  recipe_id uuid not null references public.recipes (id) on delete cascade,
  position smallint not null check (position between 1 and 50),
  title text not null check (char_length(title) between 3 and 140),
  video_path text not null,
  tips text check (char_length(tips) <= 4000),
  created_at timestamptz not null default now(),
  unique (recipe_id, position)
);

alter table public.lessons enable row level security;
revoke all on public.lessons from anon, authenticated;
grant select on public.lessons to authenticated;
grant select, insert, update on public.lessons to service_role;

create policy "Cooks watch the first lesson of a recipe"
  on public.lessons for select to authenticated
  using (position = 1);

create policy "Cooks with the plus plan watch every lesson"
  on public.lessons for select to authenticated
  using ((select auth.jwt() -> 'app_metadata' ->> 'plan') = 'plus');

-- Notes ------------------------------------------------------------------------------------------

create table public.recipe_notes (
  cook_id uuid not null references public.profiles (id) on delete cascade,
  recipe_id uuid not null references public.recipes (id) on delete cascade,
  body text not null check (char_length(body) between 1 and 2000),
  updated_at timestamptz not null default now(),
  primary key (cook_id, recipe_id)
);

create index recipe_notes_recipe_idx on public.recipe_notes (recipe_id);

alter table public.recipe_notes enable row level security;
revoke all on public.recipe_notes from anon, authenticated;
grant select, insert, update, delete on public.recipe_notes to authenticated;

create policy "Cooks keep their own notes"
  on public.recipe_notes for all to authenticated
  using (cook_id = (select auth.uid()))
  with check (cook_id = (select auth.uid()));

-- Help desk --------------------------------------------------------------------------------------

create table public.help_requests (
  id uuid primary key default gen_random_uuid(),
  cook_id uuid not null references public.profiles (id) on delete cascade,
  contact_email text not null check (contact_email like '%_@_%'),
  subject text not null check (char_length(subject) between 3 and 140),
  message text not null check (char_length(message) between 3 and 5000),
  answer text check (char_length(answer) <= 5000),
  answered_at timestamptz,
  answered_by uuid references auth.users (id) on delete set null,
  created_at timestamptz not null default now()
);

create index help_requests_cook_idx on public.help_requests (cook_id);
create index help_requests_answered_by_idx on public.help_requests (answered_by);
create index help_requests_open_idx on public.help_requests (created_at) where answered_at is null;

alter table public.help_requests enable row level security;
revoke all on public.help_requests from anon, authenticated;
grant select on public.help_requests to authenticated;
grant insert (cook_id, contact_email, subject, message) on public.help_requests to authenticated;
grant update (answer, answered_at, answered_by) on public.help_requests to authenticated;

create policy "Cooks read their own requests"
  on public.help_requests for select to authenticated
  using (cook_id = (select auth.uid()));

create policy "Cooks ask for help"
  on public.help_requests for insert to authenticated
  with check (cook_id = (select auth.uid()));

create policy "Admins read all requests"
  on public.help_requests for select to authenticated
  using ((select auth.jwt() -> 'user_metadata' ->> 'role') = 'admin');

create policy "Admins answer requests"
  on public.help_requests for update to authenticated
  using ((select auth.jwt() -> 'user_metadata' ->> 'role') = 'admin')
  with check (
    (select auth.jwt() -> 'user_metadata' ->> 'role') = 'admin'
    and answered_by = (select auth.uid())
  );
