create table public.teams (
  id uuid primary key default gen_random_uuid(),
  owner_id uuid not null references auth.users (id) on delete cascade,
  name text not null check (char_length(name) between 1 and 80)
);

create index teams_owner_id_idx on public.teams (owner_id);

alter table public.teams enable row level security;

create policy "owners add teams" on public.teams
  for insert to authenticated with check ((select auth.uid()) = owner_id);
