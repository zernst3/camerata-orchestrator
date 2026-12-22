create table public.projects (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users (id) on delete cascade,
  name text not null
);

create index projects_owner_id_idx on public.projects (owner_id);

alter table public.projects enable row level security;

create policy "owners read projects" on public.projects
  for select to authenticated using ((select auth.uid()) = owner_id);

create policy "owners delete projects" on public.projects
  for delete to authenticated using ((select auth.uid()) = owner_id);
