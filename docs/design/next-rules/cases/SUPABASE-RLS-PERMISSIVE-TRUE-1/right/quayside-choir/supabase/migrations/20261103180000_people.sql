-- Quayside Choir: who sings with us and who looks after the page.

create type public.app_role as enum ('singer', 'librarian', 'admin');

create table public.singers (
  user_id uuid primary key references auth.users (id) on delete cascade,
  name text not null check (char_length(name) between 2 and 80),
  voice text not null check (voice in ('soprano', 'alto', 'tenor', 'bass')),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

create table public.user_roles (
  user_id uuid not null references auth.users (id) on delete cascade,
  role public.app_role not null,
  created_at timestamptz not null default now(),
  primary key (user_id, role)
);

-- Policies ask this about the person who is calling. The API doesn't expose the schema.
create schema if not exists private;
grant usage on schema private to authenticated;

create function private.has_role(wanted public.app_role) returns boolean
language sql
stable
security definer
set search_path = ''
as $$
  select exists (
    select 1 from public.user_roles where user_id = (select auth.uid()) and role = wanted
  );
$$;

revoke execute on function private.has_role(public.app_role) from public, anon;
grant execute on function private.has_role(public.app_role) to authenticated;

alter table public.singers enable row level security;
alter table public.user_roles enable row level security;

create policy "singers read their own entry" on public.singers
  for select to authenticated using (user_id = (select auth.uid()));
create policy "admins and librarians read all singers" on public.singers
  for select to authenticated
  using ((select private.has_role('admin')) or (select private.has_role('librarian')));
create policy "singers add themselves" on public.singers
  for insert to authenticated with check (user_id = (select auth.uid()));
create policy "singers change their own entry" on public.singers
  for update to authenticated
  using (user_id = (select auth.uid()))
  with check (user_id = (select auth.uid()));

-- The menu of the page asks for the roles of the person who is signed in.
create policy "roles for the menu" on public.user_roles
  for select to authenticated using (user_id = (select auth.uid()));

create policy "admins add roles" on public.user_roles
  for insert to authenticated with check ((select private.has_role('admin')));
create policy "admins take roles away" on public.user_roles
  for delete to authenticated using ((select private.has_role('admin')));

revoke all on public.singers, public.user_roles from anon, authenticated;
grant select, insert, update on public.singers to authenticated;
grant select, insert, delete on public.user_roles to authenticated;
